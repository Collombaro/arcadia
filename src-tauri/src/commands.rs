//! Comandos que a interface chama. Nenhum devolve segredos. `connect_steam` e
//! `connect_epic` recebem o que a pessoa cola no formulário.

use futures_util::future::join_all;
use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use crate::achievements::{self, AchievementsState};
use crate::backup;
use crate::compare;
use crate::credentials::{self, SystemVault};
use crate::db::{self, Database};
use crate::error::{Problem, Result};
use crate::extras;
use crate::grouping;
use crate::import;
use crate::install;
use crate::library::{
    self, Candidate, Dlc, Duplicate, Facets, Game, GameFilter, GamePage, LibrarySummary, Owned,
    Shelves, Store, StoreSummary, Version,
};
use crate::login;
use crate::logs;
use crate::make_room;
use crate::metadata::{self, MetadataState};
use crate::mods;
use crate::news;
use crate::nexus;
use crate::offline;
use crate::play;
use crate::pr_builds;
use crate::report;
use crate::requirements;
use crate::saves;
use crate::scripts::{self, Scripts};
use crate::settings::{self, Settings};
use crate::sizes;
use crate::stats;
use crate::stores::{self, epic, steam};
use crate::sync::{self, SyncState, SyncStatus};
use crate::themes::{self, Theme};
use crate::tools::{Tool, ToolStatus};
use crate::update;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    version: String,
    database_path: String,
    schema_version: u32,
}

#[tauri::command(async)]
pub fn app_info(app: AppHandle, db: State<'_, Database>) -> Result<AppInfo> {
    Ok(AppInfo {
        version: report::version(&app),
        database_path: db.path.display().to_string(),
        schema_version: db::schema_version(&db.lock())?,
    })
}

#[tauri::command]
pub async fn check_update(app: AppHandle) -> Result<Option<update::Available>> {
    update::check(&app).await
}

#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<()> {
    update::install(&app).await
}

/// O endereço é fixo: a interface não escolhe o que abrir.
#[tauri::command]
pub fn open_release_notes(app: AppHandle) -> Result<()> {
    app.opener().open_url(
        "https://github.com/Collombaro/arcadia/releases/latest",
        None::<&str>,
    )?;
    Ok(())
}

#[tauri::command(async)]
pub fn pr_state(builds: State<'_, pr_builds::Shared>) -> Result<pr_builds::PrState> {
    builds.state()
}

/// Volta assim que o código chega; a autorização é esperada em segundo plano.
#[tauri::command]
pub async fn pr_login(builds: State<'_, pr_builds::Shared>) -> Result<()> {
    if let Some(wait) = builds.login().await? {
        let builds = builds.inner().clone();
        tauri::async_runtime::spawn(async move { builds.wait_login(wait).await });
    }
    Ok(())
}

#[tauri::command]
pub async fn pr_logout(builds: State<'_, pr_builds::Shared>) -> Result<()> {
    builds.logout().await
}

#[tauri::command]
pub async fn list_prs(builds: State<'_, pr_builds::Shared>) -> Result<Vec<pr_builds::PullRequest>> {
    builds.list().await
}

#[tauri::command]
pub async fn test_pr(
    app: AppHandle,
    builds: State<'_, pr_builds::Shared>,
    number: u32,
    head_sha: String,
) -> Result<()> {
    let run = builds.request(number, &head_sha).await?;
    pr_builds::follow_in_background(app, run);
    Ok(())
}

#[tauri::command]
pub async fn cancel_pr_build(builds: State<'_, pr_builds::Shared>) -> Result<()> {
    builds.cancel().await
}

#[tauri::command(async)]
pub fn install_pr_build(app: AppHandle, builds: State<'_, pr_builds::Shared>) -> Result<()> {
    if builds.ready()? {
        pr_builds::install_ready(&app)?;
    }
    Ok(())
}

#[tauri::command(async)]
pub fn return_to_develop(app: AppHandle) -> Result<()> {
    pr_builds::return_to_develop(&app)
}

/// A interface só escolhe a página; o endereço é montado no Rust.
#[tauri::command(async)]
pub fn open_github(
    app: AppHandle,
    builds: State<'_, pr_builds::Shared>,
    page: String,
    number: u32,
) -> Result<()> {
    if let Some(url) = builds.page(&page, number)? {
        app.opener().open_url(url, None::<&str>)?;
    }
    Ok(())
}

