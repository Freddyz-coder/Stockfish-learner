pub mod config;
pub mod db;
pub mod eco;
pub mod engine;
pub mod error;
pub mod ingest;
pub mod ml;
pub mod play;
pub mod profile;
pub mod puzzles;

use std::collections::HashMap;
use std::fs;
use std::sync::{Arc, RwLock};

use serde::{Deserialize, Serialize};
use tauri::{Emitter, Manager, State};

use crate::config::{AppSettings, Platform, SettingsStore, StoragePaths};
use crate::db::{
    Database, GameCountsSummary, LocalGameRecord, ProfileRecord, PuzzleDatabaseStats,
    ReliabilityTier, SplitGroup, StoredGameRow, TrainedModelRecord,
};
use crate::eco::EcoBook;
use crate::engine::{EngineManager, EngineStatus};
use crate::error::{AppError, AppResult};
use crate::ingest::{
    check_account, download_and_ingest_games, parse_and_build_game_row, AccountCheckResult,
    DownloadProgressEvent,
};
use crate::ml::{train_behavioral_model_from_games, BehavioralArtifact, ValidationReport};
use crate::play::{
    build_board_state, choose_custom_stockfish_move, resolve_user_move, BoardStatePayload,
    CustomMoveDecision,
};
use crate::profile::{
    build_player_profile, run_selective_engine_calibration, PlayerProfileSummary,
};
use crate::puzzles::{
    build_puzzle_session, import_single_path, scan_and_import_puzzle_directories,
    submit_puzzle_move, PuzzleFileSkip, PuzzleImportReport, PuzzleMoveAttemptResponse,
    PuzzleSessionState,
};

