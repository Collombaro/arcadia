//! Conectar, desconectar e sincronizar. Cada loja sincroniza à parte: a falha de
//! uma não atrapalha as outras.

use std::collections::BTreeMap;
use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::db::Database;
use crate::error::{Error, Fix, Result};
use crate::installs;
use crate::library;
use crate::library::Store;
use crate::logs;
use crate::metadata;
use crate::stores::{self, Identity};

/// Avisa a interface que contas, jogos ou o andamento mudaram.
const EVENT: &str = "library-changed";

pub fn announce(app: &AppHandle) {
    let _ = app.emit(EVENT, ());
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct SyncStatus {
    busy: bool,
    error: Option<String>,
    fix: Option<Fix>,
}

pub struct SyncState {
    demo: bool,
    stores: Mutex<BTreeMap<Store, SyncStatus>>,
}

impl SyncState {
    pub fn new(demo: bool) -> Self {
        Self {
            demo,
            stores: Mutex::default(),
        }
    }

    pub fn status(&self, store: Store) -> SyncStatus {
        self.with(store, |status| status.clone())
    }

    fn with<T>(&self, store: Store, f: impl FnOnce(&mut SyncStatus) -> T) -> T {
        let mut stores = self.stores.lock().unwrap_or_else(|e| e.into_inner());
        f(stores.entry(store).or_default())
    }
}

/// Reserva a loja: conectar, desconectar e sincronizar não se cruzam.
struct Turn {
    app: AppHandle,
    store: Store,
    error: Option<Error>,
}

impl Turn {
    fn take(app: &AppHandle, store: Store) -> Result<Self> {
        let state = app.state::<SyncState>();
        if state.demo {
            return Err(Error::Demo);
        }
        state.with(store, |status| {
            if status.busy {
                return Err(Error::Busy);
            }
            status.busy = true;
            Ok(())
        })?;
        announce(app);
        Ok(Self {
            app: app.clone(),
            store,
            error: None,
        })
    }

    /// Libera a loja e deixa o erro visível em Integrações.
    fn finish(mut self, result: Result<()>) {
        self.error = result.err();
        if let Some(error) = &self.error {
            let context = format!("sincronização da {}", self.store);
            logs::error(&context, &error.to_string());
        }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let error = self.error.take();
        self.app.state::<SyncState>().with(self.store, |status| {
            *status = SyncStatus {
                busy: false,
                fix: error.as_ref().and_then(Error::fix),
                error: error.map(|e| e.to_string()),
            }
        });
        announce(&self.app);
    }
}

pub fn start_all(app: &AppHandle) {
    for store in Store::ALL {
        start(app, store);
    }
}

pub fn start(app: &AppHandle, store: Store) {
    let connected = library::account(&app.state::<Database>().lock(), store);
    // Jogos avulsos não têm loja para consultar, só dados e capas para buscar.
    if store == Store::Manual {
        return metadata::start(app);
    }
    if !matches!(connected, Ok(Some(_))) {
        return;
    }
    // Já ocupada: a sincronização em andamento serve.
    let Ok(turn) = Turn::take(app, store) else {
        return;
    };
    tauri::async_runtime::spawn(async move {
        let result = sync(&turn.app, store).await;
        let app = turn.app.clone();
        turn.finish(result);
        metadata::start(&app);
    });
}

async fn sync(app: &AppHandle, store: Store) -> Result<()> {
    let db = app.state::<Database>();
    let Some(account) = library::account(&db.lock(), store)? else {
        return Ok(());
    };
    let with_cover = library::ids_with_cover(&db.lock(), account.id)?;
    let family = library::family_games(&db.lock(), account.id)?;
    let games = stores::games(app, store, &account.external_id, &with_cover, family).await?;
    let installed =
        tauri::async_runtime::spawn_blocking(move || stores::installed(store)).await??;
    let mut installed = installed;
    installs::merge(&db.lock(), store, &mut installed)?;
    library::import(&mut db.lock(), store, account.id, &games, &installed)
}

fn save(app: &AppHandle, store: Store, identity: &Identity) -> Result<()> {
    library::save_account(
        &mut app.state::<Database>().lock(),
        store,
        &identity.id,
        identity.name.as_deref(),
    )
}

pub async fn connect(app: &AppHandle, store: Store) -> Result<bool> {
    let turn = Turn::take(app, store)?;
    let Some(identity) = stores::log_in(app, store).await? else {
        return Ok(false);
    };
    save(app, store, &identity)?;
    drop(turn);
    start(app, store);
    Ok(true)
}

/// Conecta com o que a pessoa colou no formulário da loja.
async fn connect_with(
    app: &AppHandle,
    store: Store,
    identity: impl Future<Output = Result<Identity>>,
) -> Result<()> {
    let turn = Turn::take(app, store)?;
    save(app, store, &identity.await?)?;
    drop(turn);
    start(app, store);
    Ok(())
}

pub async fn connect_steam(app: &AppHandle, key: &str, profile: &str) -> Result<()> {
    connect_with(app, Store::Steam, stores::steam::connect(key, profile)).await
}

pub async fn connect_epic(app: &AppHandle, code: &str) -> Result<()> {
    connect_with(app, Store::Epic, stores::epic::connect(app, code)).await
}

pub async fn disconnect(app: &AppHandle, store: Store) -> Result<()> {
    let _turn = Turn::take(app, store)?;
    if store == Store::Manual {
        app.state::<Database>()
            .lock()
            .execute("DELETE FROM installs WHERE store = 'manual'", [])?;
    }
    stores::log_out(app, store).await?;
    library::remove_account(&mut app.state::<Database>().lock(), store)
}
