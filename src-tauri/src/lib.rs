// Copyright © 2026 Collombaro. GPL-3.0-or-later, com termos adicionais em TRADEMARKS.md.

mod achievements;
mod backup;
mod commands;
mod compare;
mod credentials;
mod db;
mod demo;
mod diagnostics;
mod discord;
mod editions;
mod error;
mod extras;
mod fuzzy;
mod grouping;
mod import;
mod install;
mod installs;
mod lang;
mod library;
mod local_build;
mod login;
mod logs;
mod make_room;
mod memory;
mod metadata;
mod mods;
mod news;
mod nexus;
mod nxm;
mod offline;
mod play;
mod pr_builds;
mod report;
mod requirements;
mod saves;
mod scripts;
mod session;
mod settings;
mod shot;
mod sizes;
mod stats;
mod steam_downloads;
mod stores;
mod sync;
mod themes;
mod tools;
mod transfer;
mod update;
mod window;

use tauri::{Manager, WebviewWindowBuilder};

use db::Database;
use sync::SyncState;

pub fn run() {
    let diagnostics = diagnostics::requested_output();
    let demo = demo::requested();

    let mut builder = tauri::Builder::default();
    // Primeiro plugin, como a documentação pede. O diagnóstico roda à parte,
    // mesmo com o app aberto.
    if diagnostics.is_none() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
            nexus::receive(app, args);
        }));
    }

    builder
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(move |app| {
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            logs::init(&data_dir);
            let test_pr = pr_builds::running().filter(|_| !demo);
            let mut recreated = false;
            let database = if demo {
                Database::open_fresh(&data_dir.join("exemplo.db"))?
            } else if let Some(number) = test_pr {
                // A build de um PR nunca grava no banco da develop.
                let (database, redone) = pr_builds::database::open(
                    &data_dir.join("pr-teste"),
                    &data_dir.join("arcadia.db"),
                    number,
                    &db::migration_hashes(),
                )?;
                recreated = redone;
                database
            } else {
                Database::open(&data_dir.join("arcadia.db"))?
            };
            if demo {
                demo::seed(&mut database.lock())?;
            }
            // Um banco de antes dos grupos, ou regras novas numa atualização.
            grouping::regroup(&database.lock())?;
            app.manage(database);
            let builds = local_build::folder(app.handle())
                .unwrap_or_else(|_| data_dir.join(local_build::FOLDER));
            app.manage(pr_builds::new(&data_dir, builds, recreated));
            app.manage(offline::OfflineState::default());
            app.manage(SyncState::new(demo));
            app.manage(metadata::MetadataState::default());
            app.manage(play::Playing::default());
            app.manage(achievements::AchievementsState::default());

            if let Some(output) = diagnostics {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let code = diagnostics::run(&handle, output).await;
                    handle.exit(code);
                });
                return Ok(());
            }
            let config = &app.config().app.windows[0];
            // Antes de criar a janela, para ela não piscar com outro tema.
            let saved = settings::load(&app.state::<Database>().lock())?.theme;
            let theme = themes::find(&saved.0)?;
            let mut window = WebviewWindowBuilder::from_config(app.handle(), config)?
                .additional_browser_args(memory::BROWSER_ARGS)
                .theme(Some(theme.window_theme()));
            if let Some(ground) = theme.ground() {
                window = window.background_color(ground);
            }
            let window = if demo {
                window.title("Arcádia (exemplo)").build()?
            } else if cfg!(feature = "dev") {
                window.title("Arcádia Dev").build()?
            } else if let Some(number) = test_pr {
                window
                    .title(format!("Arcádia Teste, PR {number}"))
                    .build()?
            } else if cfg!(feature = "clean") {
                window.title("Arcádia Teste").build()?
            } else {
                window.build()?
            };
            memory::save_when_unfocused(&window);
            if !demo {
                session::recover(app.handle());
                sync::start_all(app.handle());
                install::start(app.handle());
                steam_downloads::start(app.handle());
                installs::watch(app.handle(), &window);
                pr_builds::start(app.handle());
                nexus::recover(&app.state::<Database>().lock())?;
                nexus::receive(app.handle(), std::env::args());
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::check_update,
            commands::install_update,
            commands::open_release_notes,
            commands::pr_state,
            commands::pr_login,
            commands::pr_logout,
            commands::list_prs,
            commands::test_pr,
            commands::cancel_pr_build,
            commands::install_pr_build,
            commands::return_to_develop,
            commands::open_github,
            commands::library_summary,
            commands::list_games,
            commands::get_game,
            commands::library_shelves,
            commands::random_game,
            commands::recap,
            commands::set_language,
            commands::pick_program,
            commands::add_manual_game,
            commands::remove_manual_game,
            commands::rename_manual_game,
            commands::pick_cover,
            commands::requirements,
            commands::mods,
            commands::has_mods,
            commands::open_workshop,
            commands::open_mod_site,
            commands::mod_downloads,
            commands::assign_mod,
            commands::discard_mod,
            commands::reveal_mod,
            commands::open_mod_page,
            commands::mod_arrival,
            commands::nexus_status,
            commands::connect_nexus,
            commands::disconnect_nexus,
            commands::receive_nexus_links,
            commands::open_nexus_keys,
            commands::news,
            commands::open_news,
            commands::achievements,
            commands::refresh_achievements,
            commands::achievements_overview,
            commands::achievements_progress,
            commands::refresh_all_achievements,
            commands::scripts,
            commands::save_scripts,
            commands::backup_saves,
            commands::save_backups,
            commands::restore_backup,
            commands::backups_size,
            commands::library_facets,
            commands::game_versions,
            commands::set_favorite,
            commands::set_hidden,
            commands::set_version_hidden,
            commands::pin_version,
            commands::join_games,
            commands::split_version,
            commands::keep_apart,
            commands::review,
            commands::owned,
            commands::archive,
            commands::make_room,
            commands::mark_bridge,
            commands::bridge_tests,
            commands::read_log,
            commands::log_ui_error,
            commands::report_draft,
            commands::send_report,
            commands::removed,
            commands::mark_removed_seen,
            commands::forget_removed,
            commands::keys,
            commands::add_key,
            commands::key_code,
            commands::set_key_redeemed,
            commands::delete_key,
            commands::open_redeem_page,
            commands::spending,
            commands::add_purchase,
            commands::delete_purchase,
            commands::vault,
            commands::set_vault_dir,
            commands::vault_job,
            commands::vault_task,
            commands::stop_vault,
            commands::delete_vaulted,
            commands::restore,
            commands::bridge,
            commands::disk,
            commands::enqueue,
            commands::downloads,
            commands::clear_downloads,
            commands::room,
            commands::look_up_size,
            commands::set_download,
            commands::open_steam_downloads,
            commands::uninstall,
            commands::import_folder,
            commands::import_library,
            commands::download_rules,
            commands::save_download_rules,
            commands::install_dirs,
            commands::set_install_dir,
            commands::compare_copies,
            commands::open_wiki_page,
            commands::game_copies,
            commands::play,
            commands::playing,
            commands::delete_shot,
            commands::edit_note,
            commands::pick_folder,
            commands::forget_install,
            commands::add_note,
            commands::skip_notes,
            commands::game_memory,
            commands::game_dlcs,
            commands::detect_stores,
            commands::drives,
            commands::move_download,
            commands::reinstall,
            commands::replace_program,
            commands::metadata_status,
            commands::save_igdb,
            commands::remove_igdb,
            commands::refresh_metadata,
            commands::cover_options,
            commands::set_cover,
            commands::get_settings,
            commands::save_settings,
            commands::list_themes,
            commands::check_tools,
            commands::check_credentials,
            commands::open_data_folder,
            commands::open_document,
            commands::detect_steam,
            commands::connect_steam,
            commands::open_epic_login,
            commands::connect_epic,
            commands::connect_store,
            commands::show_login,
            commands::cancel_login,
            commands::disconnect_store,
            commands::sync_library,
            commands::open_steam_key_page,
        ])
        .build(tauri::generate_context!())
        .expect("erro ao iniciar a Arcádia")
        .run(|_, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                tools::stop_all();
            }
        });
}
