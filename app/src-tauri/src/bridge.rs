//! labnoteO Desktop hands its users over to Biofoundry Workbench (from 0.2.8 on).
//!
//! The updater reads Workbench's `latest.json` and checks it against Workbench's public key
//! (`tauri.conf.json`). Workbench's versions are lower than labnoteO's, so the default "newer only" rule
//! would never offer it: `offer` accepts any other version instead, until Workbench has run on this PC
//! (its local data folder exists). Workbench then imports labnoteO's settings, data and keys on its first
//! start (Workbench's `legacy_import.rs`); browser-storage settings travel in `ui-handoff.json`, written
//! here by `ui_handoff_write`.

use std::collections::HashMap;
use std::path::Path;

use crate::vault::SettingsFile;

/// Workbench's app identifier (its folder names), for the installed app and for the test build.
pub const WORKBENCH_ID: &str = "kr.sblab.biofoundry-workbench";
pub const WORKBENCH_TEST_ID: &str = "kr.sblab.biofoundry-workbench.test";
/// Written next to `settings.json`; Workbench copies it on its first start.
pub const UI_HANDOFF: &str = "ui-handoff.json";

/// Whether an update to `remote` should be offered while running `current`.
pub fn offer(current: &str, remote: &str, workbench_ran: bool) -> bool {
    !workbench_ran && remote != current
}

/// The Workbench identifier that matches this build (`kr.sblab.labnoteo.test` looks for the test Workbench).
pub fn workbench_id_for(own_identifier: &str) -> &'static str {
    if own_identifier.ends_with(".test") {
        WORKBENCH_TEST_ID
    } else {
        WORKBENCH_ID
    }
}

/// True once Workbench has run on this PC for this Windows user (`%LOCALAPPDATA%\<id>` exists).
pub fn workbench_ran(local_app_data: Option<&Path>, workbench_id: &str) -> bool {
    local_app_data.is_some_and(|d| d.join(workbench_id).is_dir())
}

/// The browser-storage keys handed over (exact keys, then prefixes); Workbench accepts the same list.
const UI_KEYS: &[&str] = &["labnoteo.theme", "labnoteo.lang", "labnoteo-editor-mode"];
const UI_PREFIXES: &[&str] = &["labnoteo.recent.", "labnoteo-sidebar-tab:"];
const UI_MAX_ENTRIES: usize = 256;
const UI_MAX_KEY: usize = 2048;
const UI_MAX_VALUE: usize = 64 * 1024;

/// The entries of `entries` that may be handed over, sorted by key.
pub fn handoff_entries(entries: HashMap<String, String>) -> std::collections::BTreeMap<String, String> {
    entries
        .into_iter()
        .filter(|(k, v)| {
            k.len() <= UI_MAX_KEY
                && v.len() <= UI_MAX_VALUE
                && (UI_KEYS.contains(&k.as_str()) || UI_PREFIXES.iter().any(|p| k.starts_with(p) && k.len() > p.len()))
        })
        .take(UI_MAX_ENTRIES)
        .collect()
}

/// Writes this PC's theme, language, editor mode and recent files (browser storage, which only this app
/// can read) to `ui-handoff.json` beside `settings.json`, for Workbench to take over. Replaces the last one.
#[tauri::command]
pub fn ui_handoff_write(settings: tauri::State<'_, SettingsFile>, entries: HashMap<String, String>) -> Result<(), String> {
    let Some(dir) = settings.0.parent() else { return Ok(()) };
    let body = serde_json::json!({ "version": 1, "entries": handoff_entries(entries) });
    let _ = std::fs::create_dir_all(dir);
    crate::vault::fs::write_atomic(&dir.join(UI_HANDOFF), &body.to_string()).map_err(|_| "cannot save ui-handoff.json".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offers_workbenchs_lower_version_until_workbench_ran() {
        assert!(offer("0.2.8", "0.2.1", false));
        assert!(offer("0.2.8", "0.3.0", false));
        assert!(!offer("0.2.8", "0.2.8", false));
        assert!(!offer("0.2.8", "0.2.1", true));
    }

    #[test]
    fn the_test_build_looks_for_the_test_workbench() {
        assert_eq!(workbench_id_for("kr.sblab.labnoteo"), WORKBENCH_ID);
        assert_eq!(workbench_id_for("kr.sblab.labnoteo.test"), WORKBENCH_TEST_ID);
    }

    #[test]
    fn workbench_ran_means_its_local_folder_exists() {
        let root = std::env::temp_dir().join(format!("labnoteo-bridge-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        assert!(!workbench_ran(Some(&root), WORKBENCH_ID));
        assert!(!workbench_ran(None, WORKBENCH_ID));
        std::fs::create_dir_all(root.join(WORKBENCH_ID)).unwrap();
        assert!(workbench_ran(Some(&root), WORKBENCH_ID));
        assert!(!workbench_ran(Some(&root), WORKBENCH_TEST_ID));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn hands_over_only_known_browser_storage_keys() {
        let got = handoff_entries(HashMap::from([
            ("labnoteo.theme".to_string(), "dark".to_string()),
            ("labnoteo.lang".to_string(), "en".to_string()),
            ("labnoteo-editor-mode".to_string(), "source".to_string()),
            ("labnoteo.recent.C:/v".to_string(), "[]".to_string()),
            ("labnoteo-sidebar-tab:C:/v".to_string(), "files".to_string()),
            ("labnoteo.update.toasted".to_string(), "0.2.7".to_string()),
            ("labnoteo.ui.layout".to_string(), "{}".to_string()),
            ("labnoteo.recent.".to_string(), "x".to_string()),
            ("labnoteo.theme".to_string() + "x", "x".to_string()),
        ]));
        assert_eq!(
            got.keys().cloned().collect::<Vec<_>>(),
            ["labnoteo-editor-mode", "labnoteo-sidebar-tab:C:/v", "labnoteo.lang", "labnoteo.recent.C:/v", "labnoteo.theme"]
        );
        assert!(handoff_entries(HashMap::from([("labnoteo.theme".to_string(), "x".repeat(UI_MAX_VALUE + 1))])).is_empty());
    }
}