pub struct AppState {
    pub paths: StoragePaths,
    pub settings: SettingsStore,
    pub db: Database,
    pub eco: Arc<EcoBook>,
    pub engine: EngineManager,
    pub model_cache: RwLock<HashMap<i64, Arc<BehavioralArtifact>>>,
    pub notice_text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BootstrapPayload {
    pub settings: AppSettings,
    pub paths: StoragePaths,
    pub active_profile: Option<ProfileRecord>,
    pub game_counts: Option<GameCountsSummary>,
    pub active_model: Option<TrainedModelRecord>,
    pub eco_entries_count: usize,
    pub notice_text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncTrainResponse {
    pub profile: ProfileRecord,
    pub game_counts: GameCountsSummary,
    pub profile_summary: PlayerProfileSummary,
    pub trained_model: Option<TrainedModelRecord>,
    pub validation_report: Option<ValidationReport>,
    pub ingested_new: usize,
    pub duplicates_skipped: usize,
    pub training_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileDashboardPayload {
    pub profile: ProfileRecord,
    pub game_counts: GameCountsSummary,
    pub profile_summary: PlayerProfileSummary,
    pub active_model: Option<TrainedModelRecord>,
    pub validation_report: Option<ValidationReport>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineMoveResponse {
    pub board_state: BoardStatePayload,
    pub chosen_uci: String,
    pub depth: u32,
    pub score_cp: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomMoveResponse {
    pub board_state: BoardStatePayload,
    pub decision: CustomMoveDecision,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalibrationResponse {
    pub mean_acpl: f64,
    pub blunders: usize,
    pub positions_evaluated: usize,
}

#[tauri::command]
async fn get_bootstrap_state(state: State<'_, AppState>) -> AppResult<BootstrapPayload> {
    let settings = state.settings.get();
    let active_profile = match (settings.active_platform, settings.active_username.as_deref()) {
        (Some(plat), Some(user)) => state.db.get_profile(plat, user)?,
        _ => None,
    };
    let (game_counts, active_model) = if let Some(ref prof) = active_profile {
        (
            Some(state.db.game_counts_summary(prof.id)?),
            state.db.get_active_model(prof.id)?,
        )
    } else {
        (None, None)
    };

    Ok(BootstrapPayload {
        settings,
        paths: state.paths.clone(),
        active_profile,
        game_counts,
        active_model,
        eco_entries_count: state.eco.entry_count(),
        notice_text: state.notice_text.clone(),
    })
}

#[tauri::command]
async fn save_settings(
    state: State<'_, AppState>,
    settings: AppSettings,
) -> AppResult<AppSettings> {
    state.settings.replace(settings)
}

#[tauri::command]
async fn get_engine_status(state: State<'_, AppState>) -> AppResult<EngineStatus> {
    let cfg = state.settings.get();
    Ok(state
        .engine
        .probe_status(
            cfg.custom_stockfish_path.as_deref(),
            cfg.allow_system_stockfish,
            &state.paths.data_stockfish_dir,
        )
        .await)
}

#[tauri::command]
async fn restart_engine(state: State<'_, AppState>) -> AppResult<EngineStatus> {
    let cfg = state.settings.get();
    state
        .engine
        .force_restart(
            cfg.custom_stockfish_path.as_deref(),
            cfg.allow_system_stockfish,
            &state.paths.data_stockfish_dir,
        )
        .await
}

#[tauri::command]
async fn stop_engine_search(state: State<'_, AppState>) -> AppResult<()> {
    state.engine.stop_search().await
}

#[tauri::command]
async fn check_platform_account(
    platform: Platform,
    username: String,
) -> AppResult<AccountCheckResult> {
    check_account(platform, &username).await
}

#[tauri::command]
async fn start_sync_and_train(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    platform: Platform,
    username: String,
    set_as_active: bool,
) -> AppResult<SyncTrainResponse> {
    let account = check_account(platform, &username).await?;
    if !account.exists {
        return Err(AppError::NotFound(
            account.message.unwrap_or_else(|| "No account found".into()),
        ));
    }

    let profile = state.db.upsert_profile(
        platform,
        &account.username,
        account.official_game_count,
        account.computer_game_count,
        account.imported_game_count,
    )?;

    if set_as_active {
        state.settings.update(|s| {
            s.active_platform = Some(platform);
            s.active_username = Some(account.username.clone());
            s.onboarding_completed = true;
        })?;
    }

    let tier = ReliabilityTier::from_official_games(account.official_game_count);
    let cfg = state.settings.get();
    let max_games = cfg.max_games_to_download;

    let _ = app.emit(
        "sync-progress",
        DownloadProgressEvent {
            platform,
            username: account.username.clone(),
            stage: "downloading".into(),
            downloaded_games: 0,
            target_games: max_games.min(account.official_game_count.max(1)),
            official_game_count: account.official_game_count,
            tier: tier.as_str().into(),
            message: format!("Fetching games for {}...", account.username),
        },
    );

    let app_clone = app.clone();
    let uname_clone = account.username.clone();
    let tier_str = tier.as_str().to_string();
    let official_cnt = account.official_game_count;

    let downloaded = download_and_ingest_games(
        platform,
        &account.username,
        profile.id,
        max_games,
        state.eco.clone(),
        move |done, target, msg| {
            let _ = app_clone.emit(
                "sync-progress",
                DownloadProgressEvent {
                    platform,
                    username: uname_clone.clone(),
                    stage: "downloading".into(),
                    downloaded_games: done,
                    target_games: target.min(official_cnt.max(1)),
                    official_game_count: official_cnt,
                    tier: tier_str.clone(),
                    message: msg.to_string(),
                },
            );
        },
    )
    .await?;

    let (inserted, duplicates) = state.db.insert_games_batch(&downloaded)?;

    let _ = app.emit(
        "sync-progress",
        DownloadProgressEvent {
            platform,
            username: account.username.clone(),
            stage: "training".into(),
            downloaded_games: downloaded.len(),
            target_games: downloaded.len().max(1),
            official_game_count: account.official_game_count,
            tier: tier.as_str().into(),
            message: "Building behavioral profile and training Listwise GBDT model...".into(),
        },
    );

    let (game_counts, profile_summary, trained_model, validation_report, training_error) =
        rebuild_profile_and_model(&state, &profile, &cfg)?;

    let _ = app.emit(
        "sync-progress",
        DownloadProgressEvent {
            platform,
            username: account.username.clone(),
            stage: "complete".into(),
            downloaded_games: downloaded.len(),
            target_games: downloaded.len().max(1),
            official_game_count: account.official_game_count,
            tier: tier.as_str().into(),
            message: "Profile and behavioral model ready.".into(),
        },
    );

    Ok(SyncTrainResponse {
        profile,
        game_counts,
        profile_summary,
        trained_model,
        validation_report,
        ingested_new: inserted,
        duplicates_skipped: duplicates,
        training_error,
    })
}

#[tauri::command]
async fn retrain_profile_model(
    state: State<'_, AppState>,
    profile_id: i64,
) -> AppResult<ProfileDashboardPayload> {
    let profiles = state.db.list_profiles()?;
    let profile = profiles
        .into_iter()
        .find(|p| p.id == profile_id)
        .ok_or_else(|| AppError::NotFound("Profile not found".into()))?;
    let cfg = state.settings.get();
    let (game_counts, profile_summary, active_model, validation_report, train_err) =
        rebuild_profile_and_model(&state, &profile, &cfg)?;
    if let Some(err) = train_err {
        if active_model.is_none() {
            return Err(AppError::Validation(err));
        }
    }
    Ok(ProfileDashboardPayload {
        profile,
        game_counts,
        profile_summary,
        active_model,
        validation_report,
    })
}

#[tauri::command]
async fn get_profile_dashboard(
    state: State<'_, AppState>,
    profile_id: i64,
) -> AppResult<ProfileDashboardPayload> {
    let profiles = state.db.list_profiles()?;
    let profile = profiles
        .into_iter()
        .find(|p| p.id == profile_id)
        .ok_or_else(|| AppError::NotFound("Profile not found".into()))?;
    let cfg = state.settings.get();
    let mut games = state.db.load_games_for_profile(
        profile.id,
        cfg.include_computer_games_in_training,
        cfg.include_imported_games_in_training,
    )?;
    backfill_missing_game_ecos(&state, profile.id, &mut games)?;
    backfill_missing_game_ecos(&state, profile.id, &mut games)?;
    let game_counts = state.db.game_counts_summary(profile.id)?;
    let (profile_summary, _) = build_player_profile(&games);
    let active_model = state.db.get_active_model(profile.id)?;
    let validation_report = active_model
        .as_ref()
        .and_then(|m| serde_json::from_str::<ValidationReport>(&m.metrics_json).ok());

    Ok(ProfileDashboardPayload {
        profile,
        game_counts,
        profile_summary,
        active_model,
        validation_report,
    })
}

#[tauri::command]
async fn list_profiles(state: State<'_, AppState>) -> AppResult<Vec<ProfileRecord>> {
    state.db.list_profiles()
}

#[tauri::command]
async fn run_engine_calibration(
    state: State<'_, AppState>,
    profile_id: i64,
    sample_size: Option<usize>,
) -> AppResult<CalibrationResponse> {
    let cfg = state.settings.get();
    let games = state.db.load_games_for_profile(
        profile_id,
        cfg.include_computer_games_in_training,
        cfg.include_imported_games_in_training,
    )?;
    let (mean_acpl, blunders, positions_evaluated) = run_selective_engine_calibration(
        &state.engine,
        cfg.custom_stockfish_path.as_deref(),
        cfg.allow_system_stockfish,
        &state.paths.data_stockfish_dir,
        &games,
        sample_size.unwrap_or(100).clamp(10, 500),
        10,
    )
    .await?;

    Ok(CalibrationResponse {
        mean_acpl,
        blunders,
        positions_evaluated,
    })
}

#[tauri::command]
async fn get_board_state(
    state: State<'_, AppState>,
    uci_moves: Vec<String>,
    resigned_by: Option<String>,
    timed_out_by: Option<String>,
) -> AppResult<BoardStatePayload> {
    build_board_state(
        &uci_moves,
        Some(&state.eco),
        resigned_by.as_deref(),
        timed_out_by.as_deref(),
    )
}

#[tauri::command]
async fn try_player_move(
    state: State<'_, AppState>,
    uci_moves: Vec<String>,
    orig: String,
    dest: String,
    promo: Option<String>,
) -> AppResult<BoardStatePayload> {
    let resolved_uci = resolve_user_move(&uci_moves, &orig, &dest, promo.as_deref())?;
    let mut next_moves = uci_moves;
    next_moves.push(resolved_uci);
    build_board_state(&next_moves, Some(&state.eco), None, None)
}

#[tauri::command]
async fn engine_play_move(
    state: State<'_, AppState>,
    uci_moves: Vec<String>,
) -> AppResult<EngineMoveResponse> {
    let current = build_board_state(&uci_moves, Some(&state.eco), None, None)?;
    if current.is_game_over {
        return Err(AppError::Chess("Game is already over".into()));
    }
    let cfg = state.settings.get();
    let evals = state
        .engine
        .evaluate_position(
            cfg.custom_stockfish_path.as_deref(),
            cfg.allow_system_stockfish,
            &state.paths.data_stockfish_dir,
            &current.fen,
            cfg.engine_depth,
            1,
            None,
            cfg.limit_strength,
            cfg.uci_elo,
        )
        .await?;
    let best = evals
        .first()
        .ok_or_else(|| AppError::Engine("Engine returned no best move".into()))?;

    let mut next_moves = uci_moves;
    next_moves.push(best.uci.clone());
    let board_state = build_board_state(&next_moves, Some(&state.eco), None, None)?;
    Ok(EngineMoveResponse {
        board_state,
        chosen_uci: best.uci.clone(),
        depth: best.depth,
        score_cp: best.score_cp,
    })
}

#[tauri::command]
async fn custom_engine_play_move(
    state: State<'_, AppState>,
    uci_moves: Vec<String>,
    profile_id: i64,
) -> AppResult<CustomMoveResponse> {
    let current = build_board_state(&uci_moves, Some(&state.eco), None, None)?;
    if current.is_game_over {
        return Err(AppError::Chess("Game is already over".into()));
    }
    let cfg = state.settings.get();
    let artifact = load_or_cache_artifact(&state, profile_id)?;

    let decision = choose_custom_stockfish_move(
        &state.engine,
        cfg.custom_stockfish_path.as_deref(),
        cfg.allow_system_stockfish,
        &state.paths.data_stockfish_dir,
        &uci_moves,
        cfg.engine_depth,
        &artifact,
        Some(&state.eco),
        cfg.style_influence,
        cfg.max_centipawn_loss,
        cfg.deterministic_custom_play,
    )
    .await?;

    let mut next_moves = uci_moves;
    next_moves.push(decision.chosen_uci.clone());
    let board_state = build_board_state(&next_moves, Some(&state.eco), None, None)?;
    Ok(CustomMoveResponse {
        board_state,
        decision,
    })
}

#[tauri::command]
async fn new_engine_game(state: State<'_, AppState>) -> AppResult<()> {
    let cfg = state.settings.get();
    state
        .engine
        .new_game(
            cfg.custom_stockfish_path.as_deref(),
            cfg.allow_system_stockfish,
            &state.paths.data_stockfish_dir,
        )
        .await
}

#[tauri::command]
async fn save_local_game(
    state: State<'_, AppState>,
    mode: String,
    profile_id: Option<i64>,
    model_id: Option<i64>,
    player_color: Option<String>,
    result: String,
    eco_code: Option<String>,
    opening_name: Option<String>,
    pgn_text: String,
) -> AppResult<i64> {
    state.db.save_local_game(
        &mode,
        profile_id,
        model_id,
        player_color.as_deref(),
        &result,
        eco_code.as_deref(),
        opening_name.as_deref(),
        &pgn_text,
    )
}

#[tauri::command]
async fn list_local_games(state: State<'_, AppState>) -> AppResult<Vec<LocalGameRecord>> {
    state.db.list_local_games(30)
}

#[tauri::command]
async fn save_pgn_file(path: String, content: String) -> AppResult<String> {
    let mut target = std::path::PathBuf::from(path);
    if target.as_os_str().is_empty() {
        return Err(AppError::Validation("No file path selected".into()));
    }
    if target.extension().is_none() {
        target.set_extension("pgn");
    }
    std::fs::write(&target, content)?;
    Ok(target.to_string_lossy().into_owned())
}

#[tauri::command]
async fn get_puzzle_stats(state: State<'_, AppState>) -> AppResult<PuzzleDatabaseStats> {
    state.db.puzzle_stats()
}

#[tauri::command]
async fn scan_puzzle_database(
    state: State<'_, AppState>,
    force_reimport: Option<bool>,
) -> AppResult<PuzzleImportReport> {
    scan_and_import_puzzle_directories(
        &state.db,
        &state.paths.data_puzzle_dir,
        &state.paths.puzzles_unpacked_dir,
        force_reimport.unwrap_or(false),
    )
}

#[tauri::command]
async fn import_puzzle_archive(
    state: State<'_, AppState>,
    archive_path: String,
) -> AppResult<PuzzleImportReport> {
    let p = std::path::PathBuf::from(&archive_path);
    if !p.exists() {
        return Err(AppError::NotFound(format!("File not found: {archive_path}")));
    }
    let outcome = import_single_path(&state.db, &p, &state.paths.puzzles_unpacked_dir)?;
    let stats = state.db.puzzle_stats()?;
    let file_name = p
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let (files_processed, files_skipped) = if outcome.added > 0 {
        (vec![file_name], Vec::new())
    } else {
        (
            Vec::new(),
            vec![PuzzleFileSkip {
                file: file_name,
                reason: outcome
                    .skipped_reason
                    .unwrap_or_else(|| "no puzzles imported".to_string()),
            }],
        )
    };
    Ok(PuzzleImportReport {
        scanned_directories: vec![p
            .parent()
            .map(|d| d.to_string_lossy().into_owned())
            .unwrap_or_default()],
        files_processed,
        files_skipped,
        puzzles_added: outcome.added,
        stats,
    })
}

#[tauri::command]
async fn next_puzzle_session(
    state: State<'_, AppState>,
    min_rating: i32,
    max_rating: i32,
    theme_filter: Option<String>,
    exclude_theme_filter: Option<String>,
    exclude_id: Option<i64>,
) -> AppResult<Option<PuzzleSessionState>> {
    let Some(puzzle) = state.db.get_next_puzzle(
        min_rating,
        max_rating,
        theme_filter.as_deref(),
        exclude_theme_filter.as_deref(),
        exclude_id,
    )?
    else {
        return Ok(None);
    };
    let start_idx = if puzzle.needs_setup_move { 1 } else { 0 };
    Ok(Some(build_puzzle_session(&puzzle, start_idx, 0)?))
}

#[tauri::command]
async fn submit_puzzle_move_cmd(
    state: State<'_, AppState>,
    puzzle_db_id: i64,
    current_move_idx: usize,
    orig: String,
    dest: String,
    promo: Option<String>,
) -> AppResult<PuzzleMoveAttemptResponse> {
    let puzzle = state
        .db
        .get_puzzle_by_id(puzzle_db_id)?
        .ok_or_else(|| AppError::NotFound("Puzzle not found".into()))?;
    submit_puzzle_move(
        &state.db,
        &puzzle,
        current_move_idx,
        &orig,
        &dest,
        promo.as_deref(),
    )
}

#[tauri::command]
async fn get_puzzle_hint_cmd(
    state: State<'_, AppState>,
    puzzle_db_id: i64,
    current_move_idx: usize,
    hint_stage: u8,
) -> AppResult<PuzzleSessionState> {
    let puzzle = state
        .db
        .get_puzzle_by_id(puzzle_db_id)?
        .ok_or_else(|| AppError::NotFound("Puzzle not found".into()))?;
    build_puzzle_session(&puzzle, current_move_idx, hint_stage.clamp(1, 2))
}

fn backfill_missing_game_ecos(
    state: &AppState,
    profile_id: i64,
    games: &mut [StoredGameRow],
) -> AppResult<()> {
    let mut updates = Vec::new();
    for g in games.iter_mut() {
        if g.eco_code.is_some() {
            continue;
        }
        if let Some(parsed) = parse_and_build_game_row(
            profile_id,
            None,
            crate::db::SourceCategory::PlatformHuman,
            g.speed.clone(),
            true,
            g.played_at.clone(),
            &g.player_color,
            &g.result,
            None,
            None,
            &g.pgn_text,
            &state.eco,
        ) {
            if let (Some(eco), Some(name)) = (parsed.eco_code, parsed.opening_name) {
                g.eco_code = Some(eco.clone());
                g.opening_name = Some(name.clone());
                updates.push((g.id, eco, name));
            }
        }
    }
    state.db.update_game_ecos(&updates)?;
    Ok(())
}

fn load_or_cache_artifact(state: &AppState, profile_id: i64) -> AppResult<Arc<BehavioralArtifact>> {
    if let Some(cached) = state.model_cache.read().expect("cache poisoned").get(&profile_id) {
        return Ok(cached.clone());
    }
    let rec = state
        .db
        .get_active_model(profile_id)?
        .ok_or_else(|| AppError::NotFound("No trained behavioral model found for this profile yet.".into()))?;
    let artifact = Arc::new(BehavioralArtifact::load_from_file(std::path::Path::new(
        &rec.artifact_path,
    ))?);
    state
        .model_cache
        .write()
        .expect("cache poisoned")
        .insert(profile_id, artifact.clone());
    Ok(artifact)
}

#[allow(clippy::type_complexity)]
fn rebuild_profile_and_model(
    state: &AppState,
    profile: &ProfileRecord,
    cfg: &AppSettings,
) -> AppResult<(
    GameCountsSummary,
    PlayerProfileSummary,
    Option<TrainedModelRecord>,
    Option<ValidationReport>,
    Option<String>,
)> {
    let mut games = state.db.load_games_for_profile(
        profile.id,
        cfg.include_computer_games_in_training,
        cfg.include_imported_games_in_training,
    )?;
    backfill_missing_game_ecos(&state, profile.id, &mut games)?;

    // Ensure clean 80/10/10 game-level split across the currently included dataset
    if games.len() >= 5 {
        let mut updates = Vec::with_capacity(games.len());
        let n = games.len();
        let test_n = (n / 10).max(1);
        let val_n = (n / 10).max(1);
        let train_n = n.saturating_sub(test_n + val_n);
        for (idx, g) in games.iter_mut().enumerate() {
            let split = if idx < train_n {
                SplitGroup::Train
            } else if idx < train_n + val_n {
                SplitGroup::Val
            } else {
                SplitGroup::Test
            };
            g.split_group = split.as_str().to_string();
            updates.push((g.id, split));
        }
        state.db.update_game_splits(&updates)?;
    }

    let game_counts = state.db.game_counts_summary(profile.id)?;
    let (profile_summary, metric_records) = build_player_profile(&games);
    state
        .db
        .replace_profile_metrics(profile.id, &metric_records)?;

    let artifact_path = state
        .paths
        .models_dir
        .join(format!("profile_{}", profile.id))
        .join("model_v1.bin");

    match train_behavioral_model_from_games(
        &games,
        profile.official_game_count,
        &state.eco,
        &artifact_path,
    ) {
        Ok(artifact) => {
            let val_report = artifact.validation.clone();
            let metrics_json = serde_json::to_string(&val_report)?;
            let model_rec = state.db.save_trained_model(
                profile.id,
                &artifact.algorithm,
                artifact.schema_version,
                cfg.include_computer_games_in_training,
                cfg.include_imported_games_in_training,
                val_report.train_games,
                val_report.val_games,
                val_report.test_games,
                val_report.train_positions,
                val_report.test_positions,
                &artifact_path.to_string_lossy(),
                &metrics_json,
            )?;
            state
                .model_cache
                .write()
                .expect("cache poisoned")
                .insert(profile.id, Arc::new(artifact));
            Ok((
                game_counts,
                profile_summary,
                Some(model_rec),
                Some(val_report),
                None,
            ))
        }
        Err(err) => Ok((
            game_counts,
            profile_summary,
            state.db.get_active_model(profile.id)?,
            None,
            Some(err.to_string()),
        )),
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let paths = StoragePaths::from_app(app.handle())?;
            let settings = SettingsStore::load_or_create(&paths.settings_path)?;
            let db = Database::open(&paths.db_path)?;
            let eco = Arc::new(EcoBook::load_from_dir(&paths.resource_eco_dir)?);
            let notice_text = fs::read_to_string(&paths.notice_path).unwrap_or_default();

            app.manage(AppState {
                paths,
                settings,
                db,
                eco,
                engine: EngineManager::new(),
                model_cache: RwLock::new(HashMap::new()),
                notice_text,
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_bootstrap_state,
            save_settings,
            get_engine_status,
            restart_engine,
            stop_engine_search,
            check_platform_account,
            start_sync_and_train,
            retrain_profile_model,
            get_profile_dashboard,
            list_profiles,
            run_engine_calibration,
            get_board_state,
            try_player_move,
            engine_play_move,
            custom_engine_play_move,
            new_engine_game,
            save_local_game,
            list_local_games,
            save_pgn_file,
            get_puzzle_stats,
            scan_puzzle_database,
            import_puzzle_archive,
            next_puzzle_session,
            submit_puzzle_move_cmd,
            get_puzzle_hint_cmd,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Stockfish Learner");
}
