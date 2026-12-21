//! IPC round trip through Tauri's mock runtime. The argument names come from
//! `ipc-args.json`, the one artifact shared with the TypeScript side:
//! `src/fs/__tests__/ipcArgs.test.ts` checks that `tauriLabnoteFs.ts` and
//! `useVault.ts` send exactly those names. This test checks that the Rust
//! commands accept exactly those names (values are zipped positionally onto the
//! fixture's names, so renaming one in the fixture breaks it). Renaming an
//! argument on either side, or in the fixture alone, turns one of the two red.
//! Neither test reads the other's source, and the fixture itself is only as
//! right as the two tests that pin it.
//!
//! The other half of the wire gets the same treatment: `ipc-errors.json` (the
//! `kind` strings of a rejected command) and `ipc-events.json` (the name,
//! payload fields and `kind` values of `vault://changed`) are read here against
//! the Rust `Serialize` impls and in `src/fs/__tests__/ipcErrors.test.ts` /
//! the editor and events tests against the TypeScript consumers.

use serde_json::{json, Value};
use tauri::ipc::{CallbackFn, InvokeBody, InvokeResponseBody};
use tauri::test::{get_ipc_response, mock_builder, mock_context, noop_assets, INVOKE_KEY};
use tauri::webview::InvokeRequest;
use tauri::WebviewWindowBuilder;
use labnoteo_app_lib::index::IndexState;
use labnoteo_app_lib::vault::{LinkJournalDir, SettingsFile, VaultState};

const ARGS: &str = include_str!("ipc-args.json");
const ERRORS: &str = include_str!("ipc-errors.json");
const EVENTS: &str = include_str!("ipc-events.json");
const NET_ERRORS: &str = include_str!("ipc-net-errors.json");
const MCP_ERRORS: &str = include_str!("ipc-mcp-errors.json");
const SKILL_ERRORS: &str = include_str!("ipc-skill-errors.json");
const ASSISTANT_ERRORS: &str = include_str!("ipc-assistant-errors.json");
const SKIN_ERRORS: &str = include_str!("ipc-skin-errors.json");

/// True when `s` holds a run of 48 or more hex chars: the shape of an MCP token.
fn has_48_hex(s: &str) -> bool {
    let mut run = 0;
    for c in s.chars() {
        run = if c.is_ascii_hexdigit() { run + 1 } else { 0 };
        if run >= 48 {
            return true;
        }
    }
    false
}

/// The fixed fake GitHub token the tests use (never a real one).
const FAKE_GITHUB_TOKEN: &str = "ghp_FAKEipc000000000000000000000000000000";

/// Fails when `s` holds anything shaped like a GitHub token, or the fake one.
fn assert_no_github_token(s: &str) {
    for shape in ["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_", FAKE_GITHUB_TOKEN] {
        assert!(!s.contains(shape), "a response holds a GitHub token ({shape}): {s}");
    }
}

