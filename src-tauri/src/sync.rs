//! Conectar, desconectar e sincronizar. Cada loja sincroniza à parte: a falha de
//! uma não atrapalha as outras.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::db::Database;
use crate::error::{Error, Fix, Result};
use crate::installs;
use crate::library;
use crate::library::Store;
use crate::logs;
use crate::metadata;
use crate::stores::{self, Identity, ListState};

/// Avisa a interface que contas, jogos ou o andamento mudaram.
const EVENT: &str = "library-changed";

pub fn announce(app: &AppHandle) {
    let _ = app.emit(EVENT, ());
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct SyncStatus {
    busy: bool,
    /// Só na sincronização de `start`, não ao conectar ou desconectar.
    syncing: bool,
    error: Option<String>,
    fix: Option<Fix>,
    /// A lista de instalados da loja neste PC não pôde ser usada.
    unread: Option<Unread>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Unread {
    Broken,
    Missing,
}

pub struct SyncState {
    demo: bool,
    stores: Mutex<BTreeMap<Store, SyncStatus>>,
    /// A sincronização da abertura já foi disparada.
    started: AtomicBool,
}

impl SyncState {
    pub fn new(demo: bool) -> Self {
        Self {
            demo,
            stores: Mutex::default(),
            started: AtomicBool::new(false),
        }
    }

    pub fn status(&self, store: Store) -> SyncStatus {
        self.with(store, |status| status.clone())
    }

    /// Falso só entre a janela nascer e `start_all` marcar as lojas. O exemplo não
    /// sincroniza, e não há o que esperar.
    pub fn started(&self) -> bool {
        self.demo || self.started.load(Ordering::SeqCst)
    }

    /// Se a sincronização da abertura já foi disparada e nenhuma loja segue nela.
    fn settled(&self) -> bool {
        let stores = self.stores.lock().unwrap_or_else(|e| e.into_inner());
        self.started() && !stores.values().any(|status| status.syncing)
    }

    /// Ocupa a loja, se ela estiver livre.
    fn claim(&self, store: Store, syncing: bool) -> Result<()> {
        self.with(store, |status| {
            if status.busy {
                return Err(Error::Busy);
            }
            status.busy = true;
            status.syncing = syncing;
            Ok(())
        })
    }

    /// Libera a loja, guardando o que deu errado.
    fn release(&self, store: Store, error: Option<Error>) {
        self.with(store, |status| {
            *status = SyncStatus {
                busy: false,
                syncing: false,
                unread: status.unread,
                fix: error.as_ref().and_then(Error::fix),
                error: error.map(|e| e.to_string()),
            }
        });
    }

    /// Guarda a situação da última leitura local e registra quando ela piora. Diz se mudou.
    pub fn record(&self, store: Store, state: &ListState) -> bool {
        let (unread, reason) = match state {
            ListState::Busy => return false,
            ListState::Ok => (None, None),
            ListState::Broken(reason) => (Some(Unread::Broken), Some(reason)),
            ListState::Missing(reason) => (Some(Unread::Missing), Some(reason)),
        };
        let changed = self.with(store, |status| {
            std::mem::replace(&mut status.unread, unread) != unread
        });
        if let Some(reason) = reason.filter(|_| changed) {
            logs::error(&format!("jogos instalados da {store}"), reason);
        }
        changed
    }

    fn forget_unread(&self, store: Store) {
        self.with(store, |status| status.unread = None);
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
    fn take(app: &AppHandle, store: Store, syncing: bool) -> Result<Self> {
        let state = app.state::<SyncState>();
        if state.demo {
            return Err(Error::Demo);
        }
        state.claim(store, syncing)?;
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
        self.app.state::<SyncState>().release(self.store, error);
        announce(&self.app);
    }
}

/// Volta quando a sincronização da abertura termina. Um download segura o login da loja
/// até o fim: se começasse antes, a tela de abertura esperaria por ele.
pub async fn opened(app: &AppHandle) {
    while !app.state::<SyncState>().settled() {
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
}

pub fn start_all(app: &AppHandle) {
    for store in Store::ALL {
        start(app, store);
    }
    app.state::<SyncState>()
        .started
        .store(true, Ordering::SeqCst);
    announce(app);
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
    let Ok(turn) = Turn::take(app, store, true) else {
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
    let games = stores::games(app, store, &account.external_id, &with_cover, family).await;
    // Lida mesmo que a lista online tenha falhado: a situação dela não depende da internet.
    let reading = tauri::async_runtime::spawn_blocking(move || stores::read(store)).await?;
    let (installed, state) = installs::reconcile(&db.lock(), store, reading)?;
    if app.state::<SyncState>().record(store, &state) {
        announce(app);
    }
    library::import(&mut db.lock(), store, account.id, &games?, &installed)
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
    let turn = Turn::take(app, store, false)?;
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
    let turn = Turn::take(app, store, false)?;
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
    let _turn = Turn::take(app, store, false)?;
    if store == Store::Manual {
        app.state::<Database>()
            .lock()
            .execute("DELETE FROM installs WHERE store = 'manual'", [])?;
    }
    stores::log_out(app, store).await?;
    library::remove_account(&mut app.state::<Database>().lock(), store)?;
    app.state::<SyncState>().forget_unread(store);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_sync_counts_as_syncing() {
        let state = SyncState::new(false);
        state.claim(Store::Epic, true).unwrap();
        state.claim(Store::Gog, false).unwrap();
        assert!(state.status(Store::Epic).syncing);
        let connecting = state.status(Store::Gog);
        assert!(connecting.busy && !connecting.syncing);
        assert!(state.claim(Store::Epic, false).is_err());
        assert!(state.status(Store::Epic).syncing);
        state.release(Store::Epic, Some(Error::Demo));
        let done = state.status(Store::Epic);
        assert!(!done.busy && !done.syncing && done.error.is_some());
    }

    #[test]
    fn downloads_wait_for_the_opening_sync() {
        let state = SyncState::new(false);
        assert!(!state.settled());
        state.claim(Store::Amazon, true).unwrap();
        state.started.store(true, Ordering::SeqCst);
        assert!(!state.settled());
        state.release(Store::Amazon, Some(Error::Demo));
        assert!(state.settled());
        state.claim(Store::Gog, false).unwrap();
        assert!(state.settled());
    }

    #[test]
    fn the_list_situation_survives_a_sync_and_reports_changes() {
        let state = SyncState::new(false);
        assert!(state.record(Store::Epic, &ListState::Broken("x")));
        assert!(!state.record(Store::Epic, &ListState::Broken("x")));
        assert!(!state.record(Store::Epic, &ListState::Busy));
        state.claim(Store::Epic, true).unwrap();
        state.release(Store::Epic, None);
        assert_eq!(state.status(Store::Epic).unread, Some(Unread::Broken));
        assert!(state.record(Store::Epic, &ListState::Missing("x")));
        assert!(state.record(Store::Epic, &ListState::Ok));
        assert_eq!(state.status(Store::Epic).unread, None);
    }

    #[test]
    fn the_sample_library_has_no_sync_to_wait_for() {
        assert!(SyncState::new(true).started());
        assert!(!SyncState::new(false).started());
    }
}
