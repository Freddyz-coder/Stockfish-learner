export type Platform = 'lichess' | 'chesscom';

export type ReliabilityTier = 'scarce' | 'limited' | 'good' | 'great';

export type AppRoute =
  | 'welcome'
  | 'loading'
  | 'home'
  | 'play'
  | 'puzzles'
  | 'profile'
  | 'settings';

export type PlayMode = 'two_player' | 'custom_stockfish' | 'stockfish';

export interface AppSettings {
  active_platform: Platform | null;
  active_username: string | null;
  onboarding_completed: boolean;
  engine_depth: number;
  limit_strength: boolean;
  uci_elo: number;
  custom_stockfish_path: string | null;
  allow_system_stockfish: boolean;
  style_influence: number;
  max_centipawn_loss: number;
  max_games_to_download: number;
  include_computer_games_in_training: boolean;
  include_imported_games_in_training: boolean;
  deterministic_custom_play: boolean;
  board_theme: string;
  piece_set: string;
  show_coordinates: boolean;
}

export interface StoragePaths {
  app_data_dir: string;
  app_config_dir: string;
  settings_path: string;
  db_path: string;
  pgns_dir: string;
  models_dir: string;
  data_stockfish_dir: string;
  data_puzzle_dir: string;
  puzzles_unpacked_dir: string;
  workspace_puzzle_dir: string;
  resource_eco_dir: string;
  notice_path: string;
}

export interface ProfileRecord {
  id: number;
  platform: Platform;
  username: string;
  official_game_count: number;
  computer_game_count: number;
  imported_game_count: number;
  tier: ReliabilityTier;
  last_synced_at: string | null;
  created_at: string;
}

export interface GameCountsSummary {
  total_stored: number;
  platform_human: number;
  vs_computer: number;
  imported: number;
  train_count: number;
  val_count: number;
  test_count: number;
}

export interface TrainedModelRecord {
  id: number;
  profile_id: number;
  algorithm: string;
  feature_schema_version: number;
  include_computer: boolean;
  include_imported: boolean;
  train_games: number;
  val_games: number;
  test_games: number;
  train_positions: number;
  test_positions: number;
  artifact_path: string;
  metrics_json: string;
  trained_at: string;
  is_active: boolean;
}

export interface BootstrapPayload {
  settings: AppSettings;
  paths: StoragePaths;
  active_profile: ProfileRecord | null;
  game_counts: GameCountsSummary | null;
  active_model: TrainedModelRecord | null;
  eco_entries_count: number;
  notice_text: string;
}

export interface AccountCheckResult {
  exists: boolean;
  platform: Platform;
  username: string;
  official_game_count: number;
  computer_game_count: number;
  imported_game_count: number;
  message: string | null;
}

export interface DownloadProgressEvent {
  platform: Platform;
  username: string;
  stage: string;
  downloaded_games: number;
  target_games: number;
  official_game_count: number;
  tier: ReliabilityTier;
  message: string;
}

export interface EngineStatus {
  found: boolean;
  binary_path: string | null;
  engine_name: string | null;
  is_stockfish_19: boolean;
  version_warning: string | null;
  uci_elo_min: number;
  uci_elo_max: number;
  supports_limit_strength: boolean;
  supports_multipv: boolean;
  searched_paths: string[];
  last_error: string | null;
}

export interface EcoLookupResult {
  eco: string;
  name: string;
  moves: string;
  is_interpolated: boolean;
  moves_back: number;
}

export interface BoardStatePayload {
  fen: string;
  turn: 'white' | 'black';
  legal_dests: Record<string, string[]>;
  promotion_ucis: string[];
  is_check: boolean;
  is_game_over: boolean;
  result: string;
  termination_reason: string | null;
  opening: EcoLookupResult | null;
  move_history_san: string[];
  move_history_uci: string[];
  last_move: [string, string] | null;
  pgn_text: string;
}

export interface CustomMoveDecision {
  chosen_uci: string;
  engine_best_uci: string;
  centipawn_loss: number;
  style_probability: number;
  was_out_of_top8: boolean;
  fallback_used: boolean;
  verified_candidates: number;
  reason: string;
}