/// Onde fica cada documento do "Sobre". `None` para um nome que não existe.
fn document_page(document: &str, portuguese: bool) -> Option<String> {
    let file = match (document, portuguese) {
        ("privacy", true) => "PRIVACY.pt-BR.md",
        ("privacy", false) => "PRIVACY.md",
        ("trademarks", true) => "TRADEMARKS.pt-BR.md",
        ("trademarks", false) => "TRADEMARKS.md",
        ("license", _) => "LICENSE",
        _ => return None,
    };
    // A Arcádia Teste anda na frente da versão lançada, que é a que está na main.
    let branch = if cfg!(feature = "clean") {
        "develop"
    } else {
        "main"
    };
    Some(format!(
        "https://github.com/Collombaro/arcadia/blob/{branch}/{file}"
    ))
}

/// Abre um documento do projeto no navegador. A interface só escolhe entre os da lista.
#[tauri::command]
pub fn open_document(app: AppHandle, document: String, portuguese: bool) -> Result<()> {
    match document_page(&document, portuguese) {
        Some(page) => Ok(app.opener().open_url(page, None::<&str>)?),
        None => Ok(()),
    }
}

#[derive(Serialize)]
pub struct StoreStatus {
    #[serde(flatten)]
    summary: StoreSummary,
    #[serde(flatten)]
    sync: SyncStatus,
}

#[derive(Serialize)]
pub struct LibraryStatus {
    total: i64,
    family: Option<i64>,
    stores: Vec<StoreStatus>,
}

#[tauri::command(async)]
pub fn library_summary(
    db: State<'_, Database>,
    sync: State<'_, SyncState>,
) -> Result<LibraryStatus> {
    let LibrarySummary {
        total,
        family,
        stores,
    } = library::summary(&db.lock())?;
    let stores = stores
        .into_iter()
        .map(|summary| StoreStatus {
            sync: sync.status(summary.store),
            summary,
        })
        .collect();
    Ok(LibraryStatus {
        total,
        family,
        stores,
    })
}

#[tauri::command(async)]
pub fn list_games(
    db: State<'_, Database>,
    filter: GameFilter,
    offset: u32,
    limit: u32,
) -> Result<GamePage> {
    library::list_games(&db.lock(), &filter, offset, limit)
}

#[tauri::command(async)]
pub fn get_game(db: State<'_, Database>, id: i64, store: Option<Store>) -> Result<Option<Game>> {
    library::game(&db.lock(), id, store)
}

#[tauri::command(async)]
pub fn random_game(
    db: State<'_, Database>,
    filter: GameFilter,
    except: Option<i64>,
) -> Result<Option<Game>> {
    library::random_game(&db.lock(), &filter, except)
}

#[tauri::command]
pub fn set_language(language: String) {
    crate::lang::set(&language);
}

#[tauri::command(async)]
pub fn recap(db: State<'_, Database>, period: stats::Period, back: u32) -> Result<stats::Recap> {
    stats::recap(&db.lock(), period, back)
}

#[tauri::command]
pub async fn requirements(
    app: AppHandle,
    id: i64,
    store: Option<Store>,
) -> Result<requirements::Report> {
    requirements::check(&app, id, store).await
}

#[tauri::command]
pub async fn mods(app: AppHandle, id: i64) -> Result<Vec<mods::Mod>> {
    mods::of_game(&app, id).await
}

/// Se vale mostrar o link dos mods ao lado das conquistas.
#[tauri::command]
pub async fn has_mods(app: AppHandle, id: i64) -> Result<bool> {
    mods::any(&app, id).await
}

/// Abre a página de um item da Oficina.
#[tauri::command]
pub fn open_workshop(app: AppHandle, item: u64) -> Result<()> {
    let page = format!("https://steamcommunity.com/sharedfiles/filedetails/?id={item}");
    Ok(app.opener().open_url(page, None::<&str>)?)
}

/// Onde procurar mods do jogo, no navegador.
#[tauri::command]
pub async fn open_mod_site(app: AppHandle, id: i64, site: mods::Site) -> Result<()> {
    mods::open_site(&app, id, site).await
}

#[tauri::command(async)]
pub fn mod_downloads(db: State<'_, Database>, id: Option<i64>) -> Result<Vec<nexus::Item>> {
    nexus::list(&db.lock(), id)
}

#[tauri::command(async)]
pub fn assign_mod(app: AppHandle, id: i64, version: i64) -> Result<()> {
    nexus::assign(&app, id, version)
}

