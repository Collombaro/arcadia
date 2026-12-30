//! Links `nxm://`, do botão "Mod Manager Download" do Nexus Mods: a leitura deles e
//! quem os abre no Windows. Só um programa por vez recebe esses links, então a
//! Arcádia guarda quem era o anterior e o devolve quando a pessoa desliga.

use serde::Serialize;
use tauri::Url;

use crate::error::{Error, Result};

const SCHEME: &str = "nxm";

/// Um arquivo do Nexus e a autorização que o site deu para baixá-lo.
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub domain: String,
    pub mod_id: i64,
    pub file_id: i64,
    /// `key` e `expires`. Conta Premium pode baixar sem.
    pub grant: Option<(String, i64)>,
}

/// O nome do jogo no endereço do Nexus. Vira pasta, então nada além disto passa.
pub fn valid_domain(domain: &str) -> bool {
    !domain.is_empty()
        && domain.len() <= 64
        && domain
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

pub fn is_link(arg: &str) -> bool {
    arg.get(..6)
        .is_some_and(|start| start.eq_ignore_ascii_case("nxm://"))
}

/// `nxm://<jogo>/mods/<mod>/files/<arquivo>?key=...&expires=...`. Qualquer site pode
/// abrir um endereço destes, então tudo é conferido.
pub fn parse(link: &str) -> Result<Link> {
    let unknown = || {
        Error::Action(
            "A Arcádia não entendeu esse link do Nexus Mods. Só baixa arquivos de mods, não coleções."
                .into(),
        )
    };
    let url = Url::parse(link).map_err(|_| unknown())?;
    let domain = url.host_str().unwrap_or_default().to_ascii_lowercase();
    let parts: Vec<&str> = url
        .path_segments()
        .map(Iterator::collect)
        .unwrap_or_default();
    let ["mods", mod_id, "files", file_id] = parts[..] else {
        return Err(unknown());
    };
    let number = |text: &str| text.parse::<i64>().ok().filter(|n| *n > 0);
    let (Some(mod_id), Some(file_id)) = (number(mod_id), number(file_id)) else {
        return Err(unknown());
    };
    if url.scheme() != SCHEME || !valid_domain(&domain) {
        return Err(unknown());
    }
    let query = |name: &str| {
        url.query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
    };
    let grant = query("key")
        .filter(|key| !key.is_empty() && key.len() <= 256)
        .zip(query("expires").as_deref().and_then(number));
    Ok(Link {
        domain,
        mod_id,
        file_id,
        grant,
    })
}

/// Quem abre os links `nxm://` neste PC.
#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Handler {
    pub ours: bool,
    /// O nome do outro programa que os recebe hoje.
    pub other: Option<String>,
}

#[cfg(windows)]
mod registry {
    use std::io;

    use winreg::RegKey;
    use winreg::enums::{HKEY_CLASSES_ROOT, HKEY_CURRENT_USER};

    use super::Handler;
    use crate::error::Result;
    use crate::stores::program;

    const KEY: &str = "Software\\Classes\\nxm";
    const COMMAND: &str = "shell\\open\\command";
    /// O comando de antes. `nsis/hooks.nsh` lê este mesmo valor ao desinstalar.
    const PREVIOUS: &str = "ArcadiaPrevious";

    fn ours() -> io::Result<String> {
        Ok(format!("\"{}\" \"%1\"", std::env::current_exe()?.display()))
    }

    pub fn handler() -> Handler {
        let Ok(command) = RegKey::predef(HKEY_CLASSES_ROOT)
            .open_subkey(format!("nxm\\{COMMAND}"))
            .and_then(|key| key.get_value::<String, _>(""))
        else {
            return Handler::default();
        };
        if ours().is_ok_and(|ours| ours.eq_ignore_ascii_case(&command)) {
            return Handler {
                ours: true,
                other: None,
            };
        }
        // O registro pode sobrar depois de desinstalar.
        let other = program(&command)
            .filter(|path| path.is_file())
            .and_then(|path| Some(path.file_stem()?.to_string_lossy().into_owned()));
        Handler { ours: false, other }
    }

    pub fn take() -> Result<()> {
        if handler().ours {
            return Ok(());
        }
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(KEY)?;
        let (command, _) = key.create_subkey(COMMAND)?;
        match command.get_value::<String, _>("") {
            Ok(previous) => command.set_value(PREVIOUS, &previous)?,
            Err(_) => {
                let _ = command.delete_value(PREVIOUS);
            }
        }
        key.set_value("", &"URL:nxm")?;
        key.set_value("URL Protocol", &"")?;
        command.set_value("", &ours()?)?;
        Ok(())
    }

    pub fn give_back() -> Result<()> {
        // Outro programa já tomou o lugar: o registro é dele.
        if !handler().ours {
            return Ok(());
        }
        let user = RegKey::predef(HKEY_CURRENT_USER);
        let (command, _) = user.create_subkey(format!("{KEY}\\{COMMAND}"))?;
        match command.get_value::<String, _>(PREVIOUS) {
            Ok(previous) => {
                command.set_value("", &previous)?;
                command.delete_value(PREVIOUS)?;
            }
            Err(_) => user.delete_subkey_all(KEY)?,
        }
        Ok(())
    }
}

#[cfg(windows)]
pub use registry::{give_back, handler, take};

#[cfg(not(windows))]
pub fn handler() -> Handler {
    Handler::default()
}

#[cfg(not(windows))]
pub fn take() -> Result<()> {
    Ok(())
}

#[cfg(not(windows))]
pub fn give_back() -> Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_link_of_the_site() {
        let link = parse(
            "nxm://SkyrimSpecialEdition/mods/12604/files/35407?key=a-B_9&expires=1798700000&user_id=5",
        )
        .unwrap();
        assert_eq!(link.domain, "skyrimspecialedition");
        assert_eq!((link.mod_id, link.file_id), (12604, 35407));
        assert_eq!(link.grant, Some(("a-B_9".into(), 1_798_700_000)));
        assert_eq!(parse("nxm://jogo/mods/1/files/2").unwrap().grant, None);
    }

    #[test]
    fn refuses_what_is_not_a_mod_file() {
        for link in [
            "nxm://skyrim/collections/abc/revisions/1",
            "nxm://../mods/1/files/2",
            "nxm://a.b/mods/1/files/2",
            "nxm://a%2Fb/mods/1/files/2",
            "nxm://jogo/mods/-1/files/2",
            "nxm://jogo/mods/1/files/../2",
            "nxm://jogo/mods/1/files/2/3",
            "https://jogo/mods/1/files/2",
            "nxm:",
        ] {
            assert!(parse(link).is_err(), "{link}");
        }
        assert!(is_link("NXM://jogo"));
        assert!(!is_link("--exemplo"));
        assert!(!is_link("açãoo"));
    }
}
