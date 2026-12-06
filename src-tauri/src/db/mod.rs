use std::io::{Read, Write};
use std::path::Path;
use std::sync::Mutex;

use chrono::Utc;
use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::config::Platform;
use crate::error::AppResult;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReliabilityTier {
    Scarce,
    Limited,
    Good,
    Great,
}

impl ReliabilityTier {
    pub fn from_official_games(count: usize) -> Self {
        match count {
            0..=100 => Self::Scarce,
            101..=500 => Self::Limited,
            501..=1499 => Self::Good,
            _ => Self::Great,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Scarce => "scarce",
            Self::Limited => "limited",
            Self::Good => "good",
            Self::Great => "great",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s {
            "limited" => Self::Limited,
            "good" => Self::Good,
            "great" => Self::Great,
            _ => Self::Scarce,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceCategory {
    PlatformHuman,
    VsComputer,
    Imported,
}

impl SourceCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PlatformHuman => "platform_human",
            Self::VsComputer => "vs_computer",
            Self::Imported => "imported",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SplitGroup {
    Train,
    Val,
    Test,
    Excluded,
}

impl SplitGroup {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Train => "train",
            Self::Val => "val",
            Self::Test => "test",
            Self::Excluded => "excluded",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileRecord {
    pub id: i64,
    pub platform: String,
    pub username: String,
    pub official_game_count: usize,
    pub computer_game_count: usize,
    pub imported_game_count: usize,
    pub tier: ReliabilityTier,
    pub last_synced_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct NewGameRow {
    pub profile_id: i64,
    pub platform_game_id: Option<String>,
    pub canonical_hash: String,
    pub source_category: SourceCategory,
    pub speed: Option<String>,
    pub rated: bool,
    pub played_at: Option<String>,
    pub player_color: String,
    pub result: String,
    pub player_elo: Option<i64>,
    pub opponent_elo: Option<i64>,
    pub eco_code: Option<String>,
    pub opening_name: Option<String>,
    pub ply_count: usize,
    pub has_evals: bool,
    pub has_clocks: bool,
    pub pgn_text: String,
    pub split_group: SplitGroup,
}

#[derive(Debug, Clone)]
pub struct StoredGameRow {
    pub id: i64,
    pub source_category: String,
    pub player_color: String,
    pub result: String,
    pub speed: Option<String>,
    pub played_at: Option<String>,
    pub eco_code: Option<String>,
    pub opening_name: Option<String>,
    pub ply_count: usize,
    pub has_evals: bool,
    pub has_clocks: bool,
    pub split_group: String,
    pub pgn_text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileMetricRecord {
    pub metric_key: String,
    pub category: String,
    pub epistemic_type: String,
    pub numerator: usize,
    pub denominator: usize,
    pub value: Option<f64>,
    pub ci_low: Option<f64>,
    pub ci_high: Option<f64>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrainedModelRecord {
    pub id: i64,
    pub profile_id: i64,
    pub algorithm: String,
    pub feature_schema_version: i64,
    pub include_computer: bool,
    pub include_imported: bool,
    pub train_games: usize,
    pub val_games: usize,
    pub test_games: usize,
    pub train_positions: usize,
    pub test_positions: usize,
    pub artifact_path: String,
    pub metrics_json: String,
    pub trained_at: String,
    pub is_active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalGameRecord {
    pub id: i64,
    pub mode: String,
    pub profile_id: Option<i64>,
    pub model_id: Option<i64>,
    pub player_color: Option<String>,
    pub result: String,
    pub eco_code: Option<String>,
    pub opening_name: Option<String>,
    pub pgn_text: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameCountsSummary {
    pub total_stored: usize,
    pub platform_human: usize,
    pub vs_computer: usize,
    pub imported: usize,
    pub train_count: usize,
    pub val_count: usize,
    pub test_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PuzzleRecord {
    pub id: i64,
    pub puzzle_id: String,
    pub fen: String,
    pub moves_uci: String,
    pub needs_setup_move: bool,
    pub rating: i32,
    pub themes: String,
    pub source_file: String,
    pub solved_count: usize,
    pub failed_count: usize,
}

#[derive(Debug, Clone)]
pub struct NewPuzzleRow {
    pub puzzle_id: String,
    pub fen: String,
    pub moves_uci: String,
    pub needs_setup_move: bool,
    pub rating: i32,
    pub themes: String,
    pub source_file: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PuzzleDatabaseStats {
    pub total_puzzles: usize,
    pub solved_puzzles: usize,
    pub total_attempts: usize,
    pub min_rating: Option<i32>,
    pub max_rating: Option<i32>,
    pub source_files: Vec<String>,
}

pub struct Database {
    conn: Mutex<Connection>,
}

impl Database {
    pub fn open(path: &Path) -> AppResult<Self> {
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> AppResult<Self> {
        let conn = Connection::open_in_memory()?;
        Self::init(conn)
    }

    fn init(conn: Connection) -> AppResult<Self> {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;",
        )?;

        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (
                version INTEGER PRIMARY KEY,
                applied_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS profiles (
                id INTEGER PRIMARY KEY,
                platform TEXT NOT NULL,
                username TEXT NOT NULL,
                official_game_count INTEGER NOT NULL DEFAULT 0,
                computer_game_count INTEGER NOT NULL DEFAULT 0,
                imported_game_count INTEGER NOT NULL DEFAULT 0,
                tier TEXT NOT NULL,
                last_synced_at TEXT,
                created_at TEXT NOT NULL,
                UNIQUE(platform, username)
            );

            CREATE TABLE IF NOT EXISTS games (
                id INTEGER PRIMARY KEY,
                profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
                platform_game_id TEXT,
                canonical_hash TEXT NOT NULL,
                source_category TEXT NOT NULL,
                speed TEXT,
                rated INTEGER NOT NULL,
                played_at TEXT,
                player_color TEXT NOT NULL,
                result TEXT NOT NULL,
                player_elo INTEGER,
                opponent_elo INTEGER,
                eco_code TEXT,
                opening_name TEXT,
                ply_count INTEGER NOT NULL,
                has_evals INTEGER NOT NULL DEFAULT 0,
                has_clocks INTEGER NOT NULL DEFAULT 0,
                pgn_blob BLOB NOT NULL,
                split_group TEXT NOT NULL,
                preprocessed_at TEXT,
                UNIQUE(profile_id, canonical_hash)
            );

            CREATE INDEX IF NOT EXISTS idx_games_profile_split
                ON games(profile_id, split_group, source_category);

            CREATE TABLE IF NOT EXISTS opening_stats (
                profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
                player_color TEXT NOT NULL,
                position_zobrist INTEGER NOT NULL,
                eco_code TEXT,
                opening_name TEXT,
                uci_move TEXT NOT NULL,
                split_group TEXT NOT NULL,
                play_count INTEGER NOT NULL DEFAULT 0,
                wins INTEGER NOT NULL DEFAULT 0,
                draws INTEGER NOT NULL DEFAULT 0,
                losses INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (profile_id, player_color, position_zobrist, uci_move, split_group)
            );

            CREATE TABLE IF NOT EXISTS profile_metrics (
                profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
                metric_key TEXT NOT NULL,
                category TEXT NOT NULL,
                epistemic_type TEXT NOT NULL,
                numerator INTEGER NOT NULL,
                denominator INTEGER NOT NULL,
                value REAL,
                ci_low REAL,
                ci_high REAL,
                updated_at TEXT NOT NULL,
                PRIMARY KEY (profile_id, metric_key)
            );

            CREATE TABLE IF NOT EXISTS trained_models (
                id INTEGER PRIMARY KEY,
                profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
                algorithm TEXT NOT NULL,
                feature_schema_version INTEGER NOT NULL,
                include_computer INTEGER NOT NULL,
                include_imported INTEGER NOT NULL,
                train_games INTEGER NOT NULL,
                val_games INTEGER NOT NULL,
                test_games INTEGER NOT NULL,
                train_positions INTEGER NOT NULL,
                test_positions INTEGER NOT NULL,
                artifact_path TEXT NOT NULL,
                metrics_json TEXT NOT NULL,
                trained_at TEXT NOT NULL,
                is_active INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS local_games (
                id INTEGER PRIMARY KEY,
                mode TEXT NOT NULL,
                profile_id INTEGER REFERENCES profiles(id) ON DELETE SET NULL,
                model_id INTEGER REFERENCES trained_models(id) ON DELETE SET NULL,
                player_color TEXT,
                result TEXT NOT NULL,
                eco_code TEXT,
                opening_name TEXT,
                pgn_text TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS puzzles (
                id INTEGER PRIMARY KEY,
                puzzle_id TEXT NOT NULL UNIQUE,
                fen TEXT NOT NULL,
                moves_uci TEXT NOT NULL,
                needs_setup_move INTEGER NOT NULL DEFAULT 1,
                rating INTEGER NOT NULL DEFAULT 1500,
                themes TEXT NOT NULL DEFAULT '',
                source_file TEXT NOT NULL DEFAULT '',
                solved_count INTEGER NOT NULL DEFAULT 0,
                failed_count INTEGER NOT NULL DEFAULT 0,
                last_attempted_at TEXT
            );

            CREATE INDEX IF NOT EXISTS idx_puzzles_rating ON puzzles(rating);

            CREATE TABLE IF NOT EXISTS puzzle_sources (
                filename TEXT PRIMARY KEY,
                file_size INTEGER NOT NULL,
                imported_count INTEGER NOT NULL,
                imported_at TEXT NOT NULL
            );",
        )?;

        conn.execute(
            "INSERT OR IGNORE INTO schema_migrations(version, applied_at) VALUES (2, ?1)",
            params![Utc::now().to_rfc3339()],
        )?;

        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn upsert_profile(
        &self,
        platform: Platform,
        username: &str,
        official_game_count: usize,
        computer_game_count: usize,
        imported_game_count: usize,
    ) -> AppResult<ProfileRecord> {
        let now = Utc::now().to_rfc3339();
        let tier = ReliabilityTier::from_official_games(official_game_count);
        let uname_norm = username.trim();
        let conn = self.conn.lock().expect("db lock poisoned");

        conn.execute(
            "INSERT INTO profiles (
                platform, username, official_game_count, computer_game_count, imported_game_count,
                tier, last_synced_at, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)
             ON CONFLICT(platform, username) DO UPDATE SET
                official_game_count = excluded.official_game_count,
                computer_game_count = excluded.computer_game_count,
                imported_game_count = excluded.imported_game_count,
                tier = excluded.tier,
                last_synced_at = excluded.last_synced_at",
            params![
                platform.as_str(),
                uname_norm,
                official_game_count as i64,
                computer_game_count as i64,
                imported_game_count as i64,
                tier.as_str(),
                now,
            ],
        )?;

        Self::get_profile_inner(&conn, platform, uname_norm)?
            .ok_or_else(|| crate::error::AppError::NotFound("upserted profile missing".into()))
    }

    pub fn get_profile(
        &self,
        platform: Platform,
        username: &str,
    ) -> AppResult<Option<ProfileRecord>> {
        let conn = self.conn.lock().expect("db lock poisoned");
        Self::get_profile_inner(&conn, platform, username.trim())
    }

    pub fn list_profiles(&self) -> AppResult<Vec<ProfileRecord>> {
        let conn = self.conn.lock().expect("db lock poisoned");
        let mut stmt = conn.prepare(
            "SELECT id, platform, username, official_game_count, computer_game_count,
                    imported_game_count, tier, last_synced_at, created_at
             FROM profiles ORDER BY last_synced_at DESC, id DESC",
        )?;
        let rows = stmt.query_map([], map_profile_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    fn get_profile_inner(
        conn: &Connection,
        platform: Platform,
        username: &str,
    ) -> AppResult<Option<ProfileRecord>> {
        let row = conn
            .query_row(
                "SELECT id, platform, username, official_game_count, computer_game_count,
                        imported_game_count, tier, last_synced_at, created_at
                 FROM profiles WHERE platform = ?1 AND lower(username) = lower(?2)",
                params![platform.as_str(), username],
                map_profile_row,
            )
            .optional()?;
        Ok(row)
    }

    /// Inserts games transactionally, ignoring duplicate `canonical_hash` entries per profile.
    /// Returns `(inserted_count, duplicate_count)`.
    pub fn insert_games_batch(&self, games: &[NewGameRow]) -> AppResult<(usize, usize)> {
        let mut conn = self.conn.lock().expect("db lock poisoned");
        let tx = conn.transaction()?;
        let mut inserted = 0usize;
        let mut duplicates = 0usize;
        let now = Utc::now().to_rfc3339();

        {
            let mut stmt = tx.prepare(
                "INSERT OR IGNORE INTO games (
                    profile_id, platform_game_id, canonical_hash, source_category, speed, rated,
                    played_at, player_color, result, player_elo, opponent_elo, eco_code, opening_name,
                    ply_count, has_evals, has_clocks, pgn_blob, split_group, preprocessed_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)",
            )?;

            for g in games {
                let blob = compress_pgn(&g.pgn_text)?;
                let changed = stmt.execute(params![
                    g.profile_id,
                    g.platform_game_id,
                    g.canonical_hash,
                    g.source_category.as_str(),
                    g.speed,
                    if g.rated { 1 } else { 0 },
                    g.played_at,
                    g.player_color,
                    g.result,
                    g.player_elo,
                    g.opponent_elo,
                    g.eco_code,
                    g.opening_name,
                    g.ply_count as i64,
                    if g.has_evals { 1 } else { 0 },
                    if g.has_clocks { 1 } else { 0 },
                    blob,
                    g.split_group.as_str(),
                    now,
                ])?;
                if changed > 0 {
                    inserted += 1;
                } else {
                    duplicates += 1;
                }
            }
        }

        tx.commit()?;
        Ok((inserted, duplicates))
    }

    pub fn update_game_splits(&self, updates: &[(i64, SplitGroup)]) -> AppResult<()> {
        let mut conn = self.conn.lock().expect("db lock poisoned");
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare("UPDATE games SET split_group = ?1 WHERE id = ?2")?;
            for (id, split) in updates {
                stmt.execute(params![split.as_str(), id])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn load_games_for_profile(
        &self,
        profile_id: i64,
        include_computer: bool,
        include_imported: bool,
    ) -> AppResult<Vec<StoredGameRow>> {
        let conn = self.conn.lock().expect("db lock poisoned");
        let mut stmt = conn.prepare(
            "SELECT id, source_category, player_color, result, speed, played_at,
                    eco_code, opening_name, ply_count, has_evals, has_clocks, split_group, pgn_blob
             FROM games
             WHERE profile_id = ?1
             ORDER BY COALESCE(played_at, '') DESC, id DESC",
        )?;
        let rows = stmt.query_map(params![profile_id], |row| {
            let source_category: String = row.get(1)?;
            let blob: Vec<u8> = row.get(12)?;
            Ok((
                row.get::<_, i64>(0)?,
                source_category,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, Option<String>>(7)?,
                row.get::<_, i64>(8)?,
                row.get::<_, i64>(9)? != 0,
                row.get::<_, i64>(10)? != 0,
                row.get::<_, String>(11)?,
                blob,
            ))
        })?;

        let mut out = Vec::new();
        for item in rows {
            let (
                id,
                source_category,
                player_color,
                result,
                speed,
                played_at,
                eco_code,
                opening_name,
                ply_count,
                has_evals,
                has_clocks,
                split_group,
                blob,
            ) = item?;
            let allowed = match source_category.as_str() {
                "platform_human" => true,
                "vs_computer" => include_computer,
                "imported" => include_imported,
                _ => false,
            };
            if !allowed {
                continue;
            }
            let pgn_text = decompress_pgn(&blob)?;
            out.push(StoredGameRow {
                id,
                source_category,
                player_color,
                result,
                speed,
                played_at,
                eco_code,
                opening_name,
                ply_count: ply_count.max(0) as usize,
                has_evals,
                has_clocks,
                split_group,
                pgn_text,
            });
        }
        Ok(out)
    }

    pub fn game_counts_summary(&self, profile_id: i64) -> AppResult<GameCountsSummary> {
        let conn = self.conn.lock().expect("db lock poisoned");
        let mut stmt = conn.prepare(
            "SELECT source_category, split_group, COUNT(*)
             FROM games WHERE profile_id = ?1
             GROUP BY source_category, split_group",
        )?;
        let rows = stmt.query_map(params![profile_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)? as usize,
            ))
        })?;

        let mut summary = GameCountsSummary {
            total_stored: 0,
            platform_human: 0,
            vs_computer: 0,
            imported: 0,
            train_count: 0,
            val_count: 0,
            test_count: 0,
        };
        for row in rows {
            let (cat, split, cnt) = row?;
            summary.total_stored += cnt;
            match cat.as_str() {
                "platform_human" => summary.platform_human += cnt,
                "vs_computer" => summary.vs_computer += cnt,
                "imported" => summary.imported += cnt,
                _ => {}
            }
            match split.as_str() {
                "train" => summary.train_count += cnt,
                "val" => summary.val_count += cnt,
                "test" => summary.test_count += cnt,
                _ => {}
            }
        }
        Ok(summary)
    }

    pub fn replace_profile_metrics(
        &self,
        profile_id: i64,
        metrics: &[ProfileMetricRecord],
    ) -> AppResult<()> {
        let mut conn = self.conn.lock().expect("db lock poisoned");
        let tx = conn.transaction()?;
        tx.execute(
            "DELETE FROM profile_metrics WHERE profile_id = ?1",
            params![profile_id],
        )?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO profile_metrics (
                    profile_id, metric_key, category, epistemic_type,
                    numerator, denominator, value, ci_low, ci_high, updated_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            )?;
            for m in metrics {
                stmt.execute(params![
                    profile_id,
                    m.metric_key,
                    m.category,
                    m.epistemic_type,
                    m.numerator as i64,
                    m.denominator as i64,
                    m.value,
                    m.ci_low,
                    m.ci_high,
                    m.updated_at,
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn get_profile_metrics(&self, profile_id: i64) -> AppResult<Vec<ProfileMetricRecord>> {
        let conn = self.conn.lock().expect("db lock poisoned");
        let mut stmt = conn.prepare(
            "SELECT metric_key, category, epistemic_type, numerator, denominator,
                    value, ci_low, ci_high, updated_at
             FROM profile_metrics WHERE profile_id = ?1
             ORDER BY category, metric_key",
        )?;
        let rows = stmt.query_map(params![profile_id], |r| {
            Ok(ProfileMetricRecord {
                metric_key: r.get(0)?,
                category: r.get(1)?,
                epistemic_type: r.get(2)?,
                numerator: r.get::<_, i64>(3)?.max(0) as usize,
                denominator: r.get::<_, i64>(4)?.max(0) as usize,
                value: r.get(5)?,
                ci_low: r.get(6)?,
                ci_high: r.get(7)?,
                updated_at: r.get(8)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn save_trained_model(
        &self,
        profile_id: i64,
        algorithm: &str,
        feature_schema_version: i64,
        include_computer: bool,
        include_imported: bool,
        train_games: usize,
        val_games: usize,
        test_games: usize,
        train_positions: usize,
        test_positions: usize,
        artifact_path: &str,
        metrics_json: &str,
    ) -> AppResult<TrainedModelRecord> {
        let now = Utc::now().to_rfc3339();
        let mut conn = self.conn.lock().expect("db lock poisoned");
        let tx = conn.transaction()?;
        tx.execute(
            "UPDATE trained_models SET is_active = 0 WHERE profile_id = ?1",
            params![profile_id],
        )?;
        tx.execute(
            "INSERT INTO trained_models (
                profile_id, algorithm, feature_schema_version, include_computer, include_imported,
                train_games, val_games, test_games, train_positions, test_positions,
                artifact_path, metrics_json, trained_at, is_active
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 1)",
            params![
                profile_id,
                algorithm,
                feature_schema_version,
                if include_computer { 1 } else { 0 },
                if include_imported { 1 } else { 0 },
                train_games as i64,
                val_games as i64,
                test_games as i64,
                train_positions as i64,
                test_positions as i64,
                artifact_path,
                metrics_json,
                now,
            ],
        )?;
        let id = tx.last_insert_rowid();
        tx.commit()?;

        let conn = self.conn.lock().expect("db lock poisoned");
        conn.query_row(
            "SELECT id, profile_id, algorithm, feature_schema_version, include_computer,
                    include_imported, train_games, val_games, test_games, train_positions,
                    test_positions, artifact_path, metrics_json, trained_at, is_active
             FROM trained_models WHERE id = ?1",
            params![id],
            map_model_row,
        )
        .map_err(Into::into)
    }

    pub fn get_active_model(&self, profile_id: i64) -> AppResult<Option<TrainedModelRecord>> {
        let conn = self.conn.lock().expect("db lock poisoned");
        conn.query_row(
            "SELECT id, profile_id, algorithm, feature_schema_version, include_computer,
                    include_imported, train_games, val_games, test_games, train_positions,
                    test_positions, artifact_path, metrics_json, trained_at, is_active
             FROM trained_models WHERE profile_id = ?1 AND is_active = 1
             ORDER BY id DESC LIMIT 1",
            params![profile_id],
            map_model_row,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn save_local_game(
        &self,
        mode: &str,
        profile_id: Option<i64>,
        model_id: Option<i64>,
        player_color: Option<&str>,
        result: &str,
        eco_code: Option<&str>,
        opening_name: Option<&str>,
        pgn_text: &str,
    ) -> AppResult<i64> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().expect("db lock poisoned");
        conn.execute(
            "INSERT INTO local_games (
                mode, profile_id, model_id, player_color, result,
                eco_code, opening_name, pgn_text, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                mode,
                profile_id,
                model_id,
                player_color,
                result,
                eco_code,
                opening_name,
                pgn_text,
                now
            ],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn list_local_games(&self, limit: usize) -> AppResult<Vec<LocalGameRecord>> {
        let conn = self.conn.lock().expect("db lock poisoned");
        let mut stmt = conn.prepare(
            "SELECT id, mode, profile_id, model_id, player_color, result,
                    eco_code, opening_name, pgn_text, created_at
             FROM local_games ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |r| {
            Ok(LocalGameRecord {
                id: r.get(0)?,
                mode: r.get(1)?,
                profile_id: r.get(2)?,
                model_id: r.get(3)?,
                player_color: r.get(4)?,
                result: r.get(5)?,
                eco_code: r.get(6)?,
                opening_name: r.get(7)?,
                pgn_text: r.get(8)?,
                created_at: r.get(9)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn update_game_ecos(&self, updates: &[(i64, String, String)]) -> AppResult<()> {
        if updates.is_empty() {
            return Ok(());
        }
        let mut conn = self.conn.lock().expect("db lock poisoned");
        let tx = conn.transaction()?;
        {
            let mut stmt =
                tx.prepare("UPDATE games SET eco_code = ?1, opening_name = ?2 WHERE id = ?3")?;
            for (id, eco, name) in updates {
                stmt.execute(params![eco, name, id])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn has_imported_puzzle_source(&self, filename: &str, file_size: u64) -> AppResult<bool> {
        let conn = self.conn.lock().expect("db lock poisoned");
        let existing: Option<i64> = conn
            .query_row(
                "SELECT file_size FROM puzzle_sources WHERE filename = ?1",
                params![filename],
                |r| r.get(0),
            )
            .optional()?;
        Ok(existing == Some(file_size as i64))
    }

    pub fn insert_puzzles_batch(
        &self,
        source_filename: &str,
        file_size: u64,
        puzzles: &[NewPuzzleRow],
    ) -> AppResult<usize> {
        let now = Utc::now().to_rfc3339();
        let mut conn = self.conn.lock().expect("db lock poisoned");
        let tx = conn.transaction()?;
        let mut inserted = 0usize;
        {
            let mut stmt = tx.prepare(
                "INSERT OR IGNORE INTO puzzles (
                    puzzle_id, fen, moves_uci, needs_setup_move, rating, themes, source_file
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?;
            for p in puzzles {
                let changed = stmt.execute(params![
                    p.puzzle_id,
                    p.fen,
                    p.moves_uci,
                    if p.needs_setup_move { 1 } else { 0 },
                    p.rating,
                    p.themes,
                    p.source_file,
                ])?;
                inserted += changed;
            }
        }
        tx.execute(
            "INSERT INTO puzzle_sources(filename, file_size, imported_count, imported_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(filename) DO UPDATE SET
                file_size = excluded.file_size,
                imported_count = excluded.imported_count,
                imported_at = excluded.imported_at",
            params![source_filename, file_size as i64, inserted as i64, now],
        )?;
        tx.commit()?;
        Ok(inserted)
    }

    pub fn get_puzzle_by_id(&self, id: i64) -> AppResult<Option<PuzzleRecord>> {
        let conn = self.conn.lock().expect("db lock poisoned");
        conn.query_row(
            "SELECT id, puzzle_id, fen, moves_uci, needs_setup_move, rating, themes, source_file,
                    solved_count, failed_count
             FROM puzzles WHERE id = ?1",
            params![id],
            map_puzzle_row,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn get_next_puzzle(
        &self,
        min_rating: i32,
        max_rating: i32,
        theme_filter: Option<&str>,
        exclude_theme_filter: Option<&str>,
        exclude_id: Option<i64>,
    ) -> AppResult<Option<PuzzleRecord>> {
        let conn = self.conn.lock().expect("db lock poisoned");
        let include_patterns = theme_like_patterns(theme_filter);
        let exclude_patterns = theme_like_patterns(exclude_theme_filter);

        let row = query_next_puzzle(
            &conn,
            min_rating,
            max_rating,
            &include_patterns,
            &exclude_patterns,
            exclude_id,
        )?;
        if row.is_some() {
            return Ok(row);
        }

        // Fallback ignores only `exclude_id` (useful when one puzzle matches),
        // never the include/exclude theme filters.
        query_next_puzzle(
            &conn,
            min_rating,
            max_rating,
            &include_patterns,
            &exclude_patterns,
            None,
        )
    }


    pub fn record_puzzle_attempt(&self, id: i64, solved: bool) -> AppResult<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().expect("db lock poisoned");
        if solved {
            conn.execute(
                "UPDATE puzzles SET solved_count = solved_count + 1, last_attempted_at = ?1 WHERE id = ?2",
                params![now, id],
            )?;
        } else {
            conn.execute(
                "UPDATE puzzles SET failed_count = failed_count + 1, last_attempted_at = ?1 WHERE id = ?2",
                params![now, id],
            )?;
        }
        Ok(())
    }

    pub fn puzzle_stats(&self) -> AppResult<PuzzleDatabaseStats> {
        let conn = self.conn.lock().expect("db lock poisoned");
        let (total_puzzles, solved_puzzles, total_attempts, min_rating, max_rating) = conn.query_row(
            "SELECT COUNT(*),
                    SUM(CASE WHEN solved_count > 0 THEN 1 ELSE 0 END),
                    COALESCE(SUM(solved_count + failed_count), 0),
                    MIN(rating),
                    MAX(rating)
             FROM puzzles",
            [],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?.max(0) as usize,
                    r.get::<_, Option<i64>>(1)?.unwrap_or(0).max(0) as usize,
                    r.get::<_, i64>(2)?.max(0) as usize,
                    r.get::<_, Option<i32>>(3)?,
                    r.get::<_, Option<i32>>(4)?,
                ))
            },
        )?;

        let mut stmt = conn.prepare(
            "SELECT filename FROM puzzle_sources WHERE imported_count > 0 ORDER BY imported_at DESC",
        )?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut source_files = Vec::new();
        for r in rows {
            source_files.push(r?);
        }

        Ok(PuzzleDatabaseStats {
            total_puzzles,
            solved_puzzles,
            total_attempts,
            min_rating,
            max_rating,
            source_files,
        })
    }
}

/// Splits a comma/space separated theme filter into lowercase LIKE patterns.
fn theme_like_patterns(filter: Option<&str>) -> Vec<String> {
    filter
        .unwrap_or_default()
        .split(|c: char| c == ',' || c.is_whitespace())
        .map(str::trim)
        .filter(|term| !term.is_empty())
        .map(|term| format!("%{}%", term.to_ascii_lowercase()))
        .collect()
}

fn query_next_puzzle(
    conn: &Connection,
    min_rating: i32,
    max_rating: i32,
    include_patterns: &[String],
    exclude_patterns: &[String],
    exclude_id: Option<i64>,
) -> AppResult<Option<PuzzleRecord>> {
    use rusqlite::types::Value;

    let mut sql = String::from(
        "SELECT id, puzzle_id, fen, moves_uci, needs_setup_move, rating, themes, source_file,\n                solved_count, failed_count\n         FROM puzzles\n         WHERE rating BETWEEN ? AND ?",
    );
    let mut args = vec![
        Value::Integer(min_rating as i64),
        Value::Integer(max_rating as i64),
    ];

    if !include_patterns.is_empty() {
        sql.push_str(" AND (");
        for (idx, pattern) in include_patterns.iter().enumerate() {
            if idx > 0 {
                sql.push_str(" OR ");
            }
            sql.push_str("lower(themes) LIKE ?");
            args.push(Value::Text(pattern.clone()));
        }
        sql.push(')');
    }
    if !exclude_patterns.is_empty() {
        sql.push_str(" AND (");
        for (idx, pattern) in exclude_patterns.iter().enumerate() {
            if idx > 0 {
                sql.push_str(" AND ");
            }
            sql.push_str("lower(themes) NOT LIKE ?");
            args.push(Value::Text(pattern.clone()));
        }
        sql.push(')');
    }

    // `COALESCE(?, -1)` lets a NULL exclude_id mean "do not exclude anything".
    sql.push_str(" AND id != COALESCE(?, -1)");
    args.push(exclude_id.map(Value::Integer).unwrap_or(Value::Null));
    sql.push_str(" ORDER BY (solved_count + failed_count) ASC, RANDOM() LIMIT 1");

    conn.query_row(&sql, rusqlite::params_from_iter(args), map_puzzle_row)
        .optional()
        .map_err(Into::into)
}

fn map_puzzle_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<PuzzleRecord> {
    Ok(PuzzleRecord {
        id: r.get(0)?,
        puzzle_id: r.get(1)?,
        fen: r.get(2)?,
        moves_uci: r.get(3)?,
        needs_setup_move: r.get::<_, i64>(4)? != 0,
        rating: r.get(5)?,
        themes: r.get(6)?,
        source_file: r.get(7)?,
        solved_count: r.get::<_, i64>(8)?.max(0) as usize,
        failed_count: r.get::<_, i64>(9)?.max(0) as usize,
    })
}

fn map_profile_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<ProfileRecord> {
    let tier_str: String = r.get(6)?;
    Ok(ProfileRecord {
        id: r.get(0)?,
        platform: r.get(1)?,
        username: r.get(2)?,
        official_game_count: r.get::<_, i64>(3)?.max(0) as usize,
        computer_game_count: r.get::<_, i64>(4)?.max(0) as usize,
        imported_game_count: r.get::<_, i64>(5)?.max(0) as usize,
        tier: ReliabilityTier::from_str(&tier_str),
        last_synced_at: r.get(7)?,
        created_at: r.get(8)?,
    })
}

fn map_model_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<TrainedModelRecord> {
    Ok(TrainedModelRecord {
        id: r.get(0)?,
        profile_id: r.get(1)?,
        algorithm: r.get(2)?,
        feature_schema_version: r.get(3)?,
        include_computer: r.get::<_, i64>(4)? != 0,
        include_imported: r.get::<_, i64>(5)? != 0,
        train_games: r.get::<_, i64>(6)?.max(0) as usize,
        val_games: r.get::<_, i64>(7)?.max(0) as usize,
        test_games: r.get::<_, i64>(8)?.max(0) as usize,
        train_positions: r.get::<_, i64>(9)?.max(0) as usize,
        test_positions: r.get::<_, i64>(10)?.max(0) as usize,
        artifact_path: r.get(11)?,
        metrics_json: r.get(12)?,
        trained_at: r.get(13)?,
        is_active: r.get::<_, i64>(14)? != 0,
    })
}

fn compress_pgn(pgn: &str) -> AppResult<Vec<u8>> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(pgn.as_bytes())?;
    Ok(encoder.finish()?)
}

fn decompress_pgn(blob: &[u8]) -> AppResult<String> {
    let mut decoder = GzDecoder::new(blob);
    let mut out = String::new();
    decoder.read_to_string(&mut out)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_tiers_and_game_deduplication() {
        assert_eq!(ReliabilityTier::from_official_games(0), ReliabilityTier::Scarce);
        assert_eq!(ReliabilityTier::from_official_games(100), ReliabilityTier::Scarce);
        assert_eq!(ReliabilityTier::from_official_games(101), ReliabilityTier::Limited);
        assert_eq!(ReliabilityTier::from_official_games(500), ReliabilityTier::Limited);
        assert_eq!(ReliabilityTier::from_official_games(501), ReliabilityTier::Good);
        assert_eq!(ReliabilityTier::from_official_games(1499), ReliabilityTier::Good);
        assert_eq!(ReliabilityTier::from_official_games(1500), ReliabilityTier::Great);

        let db = Database::open_in_memory().unwrap();
        let prof = db
            .upsert_profile(Platform::Lichess, "TestPlayer", 750, 12, 4)
            .unwrap();
        assert_eq!(prof.tier, ReliabilityTier::Good);

        let game = NewGameRow {
            profile_id: prof.id,
            platform_game_id: Some("abc123".into()),
            canonical_hash: "hash_1".into(),
            source_category: SourceCategory::PlatformHuman,
            speed: Some("blitz".into()),
            rated: true,
            played_at: Some("2026-12-01T12:00:00Z".into()),
            player_color: "white".into(),
            result: "win".into(),
            player_elo: Some(1650),
            opponent_elo: Some(1640),
            eco_code: Some("C65".into()),
            opening_name: Some("Ruy Lopez: Berlin Defense".into()),
            ply_count: 42,
            has_evals: false,
            has_clocks: true,
            pgn_text: "1. e4 e5 2. Nf3 Nc6 3. Bb5 Nf6 1-0".into(),
            split_group: SplitGroup::Train,
        };
        let (ins1, dup1) = db.insert_games_batch(&[game.clone(), game]).unwrap();
        assert_eq!(ins1, 1);
        assert_eq!(dup1, 1);

        let loaded = db.load_games_for_profile(prof.id, false, false).unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].pgn_text, "1. e4 e5 2. Nf3 Nc6 3. Bb5 Nf6 1-0");
    }
}