export interface EngineMoveResponse {
  board_state: BoardStatePayload;
  chosen_uci: string;
  depth: number;
  score_cp: number;
}

export interface CustomMoveResponse {
  board_state: BoardStatePayload;
  decision: CustomMoveDecision;
}

export interface OpeningStatEntry {
  eco: string;
  name: string;
  color: string;
  games: number;
  wins: number;
  draws: number;
  losses: number;
}

export interface DetailedProfileMetric {
  metric_key: string;
  label: string;
  category: string;
  epistemic_type: 'measured' | 'heuristic';
  numerator: number;
  denominator: number;
  value: number | null;
  ci_low: number | null;
  ci_high: number | null;
  reliability: string;
  description: string;
}

export interface PlayerProfileSummary {
  metrics: DetailedProfileMetric[];
  top_openings: OpeningStatEntry[];
  unavailable_from_pgn: string[];
  games_analyzed: number;
  positions_analyzed: number;
}

export interface RateComparison {
  label: string;
  actual_rate: number;
  predicted_rate: number;
  abs_diff: number;
  sample_count: number;
}

export interface ValidationReport {
  train_games: number;
  val_games: number;
  test_games: number;
  train_positions: number;
  val_positions: number;
  test_positions: number;
  trees_trained: number;
  calibrated_temperature: number;
  train_nll: number;
  val_nll: number;
  test_nll: number;
  top1_accuracy: number;
  top3_accuracy: number;
  mrr: number;
  random_baseline_top1: number;
  random_baseline_top3: number;
  heuristic_baseline_top1: number;
  heuristic_baseline_top3: number;
  opening_cosine_similarity: number | null;
  tactical_comparisons: RateComparison[];
  exchange_comparisons: RateComparison[];
  inference_p50_ms: number;
  inference_p95_ms: number;
  training_duration_ms: number;
  model_size_bytes: number;
  top_feature_importances: [string, number][];
  warning: string | null;
}

export interface SyncTrainResponse {
  profile: ProfileRecord;
  game_counts: GameCountsSummary;
  profile_summary: PlayerProfileSummary;
  trained_model: TrainedModelRecord | null;
  validation_report: ValidationReport | null;
  ingested_new: number;
  duplicates_skipped: number;
  training_error: string | null;
}

export interface ProfileDashboardPayload {
  profile: ProfileRecord;
  game_counts: GameCountsSummary;
  profile_summary: PlayerProfileSummary;
  active_model: TrainedModelRecord | null;
  validation_report: ValidationReport | null;
}

export interface LocalGameRecord {
  id: number;
  mode: string;
  profile_id: number | null;
  model_id: number | null;
  player_color: string | null;
  result: string;
  eco_code: string | null;
  opening_name: string | null;
  pgn_text: string;
  created_at: string;
}

export interface CalibrationResponse {
  mean_acpl: number;
  blunders: number;
  positions_evaluated: number;
}

export interface PuzzleDatabaseStats {
  total_puzzles: number;
  solved_puzzles: number;
  total_attempts: number;
  min_rating: number | null;
  max_rating: number | null;
  source_files: string[];
}

export interface PuzzleFileSkip {
  file: string;
  reason: string;
}

export interface PuzzleImportReport {
  scanned_directories: string[];
  files_processed: string[];
  files_skipped: PuzzleFileSkip[];
  puzzles_added: number;
  stats: PuzzleDatabaseStats;
}

export interface PuzzleSessionState {
  puzzle_db_id: number;
  puzzle_id: string;
  rating: number;
  themes: string[];
  fen: string;
  turn: 'white' | 'black';
  player_color: 'white' | 'black';
  legal_dests: Record<string, string[]>;
  promotion_ucis: string[];
  last_move: [string, string] | null;
  is_check: boolean;
  current_move_idx: number;
  total_moves: number;
  solved: boolean;
  hint_stage: number;
  hint_orig: string | null;
  hint_dest: string | null;
  hint_message: string | null;
}

export interface PuzzleMoveAttemptResponse {
  correct: boolean;
  solved: boolean;
  message: string;
  session: PuzzleSessionState;
}