#[test]
fn ipc_argument_names_match_the_typescript_side() {
    let dir = std::env::temp_dir().join(format!("labnoteo-ipc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("vault")).unwrap();
    let vault = dir.join("vault").to_string_lossy().into_owned();

    // The fake clipboard (never the real one), kept so the copy can be checked.
    let clip = std::sync::Arc::new(labnoteo_app_lib::mcp::FakeClipboard::default());
    let app = labnoteo_app_lib::register_commands!(mock_builder())
        .manage(VaultState::default())
        .manage(SettingsFile(dir.join("config").join("settings.json")))
        .manage(IndexState::new(dir.join("data").join("index")))
        .manage(LinkJournalDir(dir.join("data").join("link-journal")))
        .manage(labnoteo_app_lib::vault::watcher::WatcherState::inert())
        .manage(labnoteo_app_lib::net::secrets::Secrets::memory())
        .manage(labnoteo_app_lib::net::NetState::default())
        .manage(labnoteo_app_lib::net::mcp_client::McpClients::default())
        .manage(labnoteo_app_lib::net::github::GithubState::default())
        .manage(labnoteo_app_lib::net::IntegrationDirs(dir.join("data").join("integrations")))
        .manage(labnoteo_app_lib::scan::ScanFolderState::inert())
        .manage(labnoteo_app_lib::mcp::McpState::default())
        .manage(labnoteo_app_lib::mcp::ClipState(clip.clone()))
        // The skill installer: a temp home (never the real one) and a fake
        // save dialog that picks a temp path once, then cancels.
        // The assistant's chat history: a temp app data dir, never the real one.
        .manage(labnoteo_app_lib::assistant::AssistantDirs(dir.join("data").join("assistant")))
        .manage(labnoteo_app_lib::skins::SkinStaging::default())
        .manage(labnoteo_app_lib::skins::SheetStaging::default())
        .manage(labnoteo_app_lib::skins::GalleryState::default())
        .manage(labnoteo_app_lib::pet::commands::PetRuntime::default())
        // Skin pack dialogs: the open dialog picks a too-big temp file once,
        // then cancels; the save dialog picks a temp path once, then cancels.
        .manage(labnoteo_app_lib::skins::SkinFileDialogs {
            open: std::sync::Arc::new({
                let picked = dir.join("big.labnoteo-skin");
                let once = std::sync::atomic::AtomicBool::new(true);
                move || once.swap(false, std::sync::atomic::Ordering::SeqCst).then(|| picked.clone())
            }),
            // The editor-lite's PNG dialog: a temp PNG once, then cancel.
            open_sheet: std::sync::Arc::new({
                let picked = dir.join("strip.png");
                let once = std::sync::atomic::AtomicBool::new(true);
                move || once.swap(false, std::sync::atomic::Ordering::SeqCst).then(|| picked.clone())
            }),
            save: std::sync::Arc::new({
                let picked = dir.join("flasko.labnoteo-skin");
                let once = std::sync::atomic::AtomicBool::new(true);
                move |_: &str| once.swap(false, std::sync::atomic::Ordering::SeqCst).then(|| picked.clone())
            }),
        })
        .manage(labnoteo_app_lib::skill::SkillPaths { home: Some(dir.join("home")) })
        .manage(labnoteo_app_lib::skill::SkillPicker(std::sync::Arc::new({
            let picked = dir.join("saved").join("SKILL.md");
            let once = std::sync::atomic::AtomicBool::new(true);
            move || once.swap(false, std::sync::atomic::Ordering::SeqCst).then(|| picked.clone())
        })))
        .build(mock_context(noop_assets()))
        .unwrap();
    let webview = WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();

    // Every response, kept so the test can check no key ever comes back.
    let responses = std::cell::RefCell::new(Vec::<String>::new());
    let call = |cmd: &str, args: Value| -> Result<Value, Value> {
        let res = get_ipc_response(
            &webview,
            InvokeRequest {
                cmd: cmd.into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: "http://tauri.localhost".parse().unwrap(),
                body: InvokeBody::Json(args),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.to_string(),
            },
        )
        .map(|b| b.deserialize::<Value>().unwrap());
        responses.borrow_mut().push(match &res {
            Ok(v) | Err(v) => v.to_string(),
        });
        res
    };
    let ok = |cmd: &str, args: Value| {
        call(cmd, args.clone()).unwrap_or_else(|e| panic!("{cmd} {args} was refused: {e}"))
    };

    // Build a command's JSON arguments from the shared fixture's names.
    let fixture: Value = serde_json::from_str(ARGS).unwrap();
    let used = std::cell::RefCell::new(std::collections::BTreeSet::<String>::new());
    let args = |cmd: &str, vals: Vec<Value>| -> Value {
        used.borrow_mut().insert(cmd.to_string());
        let names = fixture[cmd].as_array().unwrap_or_else(|| panic!("{cmd} missing from ipc-args.json"));
        assert_eq!(names.len(), vals.len(), "{cmd}: fixture lists {names:?}");
        Value::Object(names.iter().map(|n| n.as_str().unwrap().to_string()).zip(vals).collect())
    };

    // Before vault_open every file command refuses with noVault, and the
    // error reaches JS as {kind, message}.
    assert_eq!(call("vault_exists", args("vault_exists", vec![json!("a.md")])).unwrap_err()["kind"], "noVault");
    assert_eq!(call("vault_tree", args("vault_tree", vec![])).unwrap_err()["kind"], "noVault");
    assert_eq!(
        call("index_search_in", args("index_search_in", vec![json!("x"), json!("notes"), json!(10)])).unwrap_err()["kind"],
        "noVault"
    );
    assert_eq!(ok("vault_current", args("vault_current", vec![])), Value::Null);
    assert_eq!(call("link_journal_read", args("link_journal_read", vec![])).unwrap_err()["kind"], "noVault");

    // UI layout prefs: app-wide (no vault needed), defaults first, clamped on write,
    // unknown fields dropped, stored as ui.json next to settings.json.
    let defaults = ok("ui_prefs_read", args("ui_prefs_read", vec![]));
    assert_eq!(defaults["leftWidth"], 272);
    assert_eq!(defaults["rightOpen"], false);
    let stored = ok(
        "ui_prefs_write",
        args(
            "ui_prefs_write",
            vec![json!({"leftWidth": 9000, "leftHidden": true, "leftTab": "samples", "junk": 1,
                        "pet": {"x": 99999, "hidden": true, "scale": 3, "skin": "../x", "extra": 1}})],
        ),
    );
    assert_eq!(stored["leftWidth"], 480);
    // The pet (assistant) prefs: clamped, skin id checked, unknown fields dropped; the chat window size defaults to 0 (= default size); the layout survives.
    assert_eq!(stored["pet"], json!({"x": 4096, "y": 40, "hidden": true, "scale": 3, "skin": "flasko", "bubbleW": 0, "bubbleH": 0}));
    assert_eq!(defaults["pet"], json!({"x": 24, "y": 40, "hidden": false, "scale": 2, "skin": "flasko", "bubbleW": 0, "bubbleH": 0}));
    assert!(stored.get("junk").is_none(), "{stored}");
    assert_eq!(ok("ui_prefs_read", args("ui_prefs_read", vec![])), stored);
    assert!(dir.join("config").join("ui.json").is_file());
    // The Workbench hand-off: only the allowed browser-storage keys reach ui-handoff.json.
    assert_eq!(
        ok("ui_handoff_write", args("ui_handoff_write", vec![json!({"labnoteo.theme": "dark", "labnoteo.update.toasted": "0.2.8"})])),
        Value::Null
    );
    let handoff: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("config").join("ui-handoff.json")).unwrap()).unwrap();
    assert_eq!(handoff, json!({"version": 1, "entries": {"labnoteo.theme": "dark"}}));
    // Integration keys need the open vault's settings to name their origin.
    assert_eq!(call("secret_status", args("secret_status", vec![])).unwrap_err()["kind"], "notConfigured");
    assert_eq!(
        call("integration_import_pick", args("integration_import_pick", vec![json!("Pick")])).unwrap_err()["kind"],
        "notConfigured"
    );
    // The webview cannot name a path: a `path` argument is refused, not ignored.
    assert!(call("integration_import_pick", json!({"path": "C:/x.json"})).is_err());
    // PartBank: the webview names a connection and a path, never a host. With
    // no vault there is no saved URL or key; a probe of unsaved fields without
    // a typed key answers keyMissing and sends nothing.
    let pb = call("partbank_request", args("partbank_request", vec![json!("web"), json!("GET"), json!("/auth/me"), Value::Null, Value::Null]))
        .unwrap_err();
    assert!(pb["kind"] == "keyMissing" || pb["kind"] == "notConfigured", "{pb}");
    assert_eq!(
        call("partbank_probe", args("partbank_probe", vec![json!("web"), json!("https://x.example"), Value::Null])).unwrap_err()["kind"],
        "keyMissing"
    );
    // LLM: with no vault there is no saved provider or endpoint.
    let llm = call("llm_chat", args("llm_chat", vec![json!("r"), json!("ollama"), json!({})])).unwrap_err();
    assert!(llm["kind"] == "badInput" || llm["kind"] == "notConfigured", "{llm}");
    assert_eq!(
        call("llm_probe", args("llm_probe", vec![json!("ollama"), json!("ftp://x"), json!("m"), Value::Null])).unwrap_err()["kind"],
        "invalidUrl"
    );
    let stream = call("llm_chat_stream", args("llm_chat_stream", vec![json!("rs"), json!("ollama"), json!({})])).unwrap_err();
    assert!(stream["kind"] == "badInput" || stream["kind"] == "notConfigured", "{stream}");
    // bfworkflow: with no vault there is no saved URL to resolve.
    assert_eq!(call("bfw_base", args("bfw_base", vec![])).unwrap_err()["kind"], "notConfigured");
    // Note generation checks its input before anything else.
    let design = json!({"designType": "service", "nodes": [], "edges": []});
    assert_eq!(
        call("bfw_generate_notes", args("bfw_generate_notes", vec![json!("g1"), design.clone(), json!("fr"), json!(false)])).unwrap_err()["kind"],
        "badInput"
    );
    assert_eq!(
        call("bfw_generate_notes", args("bfw_generate_notes", vec![json!("g1"), design.clone(), json!("ko"), json!(true)])).unwrap_err()["kind"],
        "notConfigured"
    );
    assert_eq!(
        call("bfw_probe", args("bfw_probe", vec![json!("server"), json!("https://x.example"), Value::Null])).unwrap_err()["kind"],
        "keyMissing"
    );

    // Slack: a file URL off files.slack.com is refused before anything else
    // (no token is looked up, nothing is sent), and a call without a stored
    // bot token is keyMissing.
    assert_eq!(
        call("slack_download", args("slack_download", vec![json!("s1"), json!("https://evil.example/x")])).unwrap_err()["kind"],
        "forbiddenPath"
    );
    assert_eq!(
        call("slack_call", args("slack_call", vec![json!("s2"), json!("authTest"), json!({})])).unwrap_err()["kind"],
        "keyMissing"
    );
    // A method off the allow-list is refused as a malformed argument.
    assert!(call("slack_call", json!({"requestId": "s3", "method": "filesDelete", "params": {}})).is_err());

    // App-data stores (offline catalogs, integration state) are per vault.
    assert_eq!(call("partbank_catalog_list", args("partbank_catalog_list", vec![])).unwrap_err()["kind"], "notConfigured");

    // The scan folder is held by Rust, per vault. A file name is checked
    // before anything else; without a vault every command is notConfigured
    // (the picker is never shown).
    assert_eq!(call("scan_folder_status", args("scan_folder_status", vec![])).unwrap_err()["kind"], "notConfigured");
    assert_eq!(call("scan_folder_choose", args("scan_folder_choose", vec![])).unwrap_err()["kind"], "notConfigured");
    assert_eq!(
        call("scan_folder_read", args("scan_folder_read", vec![json!("../x.jpg")])).unwrap_err()["kind"],
        "badInput"
    );
    assert_eq!(
        call("scan_folder_move", args("scan_folder_move", vec![json!("a\\b.jpg"), json!("processed")])).unwrap_err()["kind"],
        "badInput"
    );

    // Chat history needs an open vault; the stats and clear-all do not.
    assert_eq!(
        call("assistant_history_read", args("assistant_history_read", vec![json!("001_Exp")])).unwrap_err()["kind"],
        "noVault"
    );

    // The per-PC assistant.json (no vault needed): nothing set at first, so
    // web_search is notConfigured and sends nothing; the webview never passes
    // a base URL. A bad URL is badUrl; the probe takes an unsaved URL.
    assert_eq!(ok("assistant_config_read", args("assistant_config_read", vec![])), json!({}));
    assert_eq!(
        call("web_search", args("web_search", vec![json!("ws1"), json!("대장균"), json!({"language": "ko"})])).unwrap_err()["kind"],
        "notConfigured"
    );
    assert_eq!(
        call("assistant_config_write", args("assistant_config_write", vec![json!({"searxngUrl": "http://search.lab"})]))
            .unwrap_err()["kind"],
        "badUrl"
    );
    assert!(call("assistant_config_write", json!({"cfg": {"searxngUrl": "https://s.example", "junk": 1}})).is_err());
    assert_eq!(
        ok("assistant_config_write", args("assistant_config_write", vec![json!({"searxngUrl": "https://search.example/searxng/"})])),
        json!({"searxngUrl": "https://search.example/searxng"})
    );
    assert!(dir.join("config").join("assistant.json").is_file());
    assert_eq!(
        call("web_search_probe", args("web_search_probe", vec![json!("not a url")])).unwrap_err()["kind"],
        "invalidUrl"
    );
    assert!(call("web_search", json!({"requestId": "ws2", "query": "x", "baseUrl": "https://evil.example"})).is_err(), "no base URL argument");

    // fetch_page (assistant Task 13): loopback, private addresses, other
    // schemes and ports are blocked before anything is sent.
    for blocked in ["http://127.0.0.1:1/", "http://169.254.169.254/latest/meta-data/", "file:///c:/Windows/win.ini", "http://example.org:22/"] {
        assert_eq!(call("fetch_page", args("fetch_page", vec![json!("fp1"), json!(blocked)])).unwrap_err()["kind"], "blocked", "{blocked}");
    }
    assert_eq!(call("fetch_page", args("fetch_page", vec![json!("fp2"), json!("not a url")])).unwrap_err()["kind"], "invalidUrl");

    // Installed skins (assistant Task 16): nothing installed at first; only a
    // staging id made by Rust installs (none exists yet); the built-in skin
    // cannot be removed; ids are checked.
    assert_eq!(ok("skin_list", args("skin_list", vec![])), json!([]));
    assert_eq!(
        call("skin_install", args("skin_install", vec![json!("0123456789abcdef0123456789abcdef"), json!(false)])).unwrap_err()["kind"],
        "stagingUnknown"
    );
    assert_eq!(call("skin_read", args("skin_read", vec![json!("../x")])).unwrap_err()["kind"], "notFound");
    assert_eq!(call("skin_remove", args("skin_remove", vec![json!("flasko")])).unwrap_err()["kind"], "builtin");
    assert!(!dir.join("vault").join("skins").exists());

    // Import and export (assistant Task 17): paths come only from Rust's
    // dialogs. A file over 2 MiB is refused; cancel gives null / false; the
    // built-in skin exports as a pack; an unknown staging id discards nothing.
    std::fs::write(dir.join("big.labnoteo-skin"), vec![0u8; 2 * 1024 * 1024 + 1]).unwrap();
    assert_eq!(call("skin_import_pick", args("skin_import_pick", vec![])).unwrap_err()["kind"], "tooLarge");
    assert_eq!(ok("skin_import_pick", args("skin_import_pick", vec![])), Value::Null);
    assert_eq!(ok("skin_staging_discard", args("skin_staging_discard", vec![json!("0123456789abcdef0123456789abcdef")])), json!(false));
    assert_eq!(ok("skin_export", args("skin_export", vec![json!("flasko")])), json!(true));
    assert!(std::fs::read(dir.join("flasko.labnoteo-skin")).unwrap().starts_with(b"PK"));
    assert_eq!(ok("skin_export", args("skin_export", vec![json!("flasko")])), json!(false));
    assert_eq!(call("skin_export", args("skin_export", vec![json!("nope-skin")])).unwrap_err()["kind"], "notFound");

    // Editor-lite (assistant Task 18): a PNG picked by Rust's dialog comes back
    // re-encoded under a token; a draft holds tokens only, and an unknown token
    // or staging id is refused; nothing is written into the vault.
    std::fs::write(dir.join("strip.png"), include_bytes!("../../public/skins/flasko/idle.png")).unwrap();
    let picked = ok("skin_pick_sheet", args("skin_pick_sheet", vec![]));
    assert_eq!((picked["width"].as_u64(), picked["height"].as_u64()), (Some(128), Some(32)));
    assert_eq!(picked["sheetToken"].as_str().map(str::len), Some(32));
    assert_eq!(picked["bytes"][0], 0x89);
    assert_eq!(ok("skin_pick_sheet", args("skin_pick_sheet", vec![])), Value::Null);
    let token = picked["sheetToken"].clone();
    let st = |t: &Value| json!({"sheetToken": t, "frames": 4, "fps": 4});
    let draft = |talk: Value| json!({"name": "Pal", "author": "Kim", "licence": "MIT", "frame": {"width": 32, "height": 32},
        "states": {"idle": st(&token), "talk": st(&talk), "think": st(&token), "done": st(&token)}});
    let refused = call("skin_build", args("skin_build", vec![draft(json!("0123456789abcdef0123456789abcdef"))])).unwrap_err();
    assert_eq!((refused["kind"].as_str(), refused["detail"].as_str()), (Some("stagingUnknown"), Some("talk")));
    let built = ok("skin_build", args("skin_build", vec![draft(token.clone())]));
    assert_eq!(built["manifest"]["id"], "pal");
    assert_eq!(built["manifest"]["licence"], "MIT");
    assert_eq!(
        call("skin_export_staged", args("skin_export_staged", vec![json!("0123456789abcdef0123456789abcdef")])).unwrap_err()["kind"],
        "stagingUnknown"
    );
    // The save dialog was used once above and now cancels.
    assert_eq!(ok("skin_export_staged", args("skin_export_staged", vec![built["stagingId"].clone()])), json!(false));
    assert!(call("skin_build", json!({"draft": {"name": "x", "bytes": [1]}})).is_err(), "no bytes in a draft");
    assert!(!dir.join("vault").join("skins").exists());

    // Gallery (assistant Task 19): a download takes only an entry id from the
    // index Rust fetched last (none yet: nothing is fetched here, and the
    // default gallery address is never contacted by a test); the submit page
    // is built only from an installed skin (the built-in one and an unknown id
    // are refused before anything is opened).
    assert_eq!(call("skin_gallery_fetch", args("skin_gallery_fetch", vec![json!("flasko-blue")])).unwrap_err()["kind"], "notFound");
    assert_eq!(call("skin_submit_open", args("skin_submit_open", vec![json!("flasko")])).unwrap_err()["kind"], "builtin");
    assert_eq!(call("skin_submit_open", args("skin_submit_open", vec![json!("nope-skin")])).unwrap_err()["kind"], "notFound");
    // skin_gallery_index is not called: with no address set it would reach the
    // default (real) gallery. Its (empty) argument list is still checked here.
    assert_eq!(args("skin_gallery_index", vec![]), json!({}));

    let info = ok("vault_open", args("vault_open", vec![json!(vault)]));
    assert_eq!(info["name"], "vault");
    assert_eq!(info["hasObsidianConfig"], false);
    assert_eq!(ok("vault_current", args("vault_current", vec![]))["name"], "vault");

    // Per-vault settings: kept in the app config dir, never in the vault. The
    // plugin import reads only `.obsidian/plugins/labnoteo/data.json`.
    assert_eq!(ok("settings_vault_read", args("settings_vault_read", vec![])), Value::Null);
    assert_eq!(ok("settings_import_plugin", args("settings_import_plugin", vec![])), Value::Null);
    let plugin = dir.join("vault").join(".obsidian").join("plugins").join("labnoteo");
    std::fs::create_dir_all(&plugin).unwrap();
    std::fs::write(plugin.join("data.json"), r#"{"autoSyncUnitOpToc":false}"#).unwrap();
    assert_eq!(ok("settings_import_plugin", args("settings_import_plugin", vec![])), r#"{"autoSyncUnitOpToc":false}"#);
    std::fs::remove_dir_all(dir.join("vault").join(".obsidian")).unwrap();
    ok("settings_vault_write", args("settings_vault_write", vec![json!(r#"{"schemaVersion":2}"#)]));
    assert_eq!(ok("settings_vault_read", args("settings_vault_read", vec![])), r#"{"schemaVersion":2}"#);
    assert_eq!(
        call("settings_vault_write", args("settings_vault_write", vec![json!("{not json")])).unwrap_err()["kind"],
        "io"
    );
    assert!(dir.join("config").join("vaults").is_dir());

    // Connection settings are app-wide: `connections.json` beside `settings.json`,
    // shown on top of the vault's own settings, and never copied from defaults.
    assert_eq!(ok("settings_connections", args("settings_connections", vec![])), json!({"values": null, "damaged": false}));
    ok(
        "settings_vault_write",
        args("settings_vault_write", vec![json!(r#"{"schemaVersion":2,"llmProvider":"ollama","llmModel":"qwen"}"#)]),
    );
    let conn = dir.join("config").join("connections.json");
    assert!(conn.is_file());
    let status = ok("settings_connections", args("settings_connections", vec![]));
    assert_eq!(status["damaged"], false);
    assert!(status["values"].as_str().unwrap().contains("qwen"));
    let read: Value = serde_json::from_str(ok("settings_vault_read", args("settings_vault_read", vec![])).as_str().unwrap()).unwrap();
    assert_eq!((read["llmModel"].as_str(), read["schemaVersion"].as_i64()), (Some("qwen"), Some(2)));
    std::fs::write(&conn, "{ torn").unwrap();
    assert_eq!(ok("settings_connections", args("settings_connections", vec![])), json!({"values": null, "damaged": true}));
    assert!(dir.join("config").join("connections.json.bak").is_file());
    // An explicit save with real values replaces the damaged file (its copy stays).
    ok(
        "settings_vault_write",
        args("settings_vault_write", vec![json!(r#"{"schemaVersion":2,"llmProvider":"ollama","llmModel":"qwen"}"#)]),
    );
    assert_eq!(ok("settings_connections", args("settings_connections", vec![]))["damaged"], false);
    // Back to a PC with no connection settings for the rest of this test.
    std::fs::remove_file(&conn).unwrap();

    // Integration keys (Windows Credential Manager; here the memory store):
    // the webview only ever learns a flag and an epoch, never the key.
    assert_eq!(ok("secret_set", args("secret_set", vec![json!("partbankWeb"), json!("pbk_t")])), Value::Null);
    let status = ok("secret_status", args("secret_status", vec![]));
    assert_eq!(status["set"]["partbankWeb"], true);
    assert_eq!(status["epoch"]["partbankWeb"], 1);
    assert_eq!(status["set"]["llmOpenai"], false);
    assert_eq!(
        call("secret_set", args("secret_set", vec![json!("partbankWeb"), json!("pbk_t\u{7}")])).unwrap_err()["kind"],
        "badInput"
    );
    // The Slack bot slot (fixed origin https://slack.com) only takes a bot token.
    assert_eq!(
        call("secret_set", args("secret_set", vec![json!("slackBot"), json!("xoxp-1")])).unwrap_err()["kind"],
        "badInput"
    );
    let status = ok("secret_status", args("secret_status", vec![]));
    assert_eq!((&status["set"]["slackBot"], &status["epoch"]["slackBot"]), (&json!(false), &json!(0)));
    assert_eq!(ok("secret_set", args("secret_set", vec![json!("slackBot"), json!("xoxb-t")])), Value::Null);
    assert_eq!(ok("secret_status", args("secret_status", vec![]))["set"]["slackBot"], true);
    assert_eq!(ok("secret_clear", args("secret_clear", vec![json!("slackBot")])), Value::Null);
    assert_eq!(ok("secret_status", args("secret_status", vec![]))["set"]["slackBot"], false);
    assert_eq!(ok("secret_clear", args("secret_clear", vec![json!("partbankWeb")])), Value::Null);
    let status = ok("secret_status", args("secret_status", vec![]));
    assert_eq!((&status["set"]["partbankWeb"], &status["epoch"]["partbankWeb"]), (&json!(false), &json!(2)));

    // GitHub keys: only the GitHub sign-in (Rust) writes them. The webview's
    // key commands refuse both slots before touching the store.
    let first_github = responses.borrow().len();
    for slot in ["github", "githubRefresh"] {
        let e = call("secret_set", args("secret_set", vec![json!(slot), json!(FAKE_GITHUB_TOKEN)])).unwrap_err();
        assert_eq!(e["kind"], "badInput");
        assert_eq!(e["message"], "GitHub keys are managed by the GitHub settings");
        assert_eq!(call("secret_clear", args("secret_clear", vec![json!(slot)])).unwrap_err()["kind"], "badInput");
    }
    let status = ok("secret_status", args("secret_status", vec![]));
    for slot in ["github", "githubRefresh"] {
        assert_eq!((&status["set"][slot], &status["epoch"][slot]), (&json!(false), &json!(0)), "{status}");
    }
    // App-wide GitHub settings: no vault needed, offline, Rust-only files.
    assert_eq!(
        ok("github_app_settings_get", args("github_app_settings_get", vec![])),
        json!({"clientIdDefault": true, "builtinAvailable": false, "forgetOnExit": false})
    );
    assert_eq!(
        ok("github_app_settings_set", args("github_app_settings_set", vec![json!({"clientId": "Iv1.lab", "forgetOnExit": true})])),
        json!({"clientId": "Iv1.lab", "clientIdDefault": false, "builtinAvailable": false, "forgetOnExit": true})
    );
    assert_eq!(
        call("github_app_settings_set", args("github_app_settings_set", vec![json!({"clientId": "no/way"})])).unwrap_err()["kind"],
        "badInput"
    );
    assert!(call("github_app_settings_set", json!({"patch": {"token": FAKE_GITHUB_TOKEN}})).is_err());
    assert_eq!(
        ok("github_app_settings_set", args("github_app_settings_set", vec![json!({"clientId": null, "forgetOnExit": false})])),
        json!({"clientIdDefault": true, "builtinAvailable": false, "forgetOnExit": false})
    );
    assert!(dir.join("data").join("integrations").join("github").join("app.json").is_file());
    // GitHub sign-in, offline paths only (the device flow itself is tested
    // in `net::github::auth` against a loopback fake). This build must have
    // no built-in client ID, or the start below would reach github.com.
    assert!(
        labnoteo_app_lib::net::config::DEFAULT_GITHUB_CLIENT_ID.is_empty()
            && option_env!("LABNOTEO_GITHUB_CLIENT_ID").map_or(true, str::is_empty),
        "this test must never reach GitHub: build it without a client ID"
    );
    assert_eq!(
        ok("github_sign_in_start", args("github_sign_in_start", vec![])),
        json!({"outcome": "notConfigured"})
    );
    // No started flow: `expired` (get a new code), nothing sent.
    assert_eq!(
        ok("github_sign_in_wait", args("github_sign_in_wait", vec![json!("gh-wait-1")])),
        json!({"outcome": "expired"})
    );
    for bad in ["xyz", "ghr_FAKE", ""] {
        assert_eq!(
            ok("github_set_token", args("github_set_token", vec![json!(bad)])),
            json!({"outcome": "badToken"})
        );
    }
    assert_eq!(ok("github_account", args("github_account", vec![])), Value::Null);
    assert_eq!(ok("github_sign_out", args("github_sign_out", vec![])), Value::Null);
    assert_eq!(ok("github_account", args("github_account", vec![])), Value::Null);
    assert!(call("github_set_token", json!({"token": FAKE_GITHUB_TOKEN})).is_err());
    assert!(call("github_sign_in_wait", json!({})).is_err());
    // Destination checks, offline paths only (the network paths are tested in
    // `net::github::repos` against a loopback fake): a bad name or a
    // non-GitHub URL answers before anything is sent, and with no token the
    // answer is "sign in" with nothing sent either.
    for (owner, name) in [("kim-lab", ".."), ("kim-lab", "x.git"), ("../x", "exp"), ("kim-lab", "단백질")] {
        assert_eq!(
            ok("github_name_check", args("github_name_check", vec![json!(owner), json!(name)])),
            json!({"outcome": "invalidName"})
        );
    }
    for url in ["https://gitlab.com/o/r", "https://github.com.evil.example/o/r", "o/..", ""] {
        assert_eq!(
            ok("github_resolve_repo", args("github_resolve_repo", vec![json!(url)])),
            json!({"outcome": "invalidUrl"})
        );
    }
    assert_eq!(
        ok("github_owners", args("github_owners", vec![json!("gh-owners-1")])),
        json!({"outcome": "needsSignIn"})
    );
    assert_eq!(
        ok("github_name_check", args("github_name_check", vec![json!("kim-lab"), json!("exp")])),
        json!({"outcome": "needsSignIn"})
    );
    assert_eq!(
        ok("github_resolve_repo", args("github_resolve_repo", vec![json!("kim-lab/exp")])),
        json!({"outcome": "needsSignIn"})
    );
    assert!(call("github_owners", json!({})).is_err());
    assert!(call("github_name_check", json!({"owner": "kim-lab"})).is_err());
    // The upload plan is local only: a folder that is not an experiment
    // answers `notExperiment`, `update` of an unlinked one `notLinked`, and a
    // bad repo name is refused, all offline and with nothing written.
    for folder in ["notes", "labnote/001_missing", "../x"] {
        assert_eq!(
            ok(
                "github_plan",
                args("github_plan", vec![json!(folder), json!({"kind": "create", "owner": "kim-lab", "name": "exp", "private": true}), json!([]), json!([])])
            ),
            json!({"outcome": "notExperiment"})
        );
    }
    std::fs::create_dir_all(dir.join("vault").join("labnote").join("001_ipc")).unwrap();
    assert_eq!(
        ok("github_plan", args("github_plan", vec![json!("labnote/001_ipc"), json!({"kind": "update"}), json!([]), json!([])])),
        json!({"outcome": "notLinked"})
    );
    assert_eq!(
        call(
            "github_plan",
            args("github_plan", vec![json!("labnote/001_ipc"), json!({"kind": "link", "owner": "kim-lab", "name": "x.git"}), json!([]), json!([])])
        )
        .unwrap_err()["kind"],
        "badInput"
    );
    assert!(call("github_plan", json!({"folder": "labnote/001_ipc"})).is_err());
    // The upload names only a plan: an unknown one is `planExpired` with
    // nothing sent, and choices that try to add anything are refused.
    assert_eq!(
        ok(
            "github_upload",
            args(
                "github_upload",
                vec![json!("gh-up-1"), json!("0123456789abcdef0123456789abcdef"), json!({"untick": [], "allowHits": [], "includeSamples": false})]
            )
        ),
        json!({"outcome": "planExpired"})
    );
    assert!(call("github_upload", json!({"requestId": "x", "planId": "y", "choices": {"add": ["x"]}})).is_err());
    // "마저 하기" for a folder with no link: refused before anything is sent.
    assert_eq!(
        call("github_retry", args("github_retry", vec![json!("gh-retry-1"), json!("labnote/001_ipc")])).unwrap_err()["kind"],
        "badInput"
    );
    // Status, default owner and unlink are offline and answer for an unlinked folder.
    assert_eq!(
        ok("github_folder_status", args("github_folder_status", vec![json!("labnote/001_ipc")])),
        json!({"linked": false, "state": "planned", "changedCount": 0, "folderMissing": false})
    );
    assert_eq!(ok("github_statuses", args("github_statuses", vec![])), json!({}));
    assert_eq!(ok("github_default_owner_get", args("github_default_owner_get", vec![])), Value::Null);
    assert_eq!(
        call("github_default_owner_set", args("github_default_owner_set", vec![json!("a/b")])).unwrap_err()["kind"],
        "badInput"
    );
    assert_eq!(ok("github_default_owner_set", args("github_default_owner_set", vec![json!("kim-lab")])), Value::Null);
    assert_eq!(ok("github_default_owner_get", args("github_default_owner_get", vec![])), json!("kim-lab"));
    assert_eq!(ok("github_unlink", args("github_unlink", vec![json!("labnote/001_ipc")])), Value::Null);
    // The links document is Rust-only: no integration state names it.
    for name in ["githubLinks", "githubStatusCache", "githubApp"] {
        assert!(call("integration_state_read", json!({"name": name})).is_err(), "{name}");
        assert!(call("integration_state_write", json!({"name": name, "content": "{}"})).is_err(), "{name}");
    }
    // `vault_rename` (now with the integration dirs) re-keys a link in Rust.
    let links_file = std::fs::read_dir(dir.join("data").join("integrations").join("github"))
        .unwrap()
        .map(|e| e.unwrap().path().join("links.json"))
        .find(|p| p.is_file())
        .expect("the default owner was saved in links.json");
    let mut doc: Value = serde_json::from_str(&std::fs::read_to_string(&links_file).unwrap()).unwrap();
    doc["links"] = json!({"labnote/001_ipc": {"linkId": "0123456789abcdef0123456789abcdef", "owner": "kim-lab", "name": "exp", "state": "pushed"}});
    std::fs::write(&links_file, doc.to_string()).unwrap();
    ok("vault_rename", args("vault_rename", vec![json!("labnote/001_ipc"), json!("labnote/001_moved")]));
    let statuses = ok("github_statuses", args("github_statuses", vec![]));
    assert_eq!(statuses["labnote/001_moved"]["linked"], json!(true), "{statuses}");
    assert_eq!(statuses["labnote/001_moved"]["fullName"], json!("kim-lab/exp"));
    assert!(statuses.get("labnote/001_ipc").is_none());
    assert_eq!(ok("github_unlink", args("github_unlink", vec![json!("labnote/001_moved")])), Value::Null);
    assert_eq!(ok("github_statuses", args("github_statuses", vec![])), json!({}));
    std::fs::remove_dir_all(dir.join("vault").join("labnote")).unwrap();
    let status = ok("secret_status", args("secret_status", vec![]));
    assert_eq!((&status["set"]["github"], &status["set"]["githubRefresh"]), (&json!(false), &json!(false)));
    for r in responses.borrow()[first_github..].iter() {
        assert_no_github_token(r);
    }

    // Plugin import (D9): the returned JSON holds no key, and an LLM key in
    // data.json is only offered. Storing it re-reads data.json in Rust, so the
    // value never crosses IPC, and an existing key is kept.
    let first = responses.borrow().len();
    std::fs::create_dir_all(&plugin).unwrap();
    std::fs::write(plugin.join("data.json"), r#"{"llmApiKey":"sk-imp","autoSyncUnitOpToc":false}"#).unwrap();
    let imported = ok("settings_import_plugin", args("settings_import_plugin", vec![]));
    assert!(imported.as_str().unwrap().contains("autoSyncUnitOpToc"), "{imported}");
    assert_eq!(ok("settings_plugin_llm_key", args("settings_plugin_llm_key", vec![])), json!(true));
    assert_eq!(ok("settings_import_llm_key", args("settings_import_llm_key", vec![])), json!(true));
    assert_eq!(ok("settings_plugin_llm_key", args("settings_plugin_llm_key", vec![])), json!(false));
    assert_eq!(ok("secret_status", args("secret_status", vec![]))["set"]["llmOpenai"], true);
    assert_eq!(ok("settings_import_llm_key", args("settings_import_llm_key", vec![])), json!(false));
    for r in responses.borrow()[first..].iter() {
        assert!(!r.contains("sk-imp"), "{r}");
    }
    std::fs::remove_dir_all(dir.join("vault").join(".obsidian")).unwrap();

    // Connection-file import: Rust shows the picker itself (not testable here;
    // `import::tests` cover the import of a picked file). Nothing was picked,
    // so there is no file to delete.
    assert_eq!(
        call("integration_import_delete", args("integration_import_delete", vec![json!(true)])).unwrap_err()["kind"],
        "badInput"
    );

    // Cancelling an id that is not in flight answers false (it is remembered,
    // so a request registered later with it answers `cancelled` unsent).
    assert_eq!(ok("net_cancel", args("net_cancel", vec![json!("none")])), json!(false));

    // With the vault open but no partbank key: keyMissing, and a path off the
    // allow-list is refused before anything else.
    assert_eq!(
        call("partbank_request", args("partbank_request", vec![json!("web"), json!("GET"), json!("/auth/me"), Value::Null, Value::Null])).unwrap_err()["kind"],
        "keyMissing"
    );
    assert_eq!(
        call("partbank_request", args("partbank_request", vec![json!("desktop"), json!("GET"), json!("//evil.example/x"), Value::Null, Value::Null])).unwrap_err()["kind"],
        "forbiddenPath"
    );
    // The assistant tools' read-only door: the connection is the saved
    // default (the webview cannot name one), and a write route is refused
    // before the key is looked up.
    assert_eq!(
        call("partbank_read", args("partbank_read", vec![json!("GET"), json!("/auth/me"), Value::Null, Value::Null])).unwrap_err()["kind"],
        "keyMissing"
    );
    assert_eq!(
        call("partbank_read", args("partbank_read", vec![json!("PUT"), json!("/labnoteo/usages/notes"), Value::Null, json!({})])).unwrap_err()["kind"],
        "forbiddenPath"
    );
    assert_eq!(
        call("partbank_probe", args("partbank_probe", vec![json!("web"), json!("https://x.example/path"), json!("typed")])).unwrap_err()["kind"],
        "invalidUrl"
    );

    // LLM with the vault open: the default provider is none, so a chat that
    // names another provider is refused before anything is sent.
    let llm = call("llm_chat", args("llm_chat", vec![json!("r"), json!("ollama"), json!({})])).unwrap_err();
    assert!(llm["kind"] == "badInput" || llm["kind"] == "notConfigured", "{llm}");
    // The streamed chat shares those guards.
    let stream = call("llm_chat_stream", args("llm_chat_stream", vec![json!("rs2"), json!("ollama"), json!({})])).unwrap_err();
    assert!(stream["kind"] == "badInput" || stream["kind"] == "notConfigured", "{stream}");

    // bfworkflow with the vault open and no settings written: the default
    // server is the base, a request without a key is keyMissing, and a path
    // off the allow-list is refused before anything else.
    assert_eq!(ok("bfw_base", args("bfw_base", vec![])), "https://workflow.kbiofoundry.kr/");
    assert_eq!(
        call("bfw_request", args("bfw_request", vec![json!("/api/auth/me"), Value::Null])).unwrap_err()["kind"],
        "keyMissing"
    );
    assert_eq!(
        call("bfw_request", args("bfw_request", vec![json!("/api/api-keys"), Value::Null])).unwrap_err()["kind"],
        "forbiddenPath"
    );
    assert_eq!(
        call("bfw_probe", args("bfw_probe", vec![json!("server"), json!("https://x.example/path"), json!("typed")])).unwrap_err()["kind"],
        "invalidUrl"
    );
    assert_eq!(
        call("bfw_generate_notes", args("bfw_generate_notes", vec![json!("g2"), json!({"nodes": []}), json!("en"), json!(false)])).unwrap_err()["kind"],
        "badInput"
    );
    assert_eq!(
        call("bfw_generate_notes", args("bfw_generate_notes", vec![json!("g3"), design.clone(), json!("en"), json!(false)])).unwrap_err()["kind"],
        "keyMissing"
    );

    // Offline PartBank catalogs and integration state: in the app data dir,
    // per vault, JSON objects only, and never in the vault itself.
    assert_eq!(ok("partbank_catalog_list", args("partbank_catalog_list", vec![])), json!([]));
    assert_eq!(ok("partbank_catalog_read", args("partbank_catalog_read", vec![json!("DNA_partbank-web.json")])), Value::Null);
    ok("partbank_catalog_write", args("partbank_catalog_write", vec![json!("DNA_partbank-web.json"), json!(r#"{"items":[]}"#)]));
    assert_eq!(
        ok("partbank_catalog_read", args("partbank_catalog_read", vec![json!("DNA_partbank-web.json")])),
        r#"{"items":[]}"#
    );
    assert_eq!(ok("partbank_catalog_list", args("partbank_catalog_list", vec![])), json!(["DNA_partbank-web.json"]));
    assert_eq!(
        call("partbank_catalog_write", args("partbank_catalog_write", vec![json!("../x_partbank-web.json"), json!("{}")])).unwrap_err()["kind"],
        "badInput"
    );
    assert_eq!(
        call("partbank_catalog_write", args("partbank_catalog_write", vec![json!("DNA_partbank-web.json"), json!("[]")])).unwrap_err()["kind"],
        "badInput"
    );
    assert_eq!(ok("integration_state_read", args("integration_state_read", vec![json!("partbankUsage")])), Value::Null);
    ok("integration_state_write", args("integration_state_write", vec![json!("bfwCatalogCache"), json!(r#"{"origin":"o"}"#)]));
    assert_eq!(
        ok("integration_state_read", args("integration_state_read", vec![json!("bfwCatalogCache")])),
        r#"{"origin":"o"}"#
    );
    assert!(call("integration_state_read", json!({"name": "../x"})).is_err());

    // With a vault and no scan folder: an empty status, and every folder
    // command but clear and watch is notConfigured. No command takes a path.
    assert_eq!(
        ok("scan_folder_status", args("scan_folder_status", vec![])),
        json!({"path": null, "mode": "dedicated", "exists": false, "insideVault": false, "since": null, "baseline": null})
    );
    assert_eq!(call("scan_folder_read", args("scan_folder_read", vec![json!("../x.jpg")])).unwrap_err()["kind"], "badInput");
    assert_eq!(call("scan_folder_read", args("scan_folder_read", vec![json!("a.jpg")])).unwrap_err()["kind"], "notConfigured");
    assert_eq!(call("scan_folder_list", args("scan_folder_list", vec![])).unwrap_err()["kind"], "notConfigured");
    assert_eq!(
        call("scan_folder_move", args("scan_folder_move", vec![json!("a.jpg"), json!("failed")])).unwrap_err()["kind"],
        "notConfigured"
    );
    assert_eq!(
        call("scan_folder_set_mode", args("scan_folder_set_mode", vec![json!("shared")])).unwrap_err()["kind"],
        "notConfigured"
    );
    assert_eq!(
        call("scan_folder_prune_baseline", args("scan_folder_prune_baseline", vec![json!(["a|1|2"])])).unwrap_err()["kind"],
        "notConfigured"
    );
    assert!(call("scan_folder_set_mode", json!({"mode": "elsewhere"})).is_err());
    assert!(call("scan_folder_move", json!({"name": "a.jpg", "outcome": "deleted"})).is_err());
    assert_eq!(ok("scan_folder_clear", args("scan_folder_clear", vec![])), Value::Null);
    assert_eq!(ok("scan_folder_watch", args("scan_folder_watch", vec![])), Value::Null);
    assert!(dir.join("data").join("integrations").join("partbank").is_dir());

    // The link journal: kept in the app data dir, never in the vault.
    assert_eq!(ok("link_journal_read", args("link_journal_read", vec![])), Value::Null);
    ok("link_journal_write_header", args("link_journal_write_header", vec![json!("H")]));
    ok("link_journal_write_note", args("link_journal_write_note", vec![json!(1), json!("B")]));
    ok("link_journal_write_note", args("link_journal_write_note", vec![json!(0), json!("A")]));
    assert_eq!(
        ok("link_journal_read", args("link_journal_read", vec![])),
        json!({"header": "H", "notes": ["A", "B"]})
    );
    assert!(dir.join("data").join("link-journal").is_dir());
    assert_eq!(std::fs::read_dir(dir.join("vault")).unwrap().count(), 0, "nothing lands in the vault");
    ok("link_journal_clear", args("link_journal_clear", vec![]));
    assert_eq!(ok("link_journal_read", args("link_journal_read", vec![])), Value::Null);

    // A new vault: one folder is made next to the first one, opened and remembered.
    let fresh = dir.join("fresh").to_string_lossy().into_owned();
    let created = ok("vault_create", args("vault_create", vec![json!(fresh)]));
    assert_eq!(created["name"], "fresh");
    assert!(dir.join("fresh").is_dir());
    assert!(call("vault_create", json!({"folder": "x"})).is_err());
    ok("vault_open", args("vault_open", vec![json!(vault)]));

    ok("vault_mkdir", args("vault_mkdir", vec![json!("notes")]));
    ok("vault_write", args("vault_write", vec![json!("notes/a.md"), json!("one")]));
    assert_eq!(ok("vault_read", args("vault_read", vec![json!("notes/a.md")])), "one");
    assert_eq!(ok("vault_exists", args("vault_exists", vec![json!("notes/a.md")])), true);
    assert_eq!(ok("vault_list", args("vault_list", vec![json!("notes")])), json!(["a.md"]));
    assert_eq!(ok("vault_list", args("vault_list", vec![json!("")])), json!(["notes"]));
    // camelCase on the wire: `isDir`, not `is_dir`.
    assert_eq!(
        ok("vault_tree", args("vault_tree", vec![])),
        json!([
            {"path": "notes", "name": "notes", "isDir": true, "depth": 0, "ext": ""},
            {"path": "notes/a.md", "name": "a.md", "isDir": false, "depth": 1, "ext": "md"},
        ])
    );
    // `expectedBefore` (camelCase on the wire) must reach `expected_before`.
    assert_eq!(
        ok("vault_modify", args("vault_modify", vec![json!("notes/a.md"), json!("two"), json!("one")])),
        json!({"kind": "ok"})
    );
    assert_eq!(
        ok("vault_modify", args("vault_modify", vec![json!("notes/a.md"), json!("x"), json!("stale")])),
        json!({"kind": "conflict", "current": "two"})
    );
    // The index: commands, argument names, and the wire shape of a hit.
    assert_eq!(ok("app_version", args("app_version", vec![])), env!("CARGO_PKG_VERSION"));
    ok("vault_write", args("vault_write", vec![json!("notes/k.md"), json!("---
title: 실험
---
형질전환 효율")]));
    assert_eq!(ok("index_rebuild", args("index_rebuild", vec![]))["indexed"], 2);
    let res = ok("search", args("search", vec![json!("형질전환"), json!(10)]));
    assert_eq!(res["truncated"], false);
    let hits = &res["hits"];
    assert_eq!(hits.as_array().unwrap().len(), 1);
    assert_eq!(hits[0]["path"], "notes/k.md");
    assert_eq!(hits[0]["title"], "실험");
    assert!(hits[0]["snippet"].as_str().unwrap().contains("형질전환"));
    // The folder-scoped search: `prefix` reaches Rust, other folders are not searched.
    assert_eq!(
        ok("index_search_in", args("index_search_in", vec![json!("형질전환"), json!("notes"), json!(10)]))["hits"][0]["path"],
        "notes/k.md"
    );
    assert_eq!(
        ok("index_search_in", args("index_search_in", vec![json!("형질전환"), json!("note"), json!(10)])),
        json!({"hits": [], "truncated": false})
    );
    assert_eq!(
        call("index_search_in", args("index_search_in", vec![json!("x"), json!("../notes"), json!(10)])).unwrap_err()["kind"],
        "badInput"
    );
    ok("vault_write", args("vault_write", vec![json!("notes/k.md"), json!("agarose")]));
    ok("index_upsert", args("index_upsert", vec![json!("notes/k.md")]));
    assert_eq!(ok("search", args("search", vec![json!("agarose"), json!(10)]))["hits"][0]["path"], "notes/k.md");
    let page = ok("index_bodies", args("index_bodies", vec![Value::Null, json!(0)]));
    assert_eq!(page["items"].as_array().unwrap().len(), 1, "a limit of 0 is clamped to 1: {page}");
    assert!(page["next"].is_string(), "a full page names the next key: {page}");
    let rest = ok("index_bodies", args("index_bodies", vec![page["next"].clone(), json!(500)]));
    assert!(rest["items"].as_array().unwrap().iter().any(|i| i["path"] == "notes/k.md" && i["body"].is_string()), "{rest}");
    assert_eq!(rest["next"], Value::Null);
    ok("index_remove", args("index_remove", vec![json!("notes/k.md")]));
    assert_eq!(ok("search", args("search", vec![json!("agarose"), json!(10)])), json!({"hits": [], "truncated": false}));
    ok("vault_remove", args("vault_remove", vec![json!("notes/k.md")]));
    // `from` and `to` reach `rename`; an existing target is refused with `exists`.
    ok("vault_rename", args("vault_rename", vec![json!("notes/a.md"), json!("notes/b.md")]));
    assert_eq!(ok("vault_list", args("vault_list", vec![json!("notes")])), json!(["b.md"]));
    ok("vault_write", args("vault_write", vec![json!("notes/c.md"), json!("c")]));
    assert_eq!(
        call("vault_rename", args("vault_rename", vec![json!("notes/c.md"), json!("notes/b.md")])).unwrap_err()["kind"],
        "exists"
    );
    ok("vault_remove", args("vault_remove", vec![json!("notes/c.md")]));
    ok("vault_rename", args("vault_rename", vec![json!("notes/b.md"), json!("notes/a.md")]));
    // Only on a path that does not exist: Ok without touching the Recycle Bin.
    ok("vault_trash", args("vault_trash", vec![json!("notes/never-there.md")]));
    ok("vault_remove", args("vault_remove", vec![json!("notes/a.md")]));
    ok("vault_rmdir", args("vault_rmdir", vec![json!("notes")]));
    assert_eq!(std::fs::read_dir(dir.join("vault")).unwrap().count(), 0);

    // Images: raw bytes, not JSON (`Response::new`), so this goes straight
    // through `get_ipc_response` instead of `call`, which would deserialize.
    let png = [137u8, 80, 78, 71, 13, 10, 26, 10];
    std::fs::write(dir.join("vault").join("a.png"), png).unwrap();
    let raw = get_ipc_response(
        &webview,
        InvokeRequest {
            cmd: "vault_read_image".into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "http://tauri.localhost".parse().unwrap(),
            body: InvokeBody::Json(args("vault_read_image", vec![json!("a.png")])),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        },
    )
    .unwrap_or_else(|e| panic!("vault_read_image was refused: {e}"));
    match raw {
        InvokeResponseBody::Raw(bytes) => assert_eq!(bytes, png.to_vec()),
        other => panic!("expected raw bytes, got {other:?}"),
    }
    std::fs::write(dir.join("vault").join("a.html"), "<p>").unwrap();
    assert_eq!(
        call("vault_read_image", args("vault_read_image", vec![json!("a.html")])).unwrap_err()["kind"],
        "notImage"
    );
    std::fs::remove_file(dir.join("vault").join("a.html")).unwrap();
    assert_eq!(ok("vault_list_images", args("vault_list_images", vec![])), json!(["a.png"]));
    std::fs::remove_file(dir.join("vault").join("a.png")).unwrap();

    // Open with the default app / show in folder: `path` reaches the checks.
    // Only refused calls here, so nothing is ever launched by the test.
    std::fs::write(dir.join("vault").join("run.exe"), "MZ").unwrap();
    assert_eq!(
        call("vault_open_default", args("vault_open_default", vec![json!("run.exe")])).unwrap_err()["kind"],
        "badInput"
    );
    std::fs::remove_file(dir.join("vault").join("run.exe")).unwrap();
    assert!(call("vault_reveal", args("vault_reveal", vec![json!("../outside.pdf")])).is_err());

    // Viewer bytes: a raw response like vault_read_image; escapes are refused.
    std::fs::write(dir.join("vault").join("plate.csv"), "a,b\n1,2").unwrap();
    let raw = get_ipc_response(
        &webview,
        InvokeRequest {
            cmd: "vault_read_bytes".into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "http://tauri.localhost".parse().unwrap(),
            body: InvokeBody::Json(args("vault_read_bytes", vec![json!("plate.csv")])),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        },
    )
    .unwrap_or_else(|e| panic!("vault_read_bytes was refused: {e}"));
    match raw {
        InvokeResponseBody::Raw(bytes) => assert_eq!(bytes, b"a,b\n1,2".to_vec()),
        other => panic!("expected raw bytes, got {other:?}"),
    }
    std::fs::remove_file(dir.join("vault").join("plate.csv")).unwrap();
    assert_eq!(
        call("vault_read_bytes", args("vault_read_bytes", vec![json!("../outside.csv")])).unwrap_err()["kind"],
        "escape"
    );

    // File card facts: size and modified time; escapes are refused.
    std::fs::write(dir.join("vault").join("protocol.pdf"), "%PDF").unwrap();
    let info = ok("vault_file_info", args("vault_file_info", vec![json!("protocol.pdf")]));
    assert_eq!(info["size"], 4, "{info}");
    assert!(info["modified"].is_number(), "{info}");
    std::fs::remove_file(dir.join("vault").join("protocol.pdf")).unwrap();
    assert_eq!(call("vault_file_info", args("vault_file_info", vec![json!("../outside.pdf")])).unwrap_err()["kind"], "escape");

    // Creation times: one entry per path, `null` for a missing file; too many
    // paths is a malformed argument (`badInput`), not an io error.
    let times = ok("vault_created_times", args("vault_created_times", vec![json!(["a.md"])]));
    assert_eq!(times.as_array().map(Vec::len), Some(1), "{times}");
    let many: Vec<Value> = (0..20_001).map(|i| json!(format!("n{i}.md"))).collect();
    assert_eq!(
        call("vault_created_times", args("vault_created_times", vec![Value::Array(many)])).unwrap_err()["kind"],
        "badInput"
    );

    // Print "Open in browser": a note ID that is not LN- plus 8 characters is
    // refused as badInput before anything is written or opened.
    assert_eq!(
        call("print_open_in_browser", args("print_open_in_browser", vec![json!("note"), json!("bad"), json!("<p>")]))
            .unwrap_err()["kind"],
        "badInput"
    );

    // Image write: a raw body, so the fixture lists header names instead of
    // JSON argument names. Values are percent-encoded (`encodeURIComponent`),
    // because a header value must be ASCII and a Korean name is not.
    let raw_call = |cmd: &str, vals: Vec<&str>, body: Vec<u8>| -> Result<Value, Value> {
        used.borrow_mut().insert(cmd.to_string());
        let names = fixture[cmd].as_array().unwrap_or_else(|| panic!("{cmd} missing from ipc-args.json"));
        assert_eq!(names.len(), vals.len(), "{cmd}: fixture lists {names:?}");
        let mut headers = tauri::http::HeaderMap::new();
        for (n, v) in names.iter().zip(vals) {
            headers.insert(
                tauri::http::HeaderName::from_bytes(n.as_str().unwrap().as_bytes()).unwrap(),
                tauri::http::HeaderValue::from_str(v).unwrap(),
            );
        }
        get_ipc_response(
            &webview,
            InvokeRequest {
                cmd: cmd.into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: "http://tauri.localhost".parse().unwrap(),
                body: InvokeBody::Raw(body),
                headers,
                invoke_key: INVOKE_KEY.to_string(),
            },
        )
        .map(|b| b.deserialize::<Value>().unwrap())
    };
    assert_eq!(
        raw_call("vault_write_image", vec!["exp%2Fimages", "p.png"], vec![1, 2]).unwrap(),
        json!("exp/images/p.png")
    );
    assert_eq!(std::fs::read(dir.join("vault").join("exp/images/p.png")).unwrap(), vec![1u8, 2]);
    assert_eq!(
        raw_call("vault_write_image", vec!["exp/images", "p.png"], vec![3]).unwrap(),
        json!("exp/images/p 1.png"),
        "never overwrites"
    );
    assert_eq!(
        raw_call("vault_write_image", vec!["exp", "%EC%82%AC%EC%A7%84.png"], vec![4]).unwrap(),
        json!("exp/사진.png")
    );
    assert!(raw_call("vault_write_image", vec!["..", "p.png"], vec![1]).is_err());
    assert!(raw_call("vault_write_image", vec!["exp", "p.html"], vec![1]).is_err());
    // A JSON body is refused: the bytes must come raw.
    assert!(call("vault_write_image", json!({"dir": "exp", "name": "q.png"})).is_err());
    // Scan images: the same raw protocol, but exactly the name given; a
    // taken name is `exists` (the TS `freeName` loop picks the next one).
    assert_eq!(
        raw_call("scan_write_image", vec!["exp%2Fimages%2Fscans", "LN-7K3M9QX2_u1_p1_20261015.jpg"], vec![5]).unwrap(),
        json!("exp/images/scans/LN-7K3M9QX2_u1_p1_20261015.jpg")
    );
    assert_eq!(
        raw_call("scan_write_image", vec!["exp/images/scans", "LN-7K3M9QX2_u1_p1_20261015.jpg"], vec![6]).unwrap_err()["kind"],
        "exists"
    );
    assert_eq!(
        std::fs::read(dir.join("vault").join("exp/images/scans/LN-7K3M9QX2_u1_p1_20261015.jpg")).unwrap(),
        vec![5u8],
        "never overwrites"
    );
    assert_eq!(raw_call("scan_write_image", vec!["exp", "p.svg"], vec![1]).unwrap_err()["kind"], "notImage");
    assert_eq!(raw_call("scan_write_image", vec!["..", "p.png"], vec![1]).unwrap_err()["kind"], "escape");
    assert!(call("scan_write_image", json!({"dir": "exp", "name": "q.png"})).is_err());
    // Non-image attachments: the same raw protocol, only into a resources folder.
    assert_eq!(
        raw_call("vault_write_attachment", vec!["exp%2Fresources", "plate.csv"], vec![9]).unwrap(),
        json!("exp/resources/plate.csv")
    );
    assert_eq!(
        raw_call("vault_write_attachment", vec!["exp/resources", "plate.csv"], vec![9]).unwrap(),
        json!("exp/resources/plate 1.csv"),
        "never overwrites"
    );
    assert_eq!(raw_call("vault_write_attachment", vec!["exp", "plate.csv"], vec![1]).unwrap_err()["kind"], "badInput");
    assert_eq!(
        raw_call("vault_write_attachment", vec!["exp/resources", "run.exe"], vec![1]).unwrap_err()["kind"],
        "badInput"
    );
    assert!(call("vault_write_attachment", json!({"dir": "exp/resources", "name": "q.csv"})).is_err());
    std::fs::remove_dir_all(dir.join("vault").join("exp")).unwrap();

    // A dropped connection file: raw bytes and a percent-encoded name, the same
    // checks and parser as a picked file. The keys are bound to the file's URLs
    // and the summary carries no key. A dropped file has no path, so nothing
    // can be deleted afterwards.
    let conn = br#"{"partbank":{"url":"https://pb.ipc.example","apiKey":"pbk_t_file"}}"#.to_vec();
    let done = raw_call("integration_import_bytes", vec!["%EC%97%B0%EA%B2%B0.json"], conn).unwrap();
    assert_eq!(
        done,
        json!({"status": "done", "imported": [{"part": "partbank", "keySaved": true}], "invalid": [], "mcp": [],
               "settings": {"partbankWebUrl": "https://pb.ipc.example"}})
    );
    assert!(!done.to_string().contains("pbk_t"), "{done}");
    ok("settings_vault_write", args("settings_vault_write", vec![json!(r#"{"partbankWebUrl":"https://pb.ipc.example"}"#)]));
    assert_eq!(ok("secret_status", args("secret_status", vec![]))["set"]["partbankWeb"], true);
    assert_eq!(
        call("integration_import_delete", args("integration_import_delete", vec![json!(true)])).unwrap_err()["kind"],
        "badInput"
    );
    ok("settings_vault_write", args("settings_vault_write", vec![json!(r#"{"schemaVersion":2}"#)]));
    assert_eq!(
        raw_call("integration_import_bytes", vec!["conn.exe"], b"PARTBANK_URL=https://x.example".to_vec()).unwrap(),
        json!({"status": "refused", "reason": "wrongType"})
    );
    assert_eq!(
        raw_call("integration_import_bytes", vec!["conn.env"], vec![b'#'; 64 * 1024 + 1]).unwrap(),
        json!({"status": "refused", "reason": "tooLarge"})
    );
    // A JSON body is refused: the bytes must come raw.
    assert!(call("integration_import_bytes", json!({"name": "conn.env"})).is_err());

    // The MCP client: the webview names a server id, never a URL. A token
    // goes in once; only a flag and an epoch come back. Nothing here reaches
    // a server: there is no stored token or no cached tool list each time.
    let first = responses.borrow().len();
    let sid = json!("0a1b2c3d");
    assert_eq!(ok("mcp_client_secret_status", args("mcp_client_secret_status", vec![])), json!({}));
    assert_eq!(ok("mcp_client_tools_cached", args("mcp_client_tools_cached", vec![])), json!({}));
    assert_eq!(call("mcp_client_connect", args("mcp_client_connect", vec![sid.clone()])).unwrap_err()["kind"], "notConfigured");
    ok(
        "settings_vault_write",
        args("settings_vault_write", vec![json!(r#"{"mcpClientServers":[{"id":"0a1b2c3d","name":"Test","url":"http://127.0.0.1:9/mcp","auth":"bearer","enabled":true}]}"#)]),
    );
    assert_eq!(
        call("mcp_client_secret_set", args("mcp_client_secret_set", vec![sid.clone(), json!("<YOUR_TOKEN>")])).unwrap_err()["kind"],
        "badInput"
    );
    assert_eq!(ok("mcp_client_secret_set", args("mcp_client_secret_set", vec![sid.clone(), json!("Bearer test-token-ipc-123")])), Value::Null);
    assert_eq!(ok("mcp_client_secret_status", args("mcp_client_secret_status", vec![])), json!({"0a1b2c3d": {"set": true, "epoch": 1}}));
    // No cached tool list yet: the call is refused before anything is sent.
    assert_eq!(
        call("mcp_client_call", args("mcp_client_call", vec![sid.clone(), json!("get_part"), json!({}), json!("mc1")])).unwrap_err()["kind"],
        "badInput"
    );
    assert_eq!(ok("mcp_client_disconnect", args("mcp_client_disconnect", vec![sid.clone()])), Value::Null);
    assert_eq!(ok("mcp_client_secret_clear", args("mcp_client_secret_clear", vec![sid.clone()])), Value::Null);
    assert_eq!(ok("mcp_client_secret_status", args("mcp_client_secret_status", vec![])), json!({"0a1b2c3d": {"set": false, "epoch": 2}}));
    // A bearer server without a token: keyMissing, nothing sent.
    assert_eq!(call("mcp_client_connect", json!({"id": "0a1b2c3d"})).unwrap_err()["kind"], "keyMissing");
    ok("mcp_client_secret_set", args("mcp_client_secret_set", vec![sid.clone(), json!("test-token-ipc-123")]));
    assert_eq!(ok("mcp_client_forget", args("mcp_client_forget", vec![sid.clone()])), Value::Null);
    assert_eq!(ok("mcp_client_secret_status", args("mcp_client_secret_status", vec![])), json!({"0a1b2c3d": {"set": false, "epoch": 4}}));
    // The cached tool list is not a document the webview may write.
    assert!(call("integration_state_write", json!({"name": "mcpClientTools", "content": "{}"})).is_err());
    for r in responses.borrow()[first..].iter() {
        assert!(!r.contains("test-token-ipc"), "{r}");
    }
    ok("settings_vault_write", args("settings_vault_write", vec![json!(r#"{"schemaVersion":2}"#)]));

    // Literature search: the webview names a source and a query or id, never a
    // host. Nothing here reaches a server: the source is off, or the input is
    // refused before anything is sent. The NCBI key is a fixed-origin slot.
    ok(
        "settings_vault_write",
        args("settings_vault_write", vec![json!(r#"{"scholarSources":{"pubmed":false,"europepmc":false,"crossref":false,"biorxiv":false}}"#)]),
    );
    assert_eq!(
        call("scholar_search", args("scholar_search", vec![json!("pubmed"), json!("crispr"), json!(5), json!(false), json!("sc1")])).unwrap_err()["kind"],
        "notConfigured"
    );
    assert_eq!(
        call("scholar_get", args("scholar_get", vec![json!("pubmed"), json!("123"), json!("sc2")])).unwrap_err()["kind"],
        "notConfigured"
    );
    assert_eq!(call("scholar_search", json!({"source": "nowhere", "query": "x"})).unwrap_err()["kind"], "badInput");
    assert_eq!(
        call("secret_set", args("secret_set", vec![json!("ncbiEutils"), json!("short")])).unwrap_err()["kind"],
        "badInput"
    );
    ok("secret_set", args("secret_set", vec![json!("ncbiEutils"), json!("testncbikey123")]));
    let status = ok("secret_status", args("secret_status", vec![]));
    assert_eq!((&status["set"]["ncbiEutils"], &status["epoch"]["ncbiEutils"]), (&json!(true), &json!(1)));
    ok("secret_clear", args("secret_clear", vec![json!("ncbiEutils")]));
    assert_eq!(ok("secret_status", args("secret_status", vec![]))["set"]["ncbiEutils"], false);
    ok("settings_vault_write", args("settings_vault_write", vec![json!(r#"{"schemaVersion":2}"#)]));
    // The GitHub part: the token goes to the keychain slot and the client ID
    // to the app-wide GitHub settings, never to the vault settings or the
    // answer. Owner and visibility keys are ignored.
    let conn = format!("GITHUB_CLIENT_ID=Iv1.import\nGITHUB_TOKEN={FAKE_GITHUB_TOKEN}\nGITHUB_OWNER=kim-lab\n");
    let done = raw_call("integration_import_bytes", vec!["conn.env"], conn.into_bytes()).unwrap();
    assert_no_github_token(&done.to_string());
    assert_eq!(
        done,
        json!({"status": "done", "imported": [{"part": "github", "keySaved": true}], "invalid": [], "mcp": [], "settings": {}})
    );
    let status = ok("secret_status", args("secret_status", vec![]));
    assert_no_github_token(&status.to_string());
    assert_eq!(status["set"]["github"], true);
    assert_eq!(
        ok("github_app_settings_get", args("github_app_settings_get", vec![])),
        json!({"clientId": "Iv1.import", "clientIdDefault": false, "builtinAvailable": false, "forgetOnExit": false})
    );
    let bad = raw_call("integration_import_bytes", vec!["conn.json"], br#"{"github":{"token":"abc"}}"#.to_vec()).unwrap();
    assert_eq!(bad["invalid"], json!([{"part": "github", "field": "token", "reason": "badToken"}]));
    assert_eq!(ok("github_sign_out", args("github_sign_out", vec![])), Value::Null);
    ok("github_app_settings_set", args("github_app_settings_set", vec![json!({"clientId": null})]));
    assert_eq!(ok("secret_status", args("secret_status", vec![]))["set"]["github"], false);

    // The MCP token (Credential Manager; here the memory store): the webview
    // learns a flag and an epoch, and the copy goes to the clipboard from Rust.
    let first = responses.borrow().len();
    assert_eq!(ok("mcp_token_status", args("mcp_token_status", vec![])), json!({"set": false, "epoch": 0}));
    assert_eq!(ok("mcp_token_regenerate", args("mcp_token_regenerate", vec![])), json!({"set": true, "epoch": 1}));
    assert_eq!(ok("mcp_token_status", args("mcp_token_status", vec![])), json!({"set": true, "epoch": 1}));
    assert_eq!(ok("mcp_token_copy", args("mcp_token_copy", vec![Value::Null])), Value::Null);
    {
        use labnoteo_app_lib::mcp::Clipboard;
        let copied = clip.get().expect("the token is on the (fake) clipboard");
        assert!(has_48_hex(&copied), "the clipboard holds the token");
        // A client's setup holds the same token, filled in by Rust.
        let snippet = json!({"client": "claudeCode", "port": 3987});
        assert_eq!(ok("mcp_token_copy", args("mcp_token_copy", vec![snippet])), Value::Null);
        let setup = clip.get().expect("the setup is on the (fake) clipboard");
        assert!(setup.starts_with("claude mcp add") && setup.contains(&format!("Bearer {copied}")), "{setup}");
        let bad = json!({"client": "claudeCode", "port": 80});
        assert_eq!(call("mcp_token_copy", args("mcp_token_copy", vec![bad])).unwrap_err()["kind"], "badInput");
        assert!(call("mcp_token_copy", args("mcp_token_copy", vec![json!({"client": "other", "port": 3987})])).is_err());
        // "Open labnoteO link" (SP6-B1): the clipboard holding the token or its
        // setup gives nothing; a link is handed out, trimmed.
        assert_eq!(ok("clipboard_labnoteo_link", args("clipboard_labnoteo_link", vec![])), Value::Null);
        clip.set_secret(" labnoteo://open?file=a.md
").unwrap();
        assert_eq!(ok("clipboard_labnoteo_link", args("clipboard_labnoteo_link", vec![])), json!("labnoteo://open?file=a.md"));
        for r in responses.borrow()[first..].iter() {
            assert!(!r.contains(&copied), "{r}");
        }
    }
    // The MCP server and its bridge: a port outside 1024..=65535 is refused,
    // a free port starts it, and a call id nobody emitted is never claimed
    // or answered.
    assert_eq!(
        ok("mcp_status", args("mcp_status", vec![])),
        json!({"running": false, "port": null, "tokenSet": true, "tokenEpoch": 1})
    );
    assert_eq!(call("mcp_start", args("mcp_start", vec![json!(0), json!([])])).unwrap_err()["kind"], "badInput");
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let tool = json!([{"name": "read_note", "description": "Read", "inputSchema": {"type": "object"}, "mutates": false}]);
    let started = ok("mcp_start", args("mcp_start", vec![json!(free), tool]));
    assert_eq!(started["running"], true);
    assert_eq!(started["port"], free);
    assert_eq!(ok("mcp_status", args("mcp_status", vec![]))["running"], true);
    assert_eq!(ok("mcp_claim", args("mcp_claim", vec![json!("nope")])), json!(false));
    assert_eq!(
        ok("mcp_reply", args("mcp_reply", vec![json!("nope"), json!({"kind": "result", "result": {"content": []}})])),
        json!(false)
    );
    assert_eq!(ok("mcp_drain", args("mcp_drain", vec![])), json!(0));
    assert_eq!(ok("mcp_stop", args("mcp_stop", vec![])), Value::Null);
    assert_eq!(ok("mcp_status", args("mcp_status", vec![]))["running"], false);
    for r in responses.borrow().iter() {
        assert!(!has_48_hex(r), "a response holds a 48-hex string: {r}");
    }

    // The skill installer writes only the embedded SKILL.md, only into the
    // temp home or the (fake) picked path; the commands take no content or path.
    {
        use labnoteo_app_lib::skill::SKILL_TEXT;
        std::fs::create_dir_all(dir.join("home")).unwrap();
        std::fs::create_dir_all(dir.join("saved")).unwrap();
        let skill = dir.join("home").join(".claude").join("skills").join("labnoteo").join("SKILL.md");
        let shown = skill.to_string_lossy().into_owned();
        assert_eq!(
            ok("skill_status", args("skill_status", vec![])),
            json!({"target": shown, "exists": false, "same": false})
        );
        assert_eq!(ok("skill_install", args("skill_install", vec![json!(false)])), json!({"written": true}));
        assert_eq!(std::fs::read(&skill).unwrap(), SKILL_TEXT.as_bytes());
        assert_eq!(ok("skill_status", args("skill_status", vec![]))["same"], true);
        assert_eq!(ok("skill_install", args("skill_install", vec![json!(false)])), json!({"written": false}));
        std::fs::write(&skill, "mine").unwrap();
        assert_eq!(call("skill_install", args("skill_install", vec![json!(false)])).unwrap_err()["kind"], "exists");
        assert_eq!(std::fs::read_to_string(&skill).unwrap(), "mine");
        assert_eq!(ok("skill_install", args("skill_install", vec![json!(true)])), json!({"written": true}));
        assert_eq!(std::fs::read(&skill).unwrap(), SKILL_TEXT.as_bytes());
        let saved = dir.join("saved").join("SKILL.md");
        assert_eq!(ok("skill_save_as", args("skill_save_as", vec![])), json!(saved.to_string_lossy()));
        assert_eq!(std::fs::read(&saved).unwrap(), SKILL_TEXT.as_bytes());
        assert_eq!(ok("skill_save_as", args("skill_save_as", vec![])), Value::Null, "cancel");
        assert!(call("skill_install", json!({})).is_err(), "overwrite is required");
    }

    // Chat history per experiment folder: Rust keys it from the open vault and
    // the validated folder; the webview sends only the folder, the token it was
    // given and the document. Nothing lands in the vault.
    {
        std::fs::create_dir_all(dir.join("vault").join("001_Exp")).unwrap();
        let before: Vec<_> = std::fs::read_dir(dir.join("vault").join("001_Exp")).unwrap().collect();
        assert!(before.is_empty());
        let read = ok("assistant_history_read", args("assistant_history_read", vec![json!("001_Exp")]));
        assert_eq!(read["doc"], json!({"version": 1, "folder": "001_Exp", "updated": 0.0, "messages": []}));
        let token = read["token"].as_str().unwrap().to_string();
        assert_eq!(token.len(), 32);
        let doc = json!({"version": 1, "folder": "001_Exp", "updated": 2.0,
            "messages": [{"id": "m1", "role": "user", "text": "PCR 조건", "ts": 1.0}]});
        assert_eq!(
            ok("assistant_history_write", args("assistant_history_write", vec![json!("001_Exp"), json!(token), doc])),
            Value::Null
        );
        let again = ok("assistant_history_read", args("assistant_history_read", vec![json!("001_Exp")]));
        assert_eq!(again["doc"]["messages"][0]["text"], "PCR 조건");
        assert_eq!(ok("assistant_history_stats", args("assistant_history_stats", vec![]))["folders"], 1);
        assert!(std::fs::read_dir(dir.join("vault").join("001_Exp")).unwrap().next().is_none());
        assert!(dir.join("data").join("assistant").join("history").join(format!("{token}.json")).is_file());
        assert_eq!(
            call("assistant_history_read", args("assistant_history_read", vec![json!("../x")])).unwrap_err()["kind"],
            "badFolder"
        );
        assert_eq!(
            call(
                "assistant_history_write",
                args("assistant_history_write", vec![json!("001_Exp"), json!("0"), json!({"version": 1, "folder": "", "updated": 0, "messages": []})])
            )
            .unwrap_err()["kind"],
            "vaultChanged"
        );
        assert_eq!(ok("assistant_history_clear", args("assistant_history_clear", vec![json!("001_Exp")])), Value::Null);
        assert_eq!(ok("assistant_history_stats", args("assistant_history_stats", vec![])), json!({"folders": 0, "bytes": 0}));
        assert_eq!(ok("assistant_history_clear_all", args("assistant_history_clear_all", vec![])), json!(0));
        assert!(call("assistant_history_read", json!({"path": "001_Exp"})).is_err(), "folder is required");
    }

    // assistant.json survived the vault switches above and never went into a vault.
    assert_eq!(
        ok("assistant_config_read", args("assistant_config_read", vec![])),
        json!({"searxngUrl": "https://search.example/searxng"})
    );
    assert!(!dir.join("vault").join("assistant.json").exists());
    assert!(!dir.join("fresh").join("assistant.json").exists());

    // The desktop pet: quiet mode lives in pet-window.json beside settings.json (here: no config dir known, so it
    // stays off and nothing is written). The window commands need a real window and are only checked for their
    // argument names; a layout with an unknown mode or field is refused before anything else.
    assert_eq!(ok("pet_quiet_get", args("pet_quiet_get", vec![])), json!(false));
    assert_eq!(ok("pet_quiet_set", args("pet_quiet_set", vec![json!(true)])), Value::Null);
    assert_eq!(ok("pet_quiet_get", args("pet_quiet_get", vec![])), json!(false));
    assert!(call("pet_set_layout", args("pet_set_layout", vec![json!({"mode": "evil"})])).is_err());
    assert!(call("pet_set_layout", json!({"args": {"mode": "sprite", "cmd": "x"}})).is_err());
    assert_eq!(call("pet_geometry", args("pet_geometry", vec![])).unwrap_err(), json!("notStarted"));
    // The bubble size: nothing to size before a pet has started; negative or fractional sizes never reach the command.
    assert_eq!(call("pet_panel_size", args("pet_panel_size", vec![json!(400), json!(500), json!(true)])).unwrap_err(), json!("notStarted"));
    assert!(call("pet_panel_size", json!({"w": -1, "h": 500, "commit": false})).is_err());
    assert!(call("pet_panel_size", json!({"w": 400.5, "h": 500, "commit": false})).is_err());
    assert!(call("pet_panel_size", json!({"w": 400, "h": 500})).is_err());
    // Not called here (a mock window would be hidden, destroyed or raised): their argument lists are still checked.
    for cmd in ["pet_start", "pet_close", "pet_hide", "pet_open_main", "pet_start_failed", "pet_subscribe"] {
        let n = fixture[cmd].as_array().unwrap().len();
        let _ = args(cmd, (0..n).map(|_| json!(0)).collect());
    }
    // The two relays carry only their fixed event names; anything else (the global bus names) is refused.
    for ev in ["llm://frame", "vault://changed", "github://progress", "pet:call", "pet:ready", "pet:closed", "pet:ask", "pet:answer"] {
        assert_eq!(ok("pet_relay", args("pet_relay", vec![json!(ev), json!({})])), json!(false), "{ev}");
    }
    for ev in ["pet:state", "pet:chat", "pet:result"] {
        assert_eq!(ok("pet_relay", args("pet_relay", vec![json!(ev), json!({})])), json!(false), "no pet is listening: {ev}");
    }
    for ev in ["llm://frame", "vault://changed", "pet:state", "pet:chat", "pet:result", "pet:closed", "pet:ask", "pet:clear"] {
        assert_eq!(ok("pet_to_main", args("pet_to_main", vec![json!(ev), json!({})])), json!(false), "{ev}");
    }
    for ev in ["pet:call", "pet:ready"] {
        assert_eq!(ok("pet_to_main", args("pet_to_main", vec![json!(ev), json!({})])), json!(true), "{ev}");
    }
    // Switching the pet off in the main window (pet_close) lifts a "Hide for now", so switching it on starts a new one.
    {
        use tauri::Manager;
        let rt = app.state::<labnoteo_app_lib::pet::commands::PetRuntime>();
        rt.hidden.store(true, std::sync::atomic::Ordering::SeqCst);
        let _ = call("pet_close", args("pet_close", vec![]));
        assert!(!rt.hidden.load(std::sync::atomic::Ordering::SeqCst));
    }
    assert_eq!(call("pet_start", json!({"spriteW": 0, "spriteH": 96})).unwrap()["reason"], "size");
    assert_eq!(call("pet_start", json!({"spriteW": 9999, "spriteH": 96})).unwrap()["reason"], "size");

    // A misspelled argument is refused rather than ignored.
    assert!(call("vault_write", json!({"path": "b.md", "contents": "x"})).is_err());
    assert!(call("vault_list", json!({"path": ""})).is_err());
    assert!(call("vault_open", json!({"vault": "x"})).is_err());
    assert!(call("search", json!({"q": "x", "limit": 5})).is_err());
    // A fixture entry nobody exercises pins nothing: every one was called above.
    let fixture_keys: std::collections::BTreeSet<String> = fixture.as_object().unwrap().keys().cloned().collect();
    assert_eq!(*used.borrow(), fixture_keys, "commands this test called vs ipc-args.json");
    // No response, success or error, ever carried a key back to the webview.
    let leaked: Vec<_> = responses.borrow().iter().filter(|r| r.contains("pbk_t") || r.contains("testncbikey")).cloned().collect();
    assert!(leaked.is_empty(), "a response contained the key: {leaked:?}");

    drop(webview);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The command names `register_commands!` registers, read from its source: the
/// one list the app really uses, so it cannot drift from a copy.
fn registered_commands() -> std::collections::BTreeSet<String> {
    let lib = include_str!("../src/lib.rs");
    assert_eq!(lib.matches("generate_handler![").count(), 1, "expected exactly one handler list in lib.rs");
    let start = lib.find("generate_handler![").unwrap() + "generate_handler![".len();
    let list = &lib[start..start + lib[start..].find(']').expect("handler list is closed by ]")];
    list.split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| p.rsplit("::").next().unwrap().to_string())
        .collect()
}

/// Adding a command without adding it to `ipc-args.json` (and so to both
/// round-trip tests) fails here, and so does leaving a removed command behind.
#[test]
fn fixture_covers_every_registered_command() {
    let fixture: Value = serde_json::from_str(ARGS).unwrap();
    let in_fixture: std::collections::BTreeSet<String> = fixture.as_object().unwrap().keys().cloned().collect();
    let registered = registered_commands();
    assert!(registered.contains("app_version") && registered.contains("search"), "parsed {registered:?}");
    let missing: Vec<_> = registered.difference(&in_fixture).collect();
    let stale: Vec<_> = in_fixture.difference(&registered).collect();
    assert!(missing.is_empty(), "registered but not in ipc-args.json: {missing:?}");
    assert!(stale.is_empty(), "in ipc-args.json but not registered: {stale:?}");
}

/// What `FsError` puts in `kind`, for each way it can be built.
#[test]
fn error_kinds_match_the_typescript_side() {
    use labnoteo_app_lib::vault::fs::FsError;
    use labnoteo_app_lib::vault::path::VaultError;
    use std::io::{Error, ErrorKind};
    let kind = |e: FsError| serde_json::to_value(&e).unwrap()["kind"].as_str().unwrap().to_string();
    let message = |e: FsError| serde_json::to_value(&e).unwrap()["message"].is_string();
    // Exhaustive on purpose: a new variant stops compiling here until it is
    // given a kind in the fixture.
    let _: fn(&FsError) = |e| match e {
        FsError::Forbidden
        | FsError::NoVault
        | FsError::Vault(_)
        | FsError::Io(_)
        | FsError::PathTooLong(_)
        | FsError::Exists
        | FsError::NotImage
        | FsError::TooLarge
        | FsError::BadInput(_)
        | FsError::Locked(_) => (),
    };
    let fixture: std::collections::BTreeMap<String, String> = serde_json::from_str(ERRORS).unwrap();
    let actual: std::collections::BTreeMap<String, String> = [
        ("forbidden", kind(FsError::Forbidden)),
        ("noVault", kind(FsError::NoVault)),
        ("escape", kind(FsError::Vault(VaultError::Escape))),
        ("vaultNotFound", kind(FsError::Vault(VaultError::NotFound))),
        ("notFound", kind(FsError::Io(Error::from(ErrorKind::NotFound)))),
        ("io", kind(FsError::Io(Error::from(ErrorKind::PermissionDenied)))),
        ("pathTooLong", kind(FsError::PathTooLong(Error::from_raw_os_error(206)))),
        ("exists", kind(FsError::Exists)),
        ("notImage", kind(FsError::NotImage)),
        ("tooLarge", kind(FsError::TooLarge)),
        ("badInput", kind(FsError::BadInput("x".into()))),
        ("locked", kind(FsError::Locked(Error::from_raw_os_error(32)))),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    assert_eq!(actual, fixture, "kinds the Rust side sends vs ipc-errors.json");
    // A missing file inside the vault layer is the same `notFound` as one at the top.
    assert_eq!(kind(FsError::Vault(VaultError::Io(Error::from(ErrorKind::NotFound)))), fixture["notFound"]);
    // Error 206 is `pathTooLong` however it is wrapped, and `From` routes it there.
    assert_eq!(kind(FsError::Vault(VaultError::Io(Error::from_raw_os_error(206)))), fixture["pathTooLong"]);
    assert_eq!(kind(FsError::from(Error::from_raw_os_error(206))), fixture["pathTooLong"]);
    // Sharing (32) and lock (33) violations are `locked` however they are wrapped.
    assert_eq!(kind(FsError::from(Error::from_raw_os_error(33))), fixture["locked"]);
    assert_eq!(kind(FsError::Vault(VaultError::Io(Error::from_raw_os_error(32)))), fixture["locked"]);
    assert!(message(FsError::NoVault), "every error carries a display message");
}

/// What `NetError` puts in `kind`, one entry per `NetErrorKind`.
#[test]
fn net_error_kinds_match_the_fixture() {
    use labnoteo_app_lib::net::NetErrorKind as K;
    let fixture: std::collections::BTreeMap<String, String> = serde_json::from_str(NET_ERRORS).unwrap();
    assert_eq!(fixture.len(), 28, "ipc-net-errors.json lists every kind");
    let all = [
        K::NotConfigured, K::KeyMissing, K::InvalidUrl, K::ForbiddenPath, K::Offline, K::Timeout,
        K::Tls, K::Redirect, K::Status, K::NotJson, K::TooLarge, K::Cancelled, K::Keychain,
        K::BadInput, K::Remote, K::NoResult, K::Insecure, K::Io, K::McpAuth, K::McpProtocol,
        K::McpModernOnly, K::McpToolError, K::JsonDisabled, K::RateLimited, K::EnginesDown, K::Blocked,
        K::UnsupportedType, K::Unauthorized,
    ];
    // Exhaustive on purpose: a new variant stops compiling here until it is
    // given a name (and an entry in the fixture).
    let name = |k: &K| match k {
        K::NotConfigured => "notConfigured",
        K::KeyMissing => "keyMissing",
        K::InvalidUrl => "invalidUrl",
        K::ForbiddenPath => "forbiddenPath",
        K::Offline => "offline",
        K::Timeout => "timeout",
        K::Tls => "tls",
        K::Redirect => "redirect",
        K::Status => "status",
        K::NotJson => "notJson",
        K::TooLarge => "tooLarge",
        K::Cancelled => "cancelled",
        K::Keychain => "keychain",
        K::BadInput => "badInput",
        K::Remote => "remote",
        K::NoResult => "noResult",
        K::Insecure => "insecure",
        K::Io => "io",
        K::McpAuth => "mcpAuth",
        K::McpProtocol => "mcpProtocol",
        K::McpModernOnly => "mcpModernOnly",
        K::McpToolError => "mcpToolError",
        K::JsonDisabled => "jsonDisabled",
        K::RateLimited => "rateLimited",
        K::EnginesDown => "enginesDown",
        K::Blocked => "blocked",
        K::UnsupportedType => "unsupportedType",
        K::Unauthorized => "unauthorized",
    };
    for k in &all {
        let expected = fixture.get(name(k)).unwrap_or_else(|| panic!("{} missing from ipc-net-errors.json", name(k)));
        assert_eq!(serde_json::to_value(k).unwrap(), Value::String(expected.clone()), "kind {}", name(k));
    }
    let named: std::collections::BTreeSet<&str> = all.iter().map(name).collect();
    assert_eq!(named.len(), 28);
}

/// What `McpError` puts in `kind`, one entry per `McpErrorKind`.
#[test]
fn mcp_error_kinds_match_the_fixture() {
    use labnoteo_app_lib::mcp::{McpError, McpErrorKind as K};
    let fixture: std::collections::BTreeMap<String, String> = serde_json::from_str(MCP_ERRORS).unwrap();
    // Exhaustive on purpose: a new variant stops compiling here until it is
    // given a name (and an entry in the fixture).
    let name = |k: &K| match k {
        K::PortInUse => "portInUse",
        K::Keychain => "keychain",
        K::BadInput => "badInput",
        K::Clipboard => "clipboard",
        K::Io => "io",
        K::NotRunning => "notRunning",
    };
    let all = [K::PortInUse, K::Keychain, K::BadInput, K::Clipboard, K::Io, K::NotRunning];
    assert_eq!(fixture.len(), all.len(), "ipc-mcp-errors.json lists every kind");
    for k in &all {
        let expected = fixture.get(name(k)).unwrap_or_else(|| panic!("{} missing from ipc-mcp-errors.json", name(k)));
        let wire = serde_json::to_value(McpError::new(*k, "m")).unwrap();
        assert_eq!(wire, json!({"kind": expected, "message": "m"}), "kind {}", name(k));
    }
}

/// What `SkillError` puts in `kind`, one entry per `SkillErrorKind`.
#[test]
fn skill_error_kinds_match_the_fixture() {
    use labnoteo_app_lib::skill::{SkillError, SkillErrorKind as K};
    let fixture: std::collections::BTreeMap<String, String> = serde_json::from_str(SKILL_ERRORS).unwrap();
    // Exhaustive on purpose: a new variant stops compiling here until it is
    // given a name (and an entry in the fixture).
    let name = |k: &K| match k {
        K::Exists => "exists",
        K::Symlink => "symlink",
        K::NoHome => "noHome",
        K::Io => "io",
    };
    let all = [K::Exists, K::Symlink, K::NoHome, K::Io];
    assert_eq!(fixture.len(), all.len(), "ipc-skill-errors.json lists every kind");
    for k in &all {
        let expected = fixture.get(name(k)).unwrap_or_else(|| panic!("{} missing from ipc-skill-errors.json", name(k)));
        let wire = serde_json::to_value(SkillError::new(*k, "m")).unwrap();
        assert_eq!(wire, json!({"kind": expected, "message": "m"}), "kind {}", name(k));
    }
}

/// What `AssistantError` puts in `kind`, one entry per `AssistantErrorKind`.
#[test]
fn assistant_error_kinds_match_the_fixture() {
    use labnoteo_app_lib::assistant::{AssistantError, AssistantErrorKind as K};
    let fixture: std::collections::BTreeMap<String, String> = serde_json::from_str(ASSISTANT_ERRORS).unwrap();
    // Exhaustive on purpose: a new variant stops compiling here until it is
    // given a name (and an entry in the fixture).
    let name = |k: &K| match k {
        K::NoVault => "noVault",
        K::BadFolder => "badFolder",
        K::TooLarge => "tooLarge",
        K::VaultChanged => "vaultChanged",
        K::Io => "io",
        K::BadUrl => "badUrl",
    };
    let all = [K::NoVault, K::BadFolder, K::TooLarge, K::VaultChanged, K::Io, K::BadUrl];
    assert_eq!(fixture.len(), all.len(), "ipc-assistant-errors.json lists every kind");
    for k in &all {
        let expected = fixture.get(name(k)).unwrap_or_else(|| panic!("{} missing from ipc-assistant-errors.json", name(k)));
        let wire = serde_json::to_value(AssistantError::new(*k, "m")).unwrap();
        assert_eq!(wire, json!({"kind": expected, "message": "m"}), "kind {}", name(k));
    }
}

/// What `SkinError` puts in `kind`, one entry per `SkinErrorKind`; `detail` is
/// optional and sanitised.
#[test]
fn skin_error_kinds_match_the_fixture() {
    use labnoteo_app_lib::skins::{SkinError, SkinErrorKind as K};
    let fixture: std::collections::BTreeMap<String, String> = serde_json::from_str(SKIN_ERRORS).unwrap();
    // Exhaustive on purpose: a new variant stops compiling here until it is
    // given a name (and an entry in the fixture).
    let name = |k: &K| match k {
        K::TooLarge => "tooLarge",
        K::TooManyEntries => "tooManyEntries",
        K::BadArchive => "badArchive",
        K::BadPath => "badPath",
        K::FileNotAllowed => "fileNotAllowed",
        K::Symlink => "symlink",
        K::Encrypted => "encrypted",
        K::UnsupportedMethod => "unsupportedMethod",
        K::Duplicate => "duplicate",
        K::SizeMismatch => "sizeMismatch",
        K::CompressionRatio => "compressionRatio",
        K::ManifestMissing => "manifestMissing",
        K::ManifestInvalid => "manifestInvalid",
        K::LicenceMissing => "licenceMissing",
        K::LicenceNotAllowed => "licenceNotAllowed",
        K::StateMissing => "stateMissing",
        K::SheetMissing => "sheetMissing",
        K::SheetUnused => "sheetUnused",
        K::BadPng => "badPng",
        K::PngTooLarge => "pngTooLarge",
        K::SheetSize => "sheetSize",
        K::AnimatedPng => "animatedPng",
        K::StagingUnknown => "stagingUnknown",
        K::Exists => "exists",
        K::Builtin => "builtin",
        K::NotFound => "notFound",
        K::Tampered => "tampered",
        K::GalleryUnreachable => "galleryUnreachable",
        K::GalleryInvalid => "galleryInvalid",
        K::GalleryMismatch => "galleryMismatch",
        K::Io => "io",
    };
    let all = [K::TooLarge, K::TooManyEntries, K::BadArchive, K::BadPath, K::FileNotAllowed, K::Symlink, K::Encrypted, K::UnsupportedMethod, K::Duplicate, K::SizeMismatch, K::CompressionRatio, K::ManifestMissing, K::ManifestInvalid, K::LicenceMissing, K::LicenceNotAllowed, K::StateMissing, K::SheetMissing, K::SheetUnused, K::BadPng, K::PngTooLarge, K::SheetSize, K::AnimatedPng, K::StagingUnknown, K::Exists, K::Builtin, K::NotFound, K::Tampered, K::GalleryUnreachable, K::GalleryInvalid, K::GalleryMismatch, K::Io];
    assert_eq!(fixture.len(), all.len(), "ipc-skin-errors.json lists every kind");
    for k in &all {
        let expected = fixture.get(name(k)).unwrap_or_else(|| panic!("{} missing from ipc-skin-errors.json", name(k)));
        let wire = serde_json::to_value(SkinError::new(*k, None)).unwrap();
        assert_eq!(wire, json!({"kind": expected}), "kind {}", name(k));
        let wire = serde_json::to_value(SkinError::new(*k, Some("x.svg\u{202E}"))).unwrap();
        assert_eq!(wire, json!({"kind": expected, "detail": "x.svg"}), "kind {}", name(k));
    }
}

#[test]
fn event_name_and_payload_match_the_typescript_side() {
    use labnoteo_app_lib::vault::watcher::{Change, Kind, EVENT};
    let fixture: Value = serde_json::from_str(EVENTS).unwrap();
    let ev = &fixture["vaultChanged"];
    assert_eq!(ev["name"], EVENT);
    // Exhaustive on purpose: a new `Kind` stops compiling here.
    let _: fn(Kind) = |k| match k {
        Kind::Created | Kind::Modified | Kind::Removed => (),
    };
    let wire = |k: Kind| serde_json::to_value(Change { path: "a.md".into(), kind: k }).unwrap();
    let fields: std::collections::BTreeSet<&str> =
        ev["payload"]["fields"].as_object().unwrap().values().map(|v| v.as_str().unwrap()).collect();
    for (name, k) in [("created", Kind::Created), ("modified", Kind::Modified), ("removed", Kind::Removed)] {
        let payload = wire(k);
        let keys: std::collections::BTreeSet<&str> = payload.as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(keys, fields, "payload field names vs ipc-events.json");
        assert_eq!(payload[ev["payload"]["fields"]["path"].as_str().unwrap()], "a.md");
        assert_eq!(payload[ev["payload"]["fields"]["kind"].as_str().unwrap()], ev["payload"]["kinds"][name]);
    }
    assert_eq!(ev["payload"]["kinds"].as_object().unwrap().len(), 3);
}

#[test]
fn bfworkflow_notes_event_matches_the_typescript_side() {
    use labnoteo_app_lib::net::bfw::{NotesProgress, NOTES_EVENT};
    let fixture: Value = serde_json::from_str(EVENTS).unwrap();
    let ev = &fixture["bfwNotes"];
    assert_eq!(ev["name"], NOTES_EVENT);
    let payload = serde_json::to_value(NotesProgress { request_id: "r".into(), step: "init".into(), message: "m".into() }).unwrap();
    let keys: std::collections::BTreeSet<&str> = payload.as_object().unwrap().keys().map(String::as_str).collect();
    let fields: std::collections::BTreeSet<&str> =
        ev["payload"]["fields"].as_object().unwrap().values().map(|v| v.as_str().unwrap()).collect();
    assert_eq!(keys, fields, "payload field names vs ipc-events.json");
    assert_eq!(payload[ev["payload"]["fields"]["requestId"].as_str().unwrap()], "r");
    assert_eq!(payload[ev["payload"]["fields"]["step"].as_str().unwrap()], "init");
    assert_eq!(payload[ev["payload"]["fields"]["message"].as_str().unwrap()], "m");
}

#[test]
fn llm_frame_event_matches_the_typescript_side() {
    use labnoteo_app_lib::net::stream::{LlmFrame, FRAME_EVENT};
    let fixture: Value = serde_json::from_str(EVENTS).unwrap();
    let ev = &fixture["llmFrame"];
    assert_eq!(ev["name"], FRAME_EVENT);
    let payload = serde_json::to_value(LlmFrame { request_id: "r".into(), data: "d".into() }).unwrap();
    let keys: std::collections::BTreeSet<&str> = payload.as_object().unwrap().keys().map(String::as_str).collect();
    let fields: std::collections::BTreeSet<&str> =
        ev["payload"]["fields"].as_object().unwrap().values().map(|v| v.as_str().unwrap()).collect();
    assert_eq!(keys, fields, "payload field names vs ipc-events.json");
    assert_eq!(payload[ev["payload"]["fields"]["requestId"].as_str().unwrap()], "r");
    assert_eq!(payload[ev["payload"]["fields"]["data"].as_str().unwrap()], "d");
}

#[test]
fn github_progress_event_matches_the_typescript_side() {
    use labnoteo_app_lib::gitsync::upload::{GithubProgress, Stage, PROGRESS_EVENT};
    let fixture: Value = serde_json::from_str(EVENTS).unwrap();
    let ev = &fixture["githubProgress"];
    assert_eq!(ev["name"], PROGRESS_EVENT);
    let payload = serde_json::to_value(GithubProgress { request_id: "r".into(), stage: Stage::Creating, done: 1, total: 2 }).unwrap();
    let keys: std::collections::BTreeSet<&str> = payload.as_object().unwrap().keys().map(String::as_str).collect();
    let fields: std::collections::BTreeSet<&str> =
        ev["payload"]["fields"].as_object().unwrap().values().map(|v| v.as_str().unwrap()).collect();
    assert_eq!(keys, fields, "payload field names vs ipc-events.json");
    assert_eq!(payload[ev["payload"]["fields"]["requestId"].as_str().unwrap()], "r");
    assert_eq!(payload[ev["payload"]["fields"]["stage"].as_str().unwrap()], "creating");
    assert_eq!(payload[ev["payload"]["fields"]["done"].as_str().unwrap()], 1);
    assert_eq!(payload[ev["payload"]["fields"]["total"].as_str().unwrap()], 2);
}

#[test]
fn scan_folder_changed_event_matches_the_typescript_side() {
    use labnoteo_app_lib::scan::{folder_changed_payload, FOLDER_EVENT};
    let fixture: Value = serde_json::from_str(EVENTS).unwrap();
    let ev = &fixture["scanFolderChanged"];
    assert_eq!(ev["name"], FOLDER_EVENT);
    let payload = folder_changed_payload();
    let keys: std::collections::BTreeSet<&str> = payload.as_object().unwrap().keys().map(String::as_str).collect();
    let fields: std::collections::BTreeSet<&str> =
        ev["payload"]["fields"].as_object().unwrap().values().map(|v| v.as_str().unwrap()).collect();
    assert_eq!(keys, fields, "payload field names vs ipc-events.json");
}

#[test]
fn mcp_events_match_the_typescript_side() {
    use labnoteo_app_lib::mcp::bridge::{CallEvent, CancelEvent, CALL_EVENT, CANCEL_EVENT};
    let fixture: Value = serde_json::from_str(EVENTS).unwrap();
    let fields_of = |ev: &Value| -> std::collections::BTreeSet<String> {
        ev["payload"]["fields"].as_object().unwrap().values().map(|v| v.as_str().unwrap().to_string()).collect()
    };
    let keys_of = |v: &Value| -> std::collections::BTreeSet<String> { v.as_object().unwrap().keys().cloned().collect() };

    let ev = &fixture["mcpCall"];
    assert_eq!(ev["name"], CALL_EVENT);
    let payload = serde_json::to_value(CallEvent { call_id: "c".into(), name: "n".into(), args: json!({"a": 1}), mutates: true }).unwrap();
    assert_eq!(keys_of(&payload), fields_of(ev), "payload field names vs ipc-events.json");
    assert_eq!(payload[ev["payload"]["fields"]["callId"].as_str().unwrap()], "c");
    assert_eq!(payload[ev["payload"]["fields"]["name"].as_str().unwrap()], "n");
    assert_eq!(payload[ev["payload"]["fields"]["args"].as_str().unwrap()], json!({"a": 1}));
    assert_eq!(payload[ev["payload"]["fields"]["mutates"].as_str().unwrap()], true);

    let ev = &fixture["mcpCancel"];
    assert_eq!(ev["name"], CANCEL_EVENT);
    let payload = serde_json::to_value(CancelEvent { call_id: "c".into() }).unwrap();
    assert_eq!(keys_of(&payload), fields_of(ev), "payload field names vs ipc-events.json");
    assert_eq!(payload[ev["payload"]["fields"]["callId"].as_str().unwrap()], "c");
}

/// The index is a cache. A vault whose index cannot open must still be watched:
/// the tree refresh and the editor's external-change check depend on the events.
#[test]
fn the_app_starter_watches_a_vault_whose_index_cannot_open() {
    use std::time::Duration;
    use tauri::{Listener, Manager};
    let dir = std::env::temp_dir().join(format!("labnoteo-starter-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("vault")).unwrap();
    let vault = std::fs::canonicalize(dir.join("vault")).unwrap();
    std::fs::write(vault.join("a.md"), "one").unwrap();
    // The app data dir is a file, so no index database can be created in it.
    let not_a_dir = dir.join("data");
    std::fs::write(&not_a_dir, "x").unwrap();
    let app = tauri::test::mock_app();
    app.manage(IndexState::new(not_a_dir));
    assert!(app.state::<IndexState>().get(&vault).is_err(), "the premise: this index cannot open");
    let (tx, rx) = std::sync::mpsc::channel();
    let name = serde_json::from_str::<Value>(EVENTS).unwrap()["vaultChanged"]["name"].as_str().unwrap().to_string();
    app.listen(name, move |ev| drop(tx.send(ev.payload().to_owned())));
    let start = labnoteo_app_lib::vault::watcher::app_starter(app.handle().clone());
    let _watcher = start(&vault).expect("a watcher even though the index would not open");
    std::thread::sleep(Duration::from_millis(100));
    std::fs::write(vault.join("a.md"), "two").unwrap();
    let payload = rx.recv_timeout(Duration::from_secs(3)).expect("the window is still told");
    assert_eq!(serde_json::from_str::<Value>(&payload).unwrap(), json!({"path": "a.md", "kind": "modified"}));
    drop(_watcher);
    let _ = std::fs::remove_dir_all(&dir);
}
