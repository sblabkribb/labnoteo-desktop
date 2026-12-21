use tauri::Manager;

pub mod assistant;
pub mod bridge;
pub mod gitsync;
pub mod index;
pub mod mcp;
pub mod net;
pub mod pet;
pub mod print;
pub mod scan;
pub mod skins;
pub mod skill;
pub mod ui_prefs;
pub mod vault;

pub mod app {
    #[tauri::command]
    pub fn app_version() -> String {
        env!("CARGO_PKG_VERSION").to_string()
    }
}

/// Registers every IPC command on a builder. A macro so the IPC round-trip
/// test registers exactly what the app does (it needs the mock runtime).
#[macro_export]
macro_rules! register_commands {
    ($builder:expr) => {
        $builder.invoke_handler(tauri::generate_handler![
            $crate::app::app_version,
            $crate::vault::vault_open,
            $crate::vault::vault_create,
            $crate::vault::vault_current,
            $crate::vault::tree::vault_tree,
            $crate::vault::fs::vault_read,
            $crate::vault::fs::vault_write,
            $crate::vault::fs::vault_modify,
            $crate::vault::fs::vault_exists,
            $crate::vault::fs::vault_mkdir,
            $crate::vault::fs::vault_list,
            $crate::vault::fs::vault_remove,
            $crate::vault::fs::vault_rmdir,
            $crate::vault::fs::vault_rename,
            $crate::vault::fs::vault_trash,
            $crate::vault::fs::vault_read_image,
            $crate::vault::fs::vault_list_images,
            $crate::vault::fs::vault_write_image,
            $crate::vault::fs::scan_write_image,
            $crate::vault::attach::vault_open_default,
            $crate::vault::attach::vault_reveal,
            $crate::vault::attach::vault_read_bytes,
            $crate::vault::attach::vault_file_info,
            $crate::vault::attach::vault_write_attachment,
            $crate::vault::settings::settings_vault_read,
            $crate::vault::settings::settings_vault_write,
            $crate::vault::settings::settings_connections,
            $crate::vault::settings::settings_import_plugin,
            $crate::vault::settings::settings_plugin_llm_key,
            $crate::vault::settings::settings_import_llm_key,
            $crate::ui_prefs::ui_prefs_read,
            $crate::ui_prefs::ui_prefs_write,
            $crate::bridge::ui_handoff_write,
            $crate::index::index_rebuild,
            $crate::index::index_upsert,
            $crate::index::index_remove,
            $crate::index::search,
            $crate::index::index_search_in,
            $crate::index::index_bodies,
            $crate::vault::journal::link_journal_read,
            $crate::vault::journal::link_journal_write_header,
            $crate::vault::journal::link_journal_write_note,
            $crate::vault::journal::link_journal_clear,
            $crate::net::secrets::secret_set,
            $crate::net::secrets::secret_clear,
            $crate::net::secrets::secret_status,
            $crate::net::import::integration_import_pick,
            $crate::net::import::integration_import_bytes,
            $crate::net::import::integration_import_delete,
            $crate::net::net_cancel,
            $crate::net::partbank::partbank_request,
            $crate::net::partbank::partbank_probe,
            $crate::net::partbank::partbank_read,
            $crate::net::llm::llm_chat,
            $crate::net::llm::llm_probe,
            $crate::net::stream::llm_chat_stream,
            $crate::net::bfw::bfw_request,
            $crate::net::bfw::bfw_probe,
            $crate::net::bfw::bfw_base,
            $crate::net::bfw::bfw_generate_notes,
            $crate::net::store::partbank_catalog_list,
            $crate::net::store::partbank_catalog_read,
            $crate::net::store::partbank_catalog_write,
            $crate::net::store::integration_state_read,
            $crate::net::store::integration_state_write,
            // The MCP client: RAPID and BioModel Portal presets plus custom servers.
            $crate::net::mcp_client::mcp_client_secret_set,
            $crate::net::mcp_client::mcp_client_secret_clear,
            $crate::net::mcp_client::mcp_client_secret_status,
            $crate::net::mcp_client::mcp_client_connect,
            $crate::net::mcp_client::mcp_client_call,
            $crate::net::mcp_client::mcp_client_disconnect,
            $crate::net::mcp_client::mcp_client_forget,
            $crate::net::mcp_client::mcp_client_tools_cached,
            // Built-in literature search (spec §8): PubMed now and more sources later.
            $crate::net::scholar::scholar_search,
            $crate::net::scholar::scholar_get,
            // SP7 Part A
            $crate::vault::fs::vault_created_times,
            $crate::print::print_open_in_browser,
            // SP7 Part B
            $crate::net::slack::slack_call,
            $crate::net::slack::slack_download,
            $crate::scan::scan_folder_choose,
            $crate::scan::scan_folder_clear,
            $crate::scan::scan_folder_set_mode,
            $crate::scan::scan_folder_status,
            $crate::scan::scan_folder_list,
            $crate::scan::scan_folder_prune_baseline,
            $crate::scan::scan_folder_read,
            $crate::scan::scan_folder_move,
            $crate::scan::scan_folder_watch,
            // SP7 Part C
            $crate::mcp::token::mcp_token_status,
            $crate::mcp::token::mcp_token_regenerate,
            $crate::mcp::token::mcp_token_copy,
            $crate::mcp::bridge::mcp_start,
            $crate::mcp::bridge::mcp_stop,
            $crate::mcp::bridge::mcp_status,
            $crate::mcp::bridge::mcp_claim,
            $crate::mcp::bridge::mcp_reply,
            $crate::mcp::bridge::mcp_drain,
            // SP6-B1: "Open labnoteO link" reads a link off the clipboard from Rust.
            $crate::mcp::clipboard::clipboard_labnoteo_link,
            // Steps 4 + 5: the labnoteO SKILL.md installer (explicit click only).
            $crate::skill::skill_status,
            $crate::skill::skill_install,
            $crate::skill::skill_save_as,
            // The assistant's chat history per experiment folder (app data dir).
            $crate::assistant::history::assistant_history_read,
            $crate::assistant::history::assistant_history_write,
            $crate::assistant::history::assistant_history_clear,
            $crate::assistant::history::assistant_history_clear_all,
            $crate::assistant::history::assistant_history_stats,
            // The per-PC assistant.json and SearXNG web search (assistant Task 12).
            $crate::assistant::config::assistant_config_read,
            $crate::assistant::config::assistant_config_write,
            $crate::net::web_search::web_search,
            $crate::net::web_search::web_search_probe,
            // SSRF-guarded readable page fetch (assistant Task 13).
            $crate::net::fetch_page::fetch_page,
            // Installed assistant skins in the app data dir (assistant Task 16).
            $crate::skins::store::skin_install,
            $crate::skins::store::skin_list,
            $crate::skins::store::skin_read,
            $crate::skins::store::skin_remove,
            // Import and export pack files through Rust's own dialogs (assistant Task 17).
            $crate::skins::store::skin_import_pick,
            $crate::skins::store::skin_staging_discard,
            $crate::skins::store::skin_export,
            // Skin editor-lite: picked PNG sheets and the built pack (assistant Task 18).
            $crate::skins::store::skin_pick_sheet,
            $crate::skins::store::skin_build,
            $crate::skins::store::skin_export_staged,
            // The community gallery (assistant Task 19): index from assistant.json and verified downloads and the submit page.
            $crate::skins::gallery::skin_gallery_index,
            $crate::skins::gallery::skin_gallery_fetch,
            $crate::skins::gallery::skin_submit_open,
            // GitHub upload: app-wide settings (offline and Rust-only state).
            $crate::gitsync::state::github_app_settings_get,
            $crate::gitsync::state::github_app_settings_set,
            // GitHub sign-in (device flow and pasted token) plus account and sign-out.
            $crate::net::github::auth::github_sign_in_start,
            $crate::net::github::auth::github_sign_in_wait,
            $crate::net::github::auth::github_account,
            $crate::net::github::auth::github_sign_out,
            $crate::net::github::auth::github_set_token,
            // GitHub destination: owner list and repo-name check and linking an existing repo.
            $crate::net::github::repos::github_owners,
            $crate::net::github::repos::github_name_check,
            $crate::net::github::repos::github_resolve_repo,
            // GitHub upload plan (walk and scan and compare; local only and no network).
            $crate::gitsync::plan::github_plan,
            // GitHub upload and status and default owner and disconnect (all but the upload offline).
            $crate::gitsync::upload::github_upload,
            $crate::gitsync::upload::github_retry,
            $crate::gitsync::upload::github_folder_status,
            $crate::gitsync::upload::github_statuses,
            $crate::gitsync::upload::github_default_owner_get,
            $crate::gitsync::upload::github_default_owner_set,
            $crate::gitsync::upload::github_unlink,
            // The desktop pet
            $crate::pet::commands::pet_start,
            $crate::pet::commands::pet_close,
            $crate::pet::commands::pet_geometry,
            $crate::pet::commands::pet_set_layout,
            $crate::pet::commands::pet_hide,
            $crate::pet::commands::pet_open_main,
            $crate::pet::commands::pet_quiet_get,
            $crate::pet::commands::pet_quiet_set,
            $crate::pet::commands::pet_panel_size,
            $crate::pet::commands::pet_start_failed,
            $crate::pet::commands::pet_subscribe,
            $crate::pet::commands::pet_relay,
            $crate::pet::commands::pet_to_main,
        ])
    };
}