#[tauri::command(async)]
pub fn discard_mod(app: AppHandle, id: i64) -> Result<()> {
    nexus::discard(&app, id)
}

#[tauri::command(async)]
pub fn reveal_mod(app: AppHandle, id: i64) -> Result<()> {
    nexus::reveal(&app, id)
}

#[tauri::command(async)]
pub fn open_mod_page(app: AppHandle, id: i64) -> Result<()> {
    nexus::open_page(&app, id)
}

#[tauri::command]
pub fn mod_arrival() -> Option<nexus::Arrival> {
    nexus::take_arrival()
}

#[tauri::command(async)]
pub fn nexus_status() -> Result<nexus::Status> {
    nexus::status()
}

#[tauri::command]
pub async fn connect_nexus(key: String) -> Result<()> {
    nexus::connect(&key).await
}

#[tauri::command(async)]
pub fn disconnect_nexus() -> Result<()> {
    nexus::disconnect()
}

#[tauri::command(async)]
pub fn receive_nexus_links(on: bool) -> Result<()> {
    nexus::receive_links(on)
}

#[tauri::command(async)]
pub fn open_nexus_keys(app: AppHandle) -> Result<()> {
    nexus::open_keys_page(&app)
}

#[tauri::command]
pub async fn news(app: AppHandle, id: i64) -> Result<news::News> {
    news::of_game(&app, id).await
}

/// Abre uma notícia no navegador. Só endereços da Steam.
#[tauri::command]
pub fn open_news(app: AppHandle, url: String) -> Result<()> {
    match news::page(&url) {
        Some(page) => Ok(app.opener().open_url(page, None::<&str>)?),
        None => Ok(()),
    }
}

#[tauri::command(async)]
pub fn achievements(
    db: State<'_, Database>,
    id: i64,
) -> Result<Vec<achievements::CopyAchievements>> {
    achievements::of_group(&db.lock(), id)
}

#[tauri::command]
pub async fn refresh_achievements(app: AppHandle, id: i64) -> Result<()> {
    achievements::refresh_group(&app, id).await
}

#[tauri::command(async)]
pub fn achievements_overview(db: State<'_, Database>) -> Result<achievements::Overview> {
    achievements::overview(&db.lock())
}

#[tauri::command]
pub fn achievements_progress(state: State<'_, AchievementsState>) -> achievements::Progress {
    state.progress()
}

#[tauri::command(async)]
pub fn refresh_all_achievements(app: AppHandle) -> Result<()> {
    achievements::start(&app)
}

/// Deixa a pessoa escolher o programa do jogo. `None` se ela desistir.
#[tauri::command(async)]
pub fn pick_program(app: AppHandle) -> Option<String> {
    let mut dialog = app.dialog().file().set_title(crate::lang::pick(
        "Escolha o programa do jogo",
        "Choose the game program",
        "Elige el programa del juego",
    ));
    if cfg!(windows) {
        dialog = dialog.add_filter(
            crate::lang::pick(
                "Programas e atalhos",
                "Programs and shortcuts",
                "Programas y accesos directos",
            ),
            &["exe", "bat", "cmd"],
        );
    }
    dialog
        .blocking_pick_file()
        .and_then(|file| file.into_path().ok())
        .map(|path| path.display().to_string())
}

