import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type {
  AccountCheckResult,
  AppSettings,
  BoardStatePayload,
  BootstrapPayload,
  CalibrationResponse,
  CustomMoveResponse,
  DownloadProgressEvent,
  EngineMoveResponse,
  EngineStatus,
  LocalGameRecord,
  Platform,
  ProfileDashboardPayload,
  ProfileRecord,
  PuzzleDatabaseStats,
  PuzzleImportReport,
  PuzzleMoveAttemptResponse,
  PuzzleSessionState,
  SyncTrainResponse,
} from './types';

export const api = {
  getBootstrapState: () => invoke<BootstrapPayload>('get_bootstrap_state'),

  saveSettings: (settings: AppSettings) =>
    invoke<AppSettings>('save_settings', { settings }),

  getEngineStatus: () => invoke<EngineStatus>('get_engine_status'),

  restartEngine: () => invoke<EngineStatus>('restart_engine'),

  stopEngineSearch: () => invoke<void>('stop_engine_search'),

  checkPlatformAccount: (platform: Platform, username: string) =>
    invoke<AccountCheckResult>('check_platform_account', { platform, username }),

  startSyncAndTrain: (platform: Platform, username: string, setAsActive: boolean) =>
    invoke<SyncTrainResponse>('start_sync_and_train', {
      platform,
      username,
      setAsActive,
    }),

  retrainProfileModel: (profileId: number) =>
    invoke<ProfileDashboardPayload>('retrain_profile_model', { profileId }),

  getProfileDashboard: (profileId: number) =>
    invoke<ProfileDashboardPayload>('get_profile_dashboard', { profileId }),

  listProfiles: () => invoke<ProfileRecord[]>('list_profiles'),

  runEngineCalibration: (profileId: number, sampleSize?: number) =>
    invoke<CalibrationResponse>('run_engine_calibration', {
      profileId,
      sampleSize,
    }),

  getBoardState: (
    uciMoves: string[],
    resignedBy?: string | null,
    timedOutBy?: 'white' | 'black' | null
  ) =>
    invoke<BoardStatePayload>('get_board_state', {
      uciMoves,
      resignedBy: resignedBy ?? null,
      timedOutBy: timedOutBy ?? null,
    }),

  tryPlayerMove: (uciMoves: string[], orig: string, dest: string, promo?: string | null) =>
    invoke<BoardStatePayload>('try_player_move', {
      uciMoves,
      orig,
      dest,
      promo: promo ?? null,
    }),

  enginePlayMove: (uciMoves: string[]) =>
    invoke<EngineMoveResponse>('engine_play_move', { uciMoves }),

  customEnginePlayMove: (uciMoves: string[], profileId: number) =>
    invoke<CustomMoveResponse>('custom_engine_play_move', {
      uciMoves,
      profileId,
    }),

  newEngineGame: () => invoke<void>('new_engine_game'),

  saveLocalGame: (params: {
    mode: string;
    profileId: number | null;
    modelId: number | null;
    playerColor: string | null;
    result: string;
    ecoCode: string | null;
    openingName: string | null;
    pgnText: string;
  }) => invoke<number>('save_local_game', params),

  listLocalGames: () => invoke<LocalGameRecord[]>('list_local_games'),

  savePgnFile: (path: string, content: string) =>
    invoke<string>('save_pgn_file', { path, content }),

  getPuzzleStats: () => invoke<PuzzleDatabaseStats>('get_puzzle_stats'),

  scanPuzzleDatabase: (forceReimport = false) =>
    invoke<PuzzleImportReport>('scan_puzzle_database', { forceReimport }),

  importPuzzleArchive: (archivePath: string) =>
    invoke<PuzzleImportReport>('import_puzzle_archive', { archivePath }),

  nextPuzzleSession: (
    minRating: number,
    maxRating: number,
    themeFilter: string | null,
    excludeThemeFilter: string | null,
    excludeId: number | null
  ) =>
    invoke<PuzzleSessionState | null>('next_puzzle_session', {
      minRating,
      maxRating,
      themeFilter,
      excludeThemeFilter,
      excludeId,
    }),

  submitPuzzleMove: (
    puzzleDbId: number,
    currentMoveIdx: number,
    orig: string,
    dest: string,
    promo?: string | null
  ) =>
    invoke<PuzzleMoveAttemptResponse>('submit_puzzle_move_cmd', {
      puzzleDbId,
      currentMoveIdx,
      orig,
      dest,
      promo: promo ?? null,
    }),

  getPuzzleHint: (puzzleDbId: number, currentMoveIdx: number, hintStage: number) =>
    invoke<PuzzleSessionState>('get_puzzle_hint_cmd', {
      puzzleDbId,
      currentMoveIdx,
      hintStage,
    }),

  onSyncProgress: (handler: (event: DownloadProgressEvent) => void): Promise<UnlistenFn> =>
    listen<DownloadProgressEvent>('sync-progress', (ev) => handler(ev.payload)),
};
