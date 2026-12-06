use std::fs;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use serde::{Deserialize, Serialize};
use tauri::{path::BaseDirectory, AppHandle, Manager};

use crate::error::AppResult;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Lichess,
    Chesscom,
}

impl Platform {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lichess => "lichess",
            Self::Chesscom => "chesscom",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub active_platform: Option<Platform>,
    pub active_username: Option<String>,
    pub onboarding_completed: bool,
    pub engine_depth: u32,
    pub limit_strength: bool,
    pub uci_elo: u32,
    pub custom_stockfish_path: Option<String>,
    pub allow_system_stockfish: bool,
    pub style_influence: f64,
    pub max_centipawn_loss: i32,
    pub max_games_to_download: usize,
    pub include_computer_games_in_training: bool,
    pub include_imported_games_in_training: bool,
    pub deterministic_custom_play: bool,
    pub board_theme: String,
    pub piece_set: String,
    pub show_coordinates: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            active_platform: None,
            active_username: None,
            onboarding_completed: false,
            engine_depth: 12,
            limit_strength: false,
            uci_elo: 1500,
            custom_stockfish_path: None,
            allow_system_stockfish: false,
            style_influence: 0.75,
            max_centipawn_loss: 120,
            max_games_to_download: 3000,
            include_computer_games_in_training: false,
            include_imported_games_in_training: false,
            deterministic_custom_play: false,
            board_theme: "brown".to_string(),
            piece_set: "cburnett".to_string(),
            show_coordinates: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoragePaths {
    pub app_data_dir: PathBuf,
    pub app_config_dir: PathBuf,
    pub settings_path: PathBuf,
    pub db_path: PathBuf,
    pub pgns_dir: PathBuf,
    pub models_dir: PathBuf,
    pub data_stockfish_dir: PathBuf,
    pub data_puzzle_dir: PathBuf,
    pub puzzles_unpacked_dir: PathBuf,
    pub workspace_puzzle_dir: PathBuf,
    pub resource_eco_dir: PathBuf,
    pub notice_path: PathBuf,
}

impl StoragePaths {
    pub fn from_app(app: &AppHandle) -> AppResult<Self> {
        let app_data_dir = app.path().app_data_dir()?;
        let app_config_dir = app.path().app_config_dir()?;

        let resource_eco_dir = resolve_eco_dir(app);
        let notice_path = resolve_notice_path(app);

        Self::from_base_dirs(app_data_dir, app_config_dir, resource_eco_dir, notice_path)
    }

