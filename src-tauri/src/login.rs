//! Janela de login das lojas. A pessoa entra no site da própria loja; a Arcádia só lê o
//! código ou o cookie que o site devolve no fim, nunca a senha.

use std::io::ErrorKind;
use std::path::PathBuf;
use std::time::Duration;

use tauri::menu::{Menu, MenuItem};
use tauri::webview::{NewWindowResponse, PageLoadEvent};
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tokio::sync::mpsc;

use crate::error::{Error, Result};
use crate::library::Store;
use crate::memory::BROWSER_ARGS;

const LABEL: &str = "login";
const RESTART: &str = "login-restart";

pub struct Login {
    pub store: Store,
    pub url: Url,
    pub finish: Finish,
    pub user_agent: Option<&'static str>,
    /// Guarda os cookies na pasta da loja, para o site reconhecer este computador
    /// no próximo login. Sem isso, nada sobra depois que a janela fecha.
    pub remember: bool,
}

/// Onde o site deixa o resultado do login.
pub enum Finish {
    /// Código no endereço para onde ele redireciona.
    Url(fn(&Url) -> Option<String>),
    /// Valor do cookie com este nome.
    Cookie(&'static str),
}

enum Event {
    Code(String),
    Loaded,
    Closed,
}

fn data_dir(app: &AppHandle, store: Store) -> Result<PathBuf> {
    let name = store.to_string().to_lowercase();
    Ok(app.path().app_local_data_dir()?.join("login").join(name))
}

/// Apaga os cookies de `Login::remember`. O WebView2 ainda segura os arquivos por
/// alguns instantes depois que a janela fecha.
pub async fn forget(app: &AppHandle, store: Store) -> Result<()> {
    let dir = data_dir(app, store)?;
    for _ in 0..10 {
        match std::fs::remove_dir_all(&dir) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(_) => tokio::time::sleep(Duration::from_millis(300)).await,
        }
    }
    Ok(std::fs::remove_dir_all(&dir)?)
}

/// Abre a janela e espera o código. `None` se ela for fechada antes.
pub async fn ask(app: &AppHandle, login: Login) -> Result<Option<String>> {
    if app.get_webview_window(LABEL).is_some() {
        return Err(Error::Busy);
    }
    let (sender, mut receiver) = mpsc::unbounded_channel();

    let (on_navigation, on_load) = (sender.clone(), sender.clone());
    let (from_url, cookie) = match login.finish {
        Finish::Url(from_url) => (Some(from_url), None),
        Finish::Cookie(name) => (None, Some(name)),
    };
    // Alguns botões dessas páginas só funcionam no programa da loja, como o X da
    // redefinição de senha da GOG. O menu tira a pessoa de lá.
    let restart = MenuItem::with_id(
        app,
        RESTART,
        crate::lang::pick(
            "Voltar ao início do login",
            "Back to the start of sign-in",
            "Volver al inicio de sesión",
        ),
        true,
        None::<&str>,
    )?;
    let menu = Menu::with_items(app, &[&restart])?;
    let start = login.url.clone();
    let mut builder = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::External(login.url))
        .menu(menu)
        .additional_browser_args(BROWSER_ARGS)
        .title(format!(
            "{} {}",
            crate::lang::pick("Entrar na", "Sign in to", "Entrar en"),
            login.store
        ))
        .inner_size(560.0, 780.0)
        .center()
        // Login por Google, Xbox e PlayStation abre em outra janela.
        .on_new_window(|_, _| NewWindowResponse::Allow)
        .on_navigation(
            move |url| match from_url.and_then(|from_url| from_url(url)) {
                Some(code) => {
                    let _ = on_navigation.send(Event::Code(code));
                    false
                }
                None => true,
            },
        )
        .on_page_load(move |_, page| {
            if page.event() == PageLoadEvent::Finished {
                let _ = on_load.send(Event::Loaded);
            }
        });
    builder = if login.remember {
        builder.data_directory(data_dir(app, login.store)?)
    } else {
        builder.incognito(true)
    };
    if let Some(user_agent) = login.user_agent {
        builder = builder.user_agent(user_agent);
    }
    if let Some(main) = app.get_webview_window("main") {
        builder = builder.parent(&main)?;
    }
    let window = builder.build()?;
    let page = window.clone();
    window.on_menu_event(move |_, event| {
        if event.id() == RESTART {
            let _ = page.navigate(start.clone());
        }
    });
    window.on_window_event(move |event| {
        if matches!(event, WindowEvent::Destroyed) {
            let _ = sender.send(Event::Closed);
        }
    });

    while let Some(event) = receiver.recv().await {
        let code = match (event, cookie) {
            (Event::Closed, _) => return Ok(None),
            (Event::Code(code), _) => Some(code),
            // Aqui e não no evento: no Windows, ler cookies dentro dele trava.
            (Event::Loaded, Some(name)) => window
                .cookies()?
                .into_iter()
                .find(|cookie| cookie.name() == name && !cookie.value().is_empty())
                .map(|cookie| cookie.value().to_owned()),
            (Event::Loaded, None) => None,
        };
        if code.is_some() {
            window.destroy()?;
            return Ok(code);
        }
    }
    Ok(None)
}

/// Traz a janela de login de volta para a frente.
pub fn show(app: &AppHandle) -> Result<()> {
    if let Some(window) = app.get_webview_window(LABEL) {
        window.unminimize()?;
        window.set_focus()?;
    }
    Ok(())
}

/// A pessoa desistiu: fecha a janela, e `ask` termina sem código.
pub fn cancel(app: &AppHandle) -> Result<()> {
    if let Some(window) = app.get_webview_window(LABEL) {
        window.destroy()?;
    }
    Ok(())
}

pub fn query(url: &Url, name: &str) -> Option<String> {
    url.query_pairs()
        .find(|(key, value)| key == name && !value.is_empty())
        .map(|(_, value)| value.into_owned())
}