/// How long app exit waits for MCP client sessions to be ended.
pub const MCP_CLOSE_ON_EXIT: std::time::Duration = std::time::Duration::from_secs(2);

/// How long `setup` waits before showing a main window the front end never showed.
pub const SHOW_FALLBACK: std::time::Duration = std::time::Duration::from_secs(3);

/// Shows the window unless it is already visible. Errors are ignored: this is
/// a last-resort fallback and there is nothing better to do with them.
pub fn show_if_hidden<R: tauri::Runtime>(window: &tauri::WebviewWindow<R>) {
    if !window.is_visible().unwrap_or(false) {
        let _ = window.show();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // A test exe built with `e2e-fakes` reads its fake loopback ports once,
    // here; a release build has no such feature and never reads the variable.
    #[cfg(feature = "e2e-fakes")]
    let _ = net::fetch_page::app_policy();
    let context = tauri::generate_context!();
    // From 0.2.8 updates come from Biofoundry Workbench, whose versions are lower (bridge.rs).
    let workbench_id = bridge::workbench_id_for(&context.config().identifier);
    register_commands!(tauri::Builder::default())
        .plugin(tauri_plugin_dialog::init())
        .plugin(
            tauri_plugin_updater::Builder::new()
                .default_version_comparator(move |current, remote| {
                    let local = std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from);
                    bridge::offer(&current.to_string(), &remote.version.to_string(), bridge::workbench_ran(local.as_deref(), workbench_id))
                })
                .build(),
        )
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_opener::init())
        .manage(vault::VaultState::default())
        // Requests in flight (cancellable by id) and the PartBank web pacing gate.
        .manage(net::NetState::default())
        // Open MCP client sessions, by server id (ended on vault switch and exit).
        .manage(net::mcp_client::McpClients::default())
        // The GitHub sign-in: the device session and the forget-on-exit token.
        .manage(net::github::GithubState::default())
        // The scan folder's watcher (SP7 B4); started by `scan_folder_watch` / `scan_folder_choose`.
        .manage(scan::ScanFolderState::default())
        // SP7 Part C: the MCP server's state (the in-memory token copy) and
        // the clipboard the token is copied to from Rust (C5).
        .manage(mcp::McpState::default())
        .manage(mcp::ClipState(std::sync::Arc::new(mcp::ArboardClipboard)))
        // The skill installer's home folder (USERPROFILE, then HOME).
        .manage(skill::SkillPaths::from_env())
        // Skin packs validated by Rust and waiting for an explicit install (in memory only).
        .manage(skins::SkinStaging::default())
        // PNG sheets picked in the skin editor-lite, re-encoded, under random tokens (in memory only).
        .manage(skins::SheetStaging::default())
        // The gallery index fetched last; downloads take an entry id from it only.
        .manage(skins::GalleryState::default())
        // The desktop pet window's runtime state (hidden for now, sprite anchor, saved position); created by `pet_start`.
        .manage(pet::commands::PetRuntime::default())
        .on_window_event(|window, event| {
            pet::window::on_window_event(window, event);
            // The pet alone would keep the process alive once the main window is gone.
            if window.label() == "main" && matches!(event, tauri::WindowEvent::Destroyed) {
                if let Some(pet) = window.app_handle().get_webview_window(pet::window::LABEL) {
                    let _ = pet.destroy();
                }
            }
        })
        // SP7 Part C: a page load in the main webview (reload, navigation,
        // crash recovery) stops the MCP server and fails its pending calls,
        // from Rust, because JS cannot reliably invoke during unload (C3).
        // The vault effect starts it again.
        .on_page_load(|webview, payload| {
            if webview.label() == "main" && payload.event() == tauri::webview::PageLoadEvent::Started {
                mcp::page_load_started(&webview.state::<mcp::McpState>());
            }
        })
        .setup(|app| {
            // Never abort startup over where the last vault is remembered: fall
            // back to the temp dir (the choice is then just not kept long-term).
            let dir = app
                .path()
                .app_config_dir()
                .unwrap_or_else(|_| std::env::temp_dir().join("kr.sblab.labnoteo"));
            app.manage(vault::SettingsFile(dir.join("settings.json")));
            // The pet's position and quiet mode live beside settings.json (pet-window.json).
            *app.state::<pet::commands::PetRuntime>().config_dir.lock().unwrap_or_else(|e| e.into_inner()) = Some(dir.clone());
            // The search index is a cache and lives in the app data dir, never
            // in a vault. Same fallback as above: never abort startup over it.
            let data = app
                .path()
                .app_local_data_dir()
                .unwrap_or_else(|_| std::env::temp_dir().join("kr.sblab.labnoteo"));
            app.manage(index::IndexState::new(data.join("index")));
            // The link-update journal (rename recovery and undo), also outside every vault.
            app.manage(vault::LinkJournalDir(data.join("link-journal")));
            // Offline PartBank catalogs and integration state, per vault and
            // never in the vault (D13).
            app.manage(net::IntegrationDirs(data.join("integrations")));
            // The assistant's chat history and installed skins, never in a vault.
            app.manage(assistant::AssistantDirs(data.join("assistant")));
            // Integration keys: Windows Credential Manager only, never a file (D6).
            let secrets = net::secrets::Secrets::keyring();
            // "Sign out when the app closes" (GitHub): no sign-in survives a
            // start, even one a crash left in the keychain.
            gitsync::state::sweep_forgotten_sign_in(&data.join("integrations"), secrets.0.as_ref());
            app.manage(secrets);
            // Save as... for SKILL.md: Rust's own save dialog, modal to the main window.
            app.manage(skill::SkillPicker::dialog(app.handle().clone()));
            // Open and save dialogs for .labnoteo-skin files (the path never comes from JS).
            app.manage(skins::SkinFileDialogs::dialog(app.handle().clone()));
            // Watches the open vault for changes made outside the app; started
            // by `vault_open` / `vault_current`, moved when the vault changes.
            app.manage(vault::watcher::WatcherState::new(vault::watcher::app_starter(app.handle().clone())));
            // The main window starts hidden (`visible: false`) and the front end
            // shows it once the first theme is applied. If the front end never
            // gets that far (a bundle or CSP error, an exception before React
            // mounts, a WebView2 load failure) the process would sit invisible,
            // so show it anyway after SHOW_FALLBACK.
            if let Some(window) = app.get_webview_window("main") {
                std::thread::spawn(move || {
                    std::thread::sleep(SHOW_FALLBACK);
                    show_if_hidden(&window);
                });
            }
            Ok(())
        })
        .build(context)
        .expect("error while building labnoteO")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                // End every MCP client session, best effort and briefly.
                let clients = app.state::<net::mcp_client::McpClients>();
                tauri::async_runtime::block_on(async {
                    let _ = tokio::time::timeout(MCP_CLOSE_ON_EXIT, clients.close_all()).await;
                });
                on_exit(app);
            }
        });
}

/// The exit hook: zeroizes the GitHub memory token ("sign out when the app
/// closes"; the account record is forgotten too when that setting is on).
fn on_exit<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    if let Some(github) = app.try_state::<net::github::GithubState>() {
        let dirs = app.try_state::<net::IntegrationDirs>();
        github.on_exit(dirs.as_ref().map(|d| d.0.as_path()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_version_matches_cargo_package_version() {
        assert_eq!(app::app_version(), env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn show_fallback_waits_longer_than_the_front_end_fallback() {
        // useTheme.ts SHOW_FALLBACK_MS is 1500: the Rust fallback must not race it.
        assert_eq!(SHOW_FALLBACK, std::time::Duration::from_secs(3));
    }
}