#[tauri::command(async)]
pub fn add_manual_game(
    app: AppHandle,
    db: State<'_, Database>,
    title: String,
    program: String,
) -> Result<()> {
    let program = program.trim().trim_matches('"');
    library::add_manual(&mut db.lock(), &title, std::path::Path::new(program))?;
    sync::announce(&app);
    metadata::start(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn rename_manual_game(
    app: AppHandle,
    db: State<'_, Database>,
    copy: i64,
    title: String,
) -> Result<()> {
    library::rename_manual(&mut db.lock(), copy, &title)?;
    sync::announce(&app);
    metadata::start(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn remove_manual_game(app: AppHandle, db: State<'_, Database>, copy: i64) -> Result<()> {
    library::remove_manual(&mut db.lock(), copy)?;
    sync::announce(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn scripts(db: State<'_, Database>, id: i64) -> Result<Scripts> {
    scripts::load(&db.lock(), id)
}

#[tauri::command(async)]
pub fn save_scripts(db: State<'_, Database>, id: i64, scripts: Scripts) -> Result<()> {
    scripts::save(&db.lock(), id, &scripts)
}

#[tauri::command]
pub async fn backup_saves(app: AppHandle, copy: i64) -> Result<String> {
    backup::now(&app, copy).await
}

#[tauri::command(async)]
pub fn save_backups(app: AppHandle, copy: i64) -> Result<Vec<backup::Backup>> {
    backup::list(&app, copy)
}

#[tauri::command]
pub async fn restore_backup(app: AppHandle, copy: i64, id: u64) -> Result<String> {
    backup::restore(&app, copy, id).await
}

#[tauri::command(async)]
pub fn backups_size(app: AppHandle) -> Result<i64> {
    backup::size(&app)
}

#[tauri::command(async)]
pub fn library_shelves(db: State<'_, Database>, store: Option<Store>) -> Result<Shelves> {
    library::shelves(&db.lock(), store)
}

#[tauri::command(async)]
pub fn library_facets(db: State<'_, Database>) -> Result<Facets> {
    library::facets(&db.lock())
}

#[tauri::command(async)]
pub fn game_versions(db: State<'_, Database>, id: i64) -> Result<Vec<Version>> {
    library::versions(&db.lock(), id)
}

#[tauri::command(async)]
pub fn set_favorite(app: AppHandle, db: State<'_, Database>, id: i64, value: bool) -> Result<()> {
    library::set_favorite(&db.lock(), id, value)?;
    sync::announce(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn set_hidden(app: AppHandle, db: State<'_, Database>, id: i64, value: bool) -> Result<()> {
    library::set_hidden(&mut db.lock(), id, value)?;
    sync::announce(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn set_version_hidden(
    app: AppHandle,
    db: State<'_, Database>,
    version: i64,
    value: bool,
) -> Result<()> {
    library::set_version_hidden(&mut db.lock(), version, value)?;
    sync::announce(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn pin_version(
    app: AppHandle,
    db: State<'_, Database>,
    version: i64,
    value: bool,
) -> Result<()> {
    library::pin_version(&db.lock(), version, value)?;
    sync::announce(&app);
    Ok(())
}

/// Junta os jogos das duas versões e devolve o grupo que ficou.
#[tauri::command(async)]
pub fn join_games(
    app: AppHandle,
    db: State<'_, Database>,
    version: i64,
    other: i64,
) -> Result<Option<i64>> {
    let group = {
        let conn = &mut db.lock();
        grouping::join(conn, version, other)?;
        grouping::group_of(conn, version)?
    };
    sync::announce(&app);
    Ok(group)
}

#[tauri::command(async)]
pub fn split_version(app: AppHandle, db: State<'_, Database>, version: i64) -> Result<()> {
    grouping::split(&mut db.lock(), version)?;
    sync::announce(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn keep_apart(app: AppHandle, db: State<'_, Database>, version: i64, other: i64) -> Result<()> {
    grouping::keep_apart(&mut db.lock(), version, other)?;
    sync::announce(&app);
    Ok(())
}

#[derive(Serialize)]
pub struct Review {
    duplicates: Vec<Duplicate>,
    suggestions: Vec<[Candidate; 2]>,
}

#[tauri::command(async)]
pub fn review(db: State<'_, Database>) -> Result<Review> {
    let conn = db.lock();
    let suggestions = grouping::suggestions(&conn)?
        .into_iter()
        .map(|s| {
            Ok([
                library::candidate(&conn, s.game)?,
                library::candidate(&conn, s.other)?,
            ])
        })
        .collect::<Result<_>>()?;
    Ok(Review {
        duplicates: library::duplicates(&conn)?,
        suggestions,
    })
}

#[tauri::command(async)]
pub fn owned(db: State<'_, Database>, title: String) -> Result<Owned> {
    library::owned(&db.lock(), &title)
}

#[tauri::command(async)]
pub fn metadata_status(state: State<'_, MetadataState>) -> Result<metadata::Status> {
    metadata::status(&state)
}

#[tauri::command]
pub async fn save_igdb(app: AppHandle, id: String, secret: String) -> Result<()> {
    metadata::save_igdb(&app, &id, &secret).await
}

#[tauri::command(async)]
pub fn remove_igdb() -> Result<()> {
    metadata::remove_igdb()
}

#[tauri::command(async)]
pub fn refresh_metadata(app: AppHandle) {
    metadata::start(&app);
}

#[tauri::command]
pub async fn cover_options(app: AppHandle, version: i64) -> Result<Vec<String>> {
    metadata::covers(&app, version).await
}

#[tauri::command(async)]
pub fn set_cover(
    app: AppHandle,
    db: State<'_, Database>,
    version: i64,
    url: Option<String>,
) -> Result<()> {
    metadata::set_cover(&db.lock(), version, url.as_deref())?;
    sync::announce(&app);
    Ok(())
}

/// Deixa a pessoa escolher uma imagem do PC para a capa. `false` se ela desistir.
#[tauri::command(async)]
pub fn pick_cover(app: AppHandle, db: State<'_, Database>, version: i64) -> Result<bool> {
    let image = app
        .dialog()
        .file()
        .set_title(crate::lang::pick(
            "Escolha a imagem da capa",
            "Choose the cover image",
            "Elige la imagen de la portada",
        ))
        .add_filter(
            crate::lang::pick("Imagens", "Images", "Imágenes"),
            &["jpg", "jpeg", "png", "webp"],
        )
        .blocking_pick_file()
        .and_then(|file| file.into_path().ok());
    let Some(image) = image else {
        return Ok(false);
    };
    let cover = metadata::local_cover(&image)?;
    metadata::set_cover(&db.lock(), version, Some(&cover))?;
    sync::announce(&app);
    Ok(true)
}

#[tauri::command(async)]
pub fn game_dlcs(db: State<'_, Database>, id: i64) -> Result<Vec<Dlc>> {
    library::dlcs(&db.lock(), id)
}

#[tauri::command(async)]
pub fn game_copies(app: AppHandle, db: State<'_, Database>, id: i64) -> Result<Vec<play::Copy>> {
    let mut copies = play::copies(&db.lock(), id)?;
    for copy in copies.iter_mut().filter(|copy| copy.installed) {
        copy.archived = saves::has_archive(&app, copy.copy_id);
    }
    Ok(copies)
}

#[tauri::command]
pub async fn play(app: AppHandle, copy: i64) -> std::result::Result<(), Problem> {
    play::launch(&app, copy).await.map_err(|e| {
        logs::game_error(&app, "abrir", copy, &e.to_string());
        e.into()
    })
}

#[tauri::command(async)]
pub fn replace_program(
    app: AppHandle,
    db: State<'_, Database>,
    copy: i64,
    program: String,
) -> Result<()> {
    library::replace_program(&db.lock(), copy, std::path::Path::new(&program))?;
    sync::announce(&app);
    Ok(())
}

/// Os jogos abertos ou abrindo.
#[tauri::command(async)]
pub fn playing(
    db: State<'_, Database>,
    playing: State<'_, play::Playing>,
) -> Result<Vec<play::NowPlaying>> {
    play::now_playing(&db.lock(), &playing)
}

#[tauri::command(async)]
pub fn add_note(db: State<'_, Database>, version: i64, note: String) -> Result<()> {
    play::add_note(&db.lock(), version, &note)
}

#[tauri::command(async)]
pub fn edit_note(db: State<'_, Database>, id: i64, note: String) -> Result<()> {
    play::edit_note(&db.lock(), id, &note)
}

#[tauri::command(async)]
pub fn delete_shot(db: State<'_, Database>, id: i64) -> Result<()> {
    play::delete_shot(&db.lock(), id)
}

#[tauri::command(async)]
pub fn skip_notes(db: State<'_, Database>, id: i64, value: bool) -> Result<()> {
    play::skip_notes(&db.lock(), id, value)
}

#[tauri::command(async)]
pub fn game_memory(db: State<'_, Database>, id: i64) -> Result<play::Memory> {
    play::memory(&db.lock(), id)
}

#[tauri::command]
pub async fn compare_copies(app: AppHandle, id: i64) -> Result<compare::Comparison> {
    compare::compare(&app, id).await
}

#[tauri::command(async)]
pub fn enqueue(
    app: AppHandle,
    copy: i64,
    action: install::Action,
    drive: Option<String>,
) -> Result<()> {
    install::enqueue(&app, copy, action, drive.as_deref())
}

/// Onde o jogo ficaria, com o espaço livre e o tamanho dele, se já se sabe.
#[tauri::command(async)]
pub fn room(app: AppHandle, copy: i64) -> Result<Option<sizes::Room>> {
    sizes::room(&app, copy)
}

/// Pergunta o tamanho à loja. `true` se há algo novo em `room`.
#[tauri::command]
pub async fn look_up_size(app: AppHandle, copy: i64) -> Result<bool> {
    sizes::look_up(&app, copy).await
}

#[tauri::command(async)]
pub fn downloads(app: AppHandle) -> Result<Vec<install::Download>> {
    install::view(&app)
}

#[tauri::command(async)]
pub fn clear_downloads(app: AppHandle) -> Result<()> {
    install::clear(&app)
}

#[tauri::command(async)]
pub fn set_download(app: AppHandle, id: i64, state: String) -> Result<()> {
    install::set_state(&app, id, &state)
}

#[tauri::command]
pub async fn reinstall(app: AppHandle, copy: i64) -> Result<()> {
    install::reinstall(&app, copy).await
}

#[tauri::command(async)]
pub fn drives() -> Vec<install::Drive> {
    install::drives()
}

#[tauri::command(async)]
pub fn move_download(app: AppHandle, id: i64, drive: String) -> Result<()> {
    install::move_to(&app, id, &drive)
}

#[tauri::command]
pub async fn uninstall(app: AppHandle, copy: i64) -> Result<Option<i64>> {
    install::uninstall(&app, copy).await
}

#[tauri::command]
pub async fn import_folder(app: AppHandle, copy: i64, path: String) -> Result<String> {
    install::import(&app, copy, &path).await
}

/// Traz coleções, favoritos e ocultos de outro programa. O do Playnite é um
/// arquivo que a pessoa escolhe: `None` se ela desistir.
#[tauri::command(async)]
pub fn import_library(app: AppHandle, source: import::Source) -> Result<Option<import::Summary>> {
    let file = if source == import::Source::Playnite {
        let dialog = app
            .dialog()
            .file()
            .set_title(crate::lang::pick(
                "Escolha o arquivo exportado do Playnite",
                "Choose the file exported from Playnite",
                "Elige el archivo exportado de Playnite",
            ))
            .add_filter("CSV", &["csv"]);
        let Some(file) = dialog.blocking_pick_file() else {
            return Ok(None);
        };
        file.into_path().ok()
    } else {
        None
    };
    let summary = import::run(&mut app.state::<Database>().lock(), source, file.as_deref())?;
    sync::announce(&app);
    Ok(Some(summary))
}

/// Deixa a pessoa escolher uma pasta. `None` se ela desistir.
#[tauri::command(async)]
pub fn pick_folder(app: AppHandle, start: Option<String>) -> Option<String> {
    let mut dialog = app.dialog().file().set_title(crate::lang::pick(
        "Escolha a pasta",
        "Choose the folder",
        "Elige la carpeta",
    ));
    if let Some(start) = start.filter(|path| std::path::Path::new(path).is_dir()) {
        dialog = dialog.set_directory(start);
    }
    dialog
        .blocking_pick_folder()
        .and_then(|folder| folder.into_path().ok())
        .map(|path| path.display().to_string())
}

/// O jogo não está mais neste PC, e a Arcádia ainda não sabia.
#[tauri::command]
pub async fn forget_install(app: AppHandle, copy: i64) -> Result<()> {
    install::forget(&app, copy).await
}

#[tauri::command(async)]
pub fn download_rules(db: State<'_, Database>) -> Result<settings::Downloads> {
    settings::downloads(&db.lock())
}

#[tauri::command(async)]
pub fn save_download_rules(db: State<'_, Database>, rules: settings::Downloads) -> Result<()> {
    settings::save_downloads(&db.lock(), &rules)
}

/// A pasta de instalação de cada loja que a Arcádia instala.
#[tauri::command(async)]
pub fn install_dirs(app: AppHandle) -> Result<Vec<(Store, String)>> {
    [Store::Gog, Store::Epic, Store::Amazon]
        .into_iter()
        .map(|store| Ok((store, install::folder(&app, store)?.display().to_string())))
        .collect()
}

#[tauri::command(async)]
pub fn set_install_dir(db: State<'_, Database>, store: Store, path: String) -> Result<()> {
    settings::set_install_dir(&db.lock(), store, &path)
}

#[tauri::command]
pub async fn archive(app: AppHandle, copy: i64) -> Result<Option<i64>> {
    saves::archive(&app, copy).await
}

/// Que jogos parados arquivar para a instalação desta cópia caber.
#[tauri::command]
pub async fn make_room(app: AppHandle, copy: i64) -> Result<Option<make_room::Plan>> {
    make_room::plan(&app, copy).await
}

#[tauri::command(async)]
pub fn restore(app: AppHandle, copy: i64) -> Result<String> {
    saves::restore(&app, copy)
}

#[tauri::command]
pub async fn bridge(app: AppHandle, from: i64, to: i64) -> Result<String> {
    saves::bridge(&app, from, to).await
}

#[tauri::command(async)]
pub fn mark_bridge(db: State<'_, Database>, from: i64, to: i64, works: bool) -> Result<()> {
    saves::mark_bridge(&db.lock(), from, to, works)
}

#[tauri::command(async)]
pub fn bridge_tests(db: State<'_, Database>) -> Result<Vec<saves::BridgeTest>> {
    saves::bridge_tests(&db.lock())
}

#[tauri::command(async)]
pub fn read_log(app: AppHandle) -> Result<String> {
    logs::tail(&app)
}

#[tauri::command(async)]
pub fn report_draft(app: AppHandle, db: State<'_, Database>) -> Result<report::Draft> {
    report::draft(&app, db::schema_version(&db.lock())?)
}

#[tauri::command]
pub async fn send_report(report: report::Report) -> Result<()> {
    report::send(&report).await
}

#[tauri::command]
pub fn log_ui_error(message: String) {
    logs::error("tela", &message);
}

#[tauri::command(async)]
pub fn disk(app: AppHandle) -> Result<Vec<saves::Disk>> {
    saves::disk(&app)
}

#[tauri::command(async)]
pub fn removed(db: State<'_, Database>) -> Result<Vec<extras::Removed>> {
    extras::removed(&db.lock())
}

#[tauri::command(async)]
pub fn mark_removed_seen(db: State<'_, Database>) -> Result<()> {
    extras::mark_seen(&db.lock())
}

#[tauri::command(async)]
pub fn forget_removed(db: State<'_, Database>, id: i64) -> Result<()> {
    extras::forget(&db.lock(), id)
}

#[tauri::command(async)]
pub fn keys(db: State<'_, Database>) -> Result<Vec<extras::Key>> {
    extras::keys(&db.lock())
}

#[tauri::command(async)]
pub fn add_key(db: State<'_, Database>, key: extras::NewKey) -> Result<()> {
    extras::add_key(&db.lock(), &SystemVault, &key)
}

#[tauri::command(async)]
pub fn key_code(id: i64) -> Result<String> {
    extras::key_code(&SystemVault, id)
}

#[tauri::command(async)]
pub fn set_key_redeemed(db: State<'_, Database>, id: i64, redeemed: bool) -> Result<()> {
    extras::set_redeemed(&db.lock(), id, redeemed)
}

#[tauri::command(async)]
pub fn delete_key(db: State<'_, Database>, id: i64) -> Result<()> {
    extras::delete_key(&db.lock(), &SystemVault, id)
}

/// Abre no navegador a página do jogo no PCGamingWiki.
#[tauri::command(async)]
pub fn open_wiki_page(app: AppHandle, db: State<'_, Database>, id: i64) -> Result<()> {
    let page = compare::wiki_page(&db.lock(), id)?;
    Ok(app.opener().open_url(page, None::<&str>)?)
}

/// Abre a página em que a loja recebe uma chave. O código não vai no endereço.
#[tauri::command]
pub fn open_redeem_page(app: AppHandle, store: String) -> Result<()> {
    match extras::redeem_page(&store) {
        Some(page) => Ok(app.opener().open_url(page, None::<&str>)?),
        None => Ok(()),
    }
}

#[tauri::command(async)]
pub fn spending(db: State<'_, Database>) -> Result<extras::Spending> {
    extras::spending(&db.lock())
}

#[tauri::command(async)]
pub fn add_purchase(
    db: State<'_, Database>,
    title: String,
    store: String,
    cents: i64,
    bought: Option<String>,
) -> Result<()> {
    extras::add_purchase(&db.lock(), &title, &store, cents, bought.as_deref())
}

#[tauri::command(async)]
pub fn delete_purchase(db: State<'_, Database>, id: i64) -> Result<()> {
    extras::delete_purchase(&db.lock(), id)
}

#[tauri::command(async)]
pub fn vault(db: State<'_, Database>) -> Result<offline::Vaulted> {
    offline::list(&db.lock())
}

#[tauri::command(async)]
pub fn set_vault_dir(db: State<'_, Database>, path: String) -> Result<()> {
    settings::set_vault_dir(&db.lock(), &path)
}

#[tauri::command]
pub fn vault_job(state: State<'_, offline::OfflineState>) -> offline::Job {
    offline::job(&state)
}

#[tauri::command]
pub fn stop_vault() {
    offline::stop();
}

#[tauri::command(async)]
pub fn delete_vaulted(app: AppHandle, copy: i64) -> Result<u64> {
    offline::delete(&app, copy)
}

#[tauri::command]
pub async fn vault_task(app: AppHandle, task: offline::Task, copy: Option<i64>) -> Result<()> {
    offline::start(&app, task, copy)
}

#[tauri::command(async)]
pub fn get_settings(db: State<'_, Database>) -> Result<Settings> {
    settings::load(&db.lock())
}

#[tauri::command(async)]
pub fn save_settings(app: AppHandle, db: State<'_, Database>, settings: Settings) -> Result<()> {
    settings::save(&db.lock(), &settings)?;
    dress(&app, &themes::find(&settings.theme.0)?);
    Ok(())
}

#[tauri::command(async)]
pub fn list_themes() -> Result<Vec<Theme>> {
    themes::list()
}

/// A barra de título e o fundo da janela acompanham o tema.
fn dress(app: &AppHandle, theme: &Theme) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_theme(Some(theme.window_theme()));
        let _ = window.set_background_color(theme.ground());
    }
}

#[tauri::command]
pub async fn check_tools(app: AppHandle) -> Result<Vec<ToolStatus>> {
    Ok(join_all(Tool::ALL.map(|tool| tool.status(&app))).await)
}

#[tauri::command(async)]
pub fn check_credentials() -> Result<()> {
    credentials::self_test(&SystemVault)
}

#[tauri::command(async)]
pub fn open_data_folder(app: AppHandle, db: State<'_, Database>) -> Result<()> {
    Ok(app.opener().reveal_item_in_dir(&db.path)?)
}

/// Conta que está logada na Steam deste computador, para preencher o formulário.
#[tauri::command(async)]
pub fn detect_stores() -> Vec<stores::Found> {
    stores::detect()
}

#[tauri::command(async)]
pub fn detect_steam() -> Option<steam::LocalAccount> {
    steam::local_account(&steam::root()?)
}

#[tauri::command(async)]
pub fn open_steam_key_page(app: AppHandle) -> Result<()> {
    Ok(app.opener().open_url(steam::KEY_PAGE, None::<&str>)?)
}

#[tauri::command]
pub async fn connect_steam(app: AppHandle, key: String, profile: String) -> Result<()> {
    sync::connect_steam(&app, key.trim(), profile.trim()).await
}

#[tauri::command(async)]
pub fn open_epic_login(app: AppHandle) -> Result<()> {
    Ok(app
        .opener()
        .open_url(epic::BROWSER_LOGIN_URL, None::<&str>)?)
}

#[tauri::command]
pub async fn connect_epic(app: AppHandle, code: String) -> Result<()> {
    sync::connect_epic(&app, &code).await
}

/// Abre a janela de login da loja. Devolve `false` se a pessoa fechar a janela.
#[tauri::command]
pub async fn connect_store(app: AppHandle, store: Store) -> Result<bool> {
    sync::connect(&app, store).await
}

#[tauri::command]
pub fn show_login(app: AppHandle) -> Result<()> {
    login::show(&app)
}

#[tauri::command]
pub fn cancel_login(app: AppHandle) -> Result<()> {
    login::cancel(&app)
}

#[tauri::command]
pub async fn disconnect_store(app: AppHandle, store: Store) -> Result<()> {
    sync::disconnect(&app, store).await
}

/// Começa em segundo plano; o andamento aparece em `library_summary`.
#[tauri::command(async)]
pub fn sync_library(app: AppHandle, store: Option<Store>) {
    match store {
        Some(store) => sync::start(&app, store),
        None => sync::start_all(&app),
    }
}

#[tauri::command(async)]
pub fn open_steam_downloads(app: AppHandle) -> Result<()> {
    install::open_steam_downloads(&app)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn about_links_only_open_project_documents() {
        let page = |document, portuguese| document_page(document, portuguese);
        assert!(
            page("privacy", true)
                .unwrap()
                .ends_with("/PRIVACY.pt-BR.md")
        );
        assert!(page("privacy", false).unwrap().ends_with("/PRIVACY.md"));
        assert!(
            page("trademarks", true)
                .unwrap()
                .ends_with("/TRADEMARKS.pt-BR.md")
        );
        assert!(page("license", false).unwrap().ends_with("/LICENSE"));
        assert_eq!(page("../../segredo", true), None);
    }
}
