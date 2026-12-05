//! Session persistence for Anarc spaces and tabs.

use crate::engine::DownloadRecord;
use crate::model::Space;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Keep the Downloads page bounded; the same cap applies to live records.
pub const MAX_DOWNLOAD_RECORDS: usize = 128;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppState {
    pub spaces: Vec<Space>,
    pub active_space: String,
    #[serde(default = "default_sidebar_width")]
    pub sidebar_width: f32,
    #[serde(default)]
    pub sidebar_collapsed: bool,
}

fn default_sidebar_width() -> f32 {
    240.0 * crate::ui::visual::UI_SCALE
}

pub fn spaces_path() -> PathBuf {
    crate::paths::config_dir().join("spaces.json")
}

pub fn spaces_mtime() -> Option<std::time::SystemTime> {
    let path = spaces_path();
    fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Downloads survive a restart so completed downloads still appear on the page.
pub fn downloads_path() -> PathBuf {
    crate::paths::config_dir().join("downloads.json")
}

pub fn load_downloads() -> Vec<DownloadRecord> {
    let path = downloads_path();
    let Ok(data) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    match serde_json::from_str::<Vec<DownloadRecord>>(&data) {
        Ok(mut records) => {
            if records.len() > MAX_DOWNLOAD_RECORDS {
                records.drain(..records.len() - MAX_DOWNLOAD_RECORDS);
            }
            records
        }
        Err(error) => {
            eprintln!(
                "[Persistence] Failed to parse {}: {}",
                path.display(),
                error
            );
            Vec::new()
        }
    }
}

fn trim_downloads(records: &[DownloadRecord]) -> &[DownloadRecord] {
    if records.len() > MAX_DOWNLOAD_RECORDS {
        &records[records.len() - MAX_DOWNLOAD_RECORDS..]
    } else {
        records
    }
}

pub fn save_downloads(records: &[DownloadRecord]) {
    let path = downloads_path();
    if let Some(parent) = path.parent()
        && fs::create_dir_all(parent).is_err()
    {
        return;
    }
    let Ok(json) = serde_json::to_string_pretty(trim_downloads(records)) else {
        return;
    };
    let tmp = path.with_extension("tmp");
    if fs::write(&tmp, json).is_ok() {
        let _ = fs::rename(tmp, path);
    }
}

pub fn load_state() -> Option<AppState> {
    load_state_from(&spaces_path())
}

fn read_state(path: &Path) -> std::io::Result<(AppState, Vec<u8>)> {
    let bytes = fs::read(path)?;
    let state = serde_json::from_slice(&bytes).map_err(std::io::Error::other)?;
    Ok((state, bytes))
}

fn load_state_from(path: &Path) -> Option<AppState> {
    match read_state(path) {
        Ok((state, _)) => Some(state),
        Err(error) => match read_state(&path.with_extension("json.previous")) {
            Ok((state, _)) => Some(state),
            Err(_) => {
                if error.kind() != std::io::ErrorKind::NotFound {
                    eprintln!("[Persistence] Failed to load {}: {error}", path.display());
                }
                None
            }
        },
    }
}

fn write_snapshot(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;

    let parent = path.parent().expect("session file has a parent directory");
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(())
}

fn save_state_to(path: &Path, state: &AppState) -> std::io::Result<()> {
    let parent = path.parent().expect("session file has a parent directory");
    fs::create_dir_all(parent)?;
    let backup = path.with_extension("json.previous");
    match read_state(path) {
        Ok((_, bytes)) => write_snapshot(&backup, &bytes)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        // Preserve an unreadable primary if there is no validated recovery copy.
        Err(error) if read_state(&backup).is_err() => return Err(error),
        Err(_) => {}
    }
    let bytes = serde_json::to_vec_pretty(state).map_err(std::io::Error::other)?;
    write_snapshot(path, &bytes)
}

/// Incognito tabs live only for the current session. Strip them (and any split
/// rows referring to them) from the on-disk snapshot so neither their URLs nor
/// their presence survives a restart.
fn without_incognito_tabs(space: &Space) -> Space {
    if !space.tabs.iter().any(|tab| tab.incognito) {
        return space.clone();
    }
    let mut cleaned = space.clone();
    cleaned.tabs.retain(|tab| !tab.incognito);
    if cleaned
        .active
        .as_deref()
        .is_some_and(|id| space.tabs.iter().any(|tab| tab.incognito && tab.id == id))
    {
        cleaned.active = cleaned.tabs.last().map(|tab| tab.id.clone());
    }
    if let Some(split) = cleaned.split.as_mut() {
        let removed = |id: &str| space.tabs.iter().any(|tab| tab.incognito && tab.id == id);
        if removed(&split.first)
            || removed(&split.second)
            || split.third.as_deref().is_some_and(removed)
            || split.fourth.as_deref().is_some_and(removed)
        {
            cleaned.split = None;
        }
    }
    cleaned
}

pub fn save_state(
    spaces: &[Space],
    active_space: &str,
    sidebar_width: f32,
    sidebar_collapsed: bool,
) {
    let path = spaces_path();
    let persisted_spaces: Vec<Space> = spaces
        .iter()
        .filter(|s| !s.is_agent_space())
        .map(without_incognito_tabs)
        .collect();
    let persisted_active = if persisted_spaces.iter().any(|s| s.id == active_space) {
        active_space.to_string()
    } else {
        persisted_spaces
            .first()
            .map(|s| s.id.clone())
            .unwrap_or_else(|| "personal".to_string())
    };
    let state = AppState {
        spaces: persisted_spaces,
        active_space: persisted_active,
        sidebar_width,
        sidebar_collapsed,
    };
    if let Err(error) = save_state_to(&path, &state) {
        eprintln!("[Persistence] Failed to save {}: {error}", path.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_corrupted_primary_recovers_the_previous_space_and_profile_id() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("spaces.json");
        let mut state = AppState {
            spaces: vec![Space::new("site-profile", "Work", "star", 0x0000ff)],
            active_space: "site-profile".into(),
            sidebar_width: 240.0,
            sidebar_collapsed: false,
        };
        save_state_to(&path, &state).unwrap();
        state.spaces[0].name = "Renamed".into();
        save_state_to(&path, &state).unwrap();
        assert_eq!(load_state_from(&path).unwrap().spaces[0].name, "Renamed");

        fs::write(&path, b"{").unwrap();
        let recovered = load_state_from(&path).unwrap();
        assert_eq!(recovered.active_space, "site-profile");
        assert_eq!(recovered.spaces[0].name, "Work");
        save_state_to(&path, &recovered).unwrap();
        assert_eq!(read_state(&path).unwrap().0.spaces[0].id, "site-profile");
    }

    #[test]
    fn a_corrupted_primary_without_a_backup_is_preserved() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("spaces.json");
        fs::write(&path, b"{").unwrap();
        let state = AppState {
            spaces: Vec::new(),
            active_space: "personal".into(),
            sidebar_width: 240.0,
            sidebar_collapsed: false,
        };
        assert!(save_state_to(&path, &state).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"{");
    }

    #[test]
    fn incognito_tabs_are_stripped_from_the_saved_snapshot() {
        let mut space = Space::new("personal", "Personal", "star", 0x0000ff);
        let normal = crate::model::Tab::new("tab-1", "Normal", "https://example.com");
        let mut private = crate::model::Tab::new("tab-2", "Private", "https://secret.test");
        private.incognito = true;
        space.tabs.push(normal.clone());
        space.tabs.push(private);
        space.active = Some("tab-2".into());
        space.split = Some(crate::model::SplitPair::new("tab-1".into(), "tab-2".into()));

        let cleaned = without_incognito_tabs(&space);
        assert_eq!(
            cleaned
                .tabs
                .iter()
                .map(|tab| tab.id.as_str())
                .collect::<Vec<_>>(),
            vec![normal.id.as_str()]
        );
        assert_eq!(cleaned.active.as_deref(), Some("tab-1"));
        assert!(cleaned.split.is_none());
        assert_eq!(space.tabs.len(), 2);
    }

    #[test]
    fn download_record_serde_round_trip() {
        let record = DownloadRecord {
            id: 42,
            url: "https://example.com/file.bin".into(),
            path: std::path::PathBuf::from("/home/rover/Downloads/file.bin"),
            received_bytes: 512,
            total_bytes: 1024,
            complete: false,
            canceled: false,
        };
        let json = serde_json::to_string(&record).unwrap();
        let decoded: DownloadRecord = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, record);
    }

    #[test]
    fn trimming_keeps_newest_downloads() {
        let records: Vec<DownloadRecord> = (0..MAX_DOWNLOAD_RECORDS + 5)
            .map(|id| DownloadRecord {
                id: id as u32,
                url: format!("https://example.com/{id}"),
                path: std::path::PathBuf::from(format!("/tmp/{id}")),
                received_bytes: 0,
                total_bytes: 0,
                complete: true,
                canceled: false,
            })
            .collect();
        let trimmed = trim_downloads(&records);
        assert_eq!(trimmed.len(), MAX_DOWNLOAD_RECORDS);
        assert_eq!(trimmed.first().unwrap().id, 5);
        assert_eq!(trimmed.last().unwrap().id, MAX_DOWNLOAD_RECORDS as u32 + 4);
    }

    #[test]
    fn app_state_sidebar_preferences_round_trip() {
        let state = AppState {
            spaces: Vec::new(),
            active_space: "personal".into(),
            sidebar_width: 271.5,
            sidebar_collapsed: true,
        };
        let encoded = serde_json::to_string(&state).unwrap();
        let decoded: AppState = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded.sidebar_width, 271.5);
        assert!(decoded.sidebar_collapsed);
    }

    #[test]
    fn agent_space_is_marked_ephemeral() {
        let mut agent = Space::new(crate::model::AGENT_SPACE_ID, "Agent", "cpu", 0x9aa6ff);
        agent.is_agent = true;
        assert!(agent.is_agent_space());
        let personal = Space::new("personal", "Personal", "compass", 0x9aa6ff);
        assert!(!personal.is_agent_space());
    }
}