    pub fn from_base_dirs(
        app_data_dir: PathBuf,
        app_config_dir: PathBuf,
        resource_eco_dir: PathBuf,
        notice_path: PathBuf,
    ) -> AppResult<Self> {
        let pgns_dir = app_data_dir.join("pgns");
        let models_dir = app_data_dir.join("models");
        let data_stockfish_dir = app_data_dir.join("stockfish");
        let data_puzzle_dir = app_data_dir.join("PuzzleDatabase");
        let puzzles_unpacked_dir = app_data_dir.join("puzzles_unpacked");
        let workspace_puzzle_dir = resolve_workspace_puzzle_dir(&data_puzzle_dir);
        let db_path = app_data_dir.join("stockfish_learner.db");
        let settings_path = app_config_dir.join("settings.json");

        fs::create_dir_all(&app_data_dir)?;
        fs::create_dir_all(&app_config_dir)?;
        fs::create_dir_all(&pgns_dir)?;
        fs::create_dir_all(&models_dir)?;
        fs::create_dir_all(&data_stockfish_dir)?;
        fs::create_dir_all(&data_puzzle_dir)?;
        fs::create_dir_all(&puzzles_unpacked_dir)?;

        Ok(Self {
            app_data_dir,
            app_config_dir,
            settings_path,
            db_path,
            pgns_dir,
            models_dir,
            data_stockfish_dir,
            data_puzzle_dir,
            puzzles_unpacked_dir,
            workspace_puzzle_dir,
            resource_eco_dir,
            notice_path,
        })
    }
}

fn resolve_workspace_puzzle_dir(fallback: &Path) -> PathBuf {
    if let Ok(cwd) = std::env::current_dir() {
        let p = cwd.join("PuzzleDatabase");
        if p.is_dir() {
            return p;
        }
        if let Some(parent) = cwd.parent() {
            let pp = parent.join("PuzzleDatabase");
            if pp.is_dir() {
                return pp;
            }
        }
    }
    if let Some(mp) = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(|p| p.join("PuzzleDatabase"))
    {
        if mp.is_dir() {
            return mp;
        }
    }
    fallback.to_path_buf()
}

fn resolve_eco_dir(app: &AppHandle) -> PathBuf {
    if let Ok(resolved) = app.path().resolve("resources/eco", BaseDirectory::Resource) {
        if resolved.join("ecoA.json").exists() {
            return resolved;
        }
    }
    let dev_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources")
        .join("eco");
    if dev_path.join("ecoA.json").exists() {
        return dev_path;
    }
    PathBuf::from("resources/eco")
}

fn resolve_notice_path(app: &AppHandle) -> PathBuf {
    if let Ok(resolved) = app
        .path()
        .resolve("resources/NOTICE", BaseDirectory::Resource)
    {
        if resolved.exists() {
            return resolved;
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources")
        .join("NOTICE")
}

pub struct SettingsStore {
    path: PathBuf,
    inner: RwLock<AppSettings>,
}

impl SettingsStore {
    pub fn load_or_create(path: impl AsRef<Path>) -> AppResult<Self> {
        let path = path.as_ref().to_path_buf();
        let settings = if path.exists() {
            let raw = fs::read_to_string(&path)?;
            serde_json::from_str::<AppSettings>(&raw).unwrap_or_default()
        } else {
            let defaults = AppSettings::default();
            write_atomic(&path, &defaults)?;
            defaults
        };
        Ok(Self {
            path,
            inner: RwLock::new(settings),
        })
    }

    pub fn get(&self) -> AppSettings {
        self.inner.read().expect("settings lock poisoned").clone()
    }

    pub fn update<F>(&self, mut f: F) -> AppResult<AppSettings>
    where
        F: FnMut(&mut AppSettings),
    {
        let mut guard = self.inner.write().expect("settings lock poisoned");
        let mut next = guard.clone();
        f(&mut next);
        next.engine_depth = next.engine_depth.clamp(1, 99);
        next.style_influence = next.style_influence.clamp(0.0, 1.0);
        next.max_centipawn_loss = next.max_centipawn_loss.clamp(0, 2000);
        next.max_games_to_download = next.max_games_to_download.clamp(20, 10000);
        write_atomic(&self.path, &next)?;
        *guard = next.clone();
        Ok(next)
    }

    pub fn replace(&self, mut next: AppSettings) -> AppResult<AppSettings> {
        next.engine_depth = next.engine_depth.clamp(1, 99);
        next.style_influence = next.style_influence.clamp(0.0, 1.0);
        next.max_centipawn_loss = next.max_centipawn_loss.clamp(0, 2000);
        next.max_games_to_download = next.max_games_to_download.clamp(20, 10000);
        let mut guard = self.inner.write().expect("settings lock poisoned");
        write_atomic(&self.path, &next)?;
        *guard = next.clone();
        Ok(next)
    }
}

fn write_atomic(path: &Path, settings: &AppSettings) -> AppResult<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    let json = serde_json::to_string_pretty(settings)?;
    fs::write(&tmp, json)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_roundtrip_and_clamping() {
        let dir = std::env::temp_dir().join(format!(
            "sf_learner_cfg_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("settings.json");
        let store = SettingsStore::load_or_create(&path).unwrap();
        assert_eq!(store.get().engine_depth, 12);

        let updated = store
            .update(|s| {
                s.engine_depth = 0;
                s.style_influence = 1.8;
                s.active_platform = Some(Platform::Lichess);
                s.active_username = Some("DrNykterstein".into());
            })
            .unwrap();
        assert_eq!(updated.engine_depth, 1);
        assert_eq!(updated.style_influence, 1.0);

        let reloaded = SettingsStore::load_or_create(&path).unwrap();
        assert_eq!(
            reloaded.get().active_username.as_deref(),
            Some("DrNykterstein")
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
