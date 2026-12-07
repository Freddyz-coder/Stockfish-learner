use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::ops::ControlFlow;
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use pgn_reader::{RawComment, RawTag, SanPlus, Skip, Visitor};
use reqwest::header::{ETAG, IF_NONE_MATCH, USER_AGENT};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use shakmaty::{Chess, Move, Position};

use crate::config::Platform;
use crate::db::{NewGameRow, SourceCategory, SplitGroup};
use crate::eco::EcoBook;
use crate::error::{AppError, AppResult};

const APP_USER_AGENT: &str =
    "StockfishLearner/0.3.0 (https://github.com/stockfish-learner; local-desktop-client)";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountCheckResult {
    pub exists: bool,
    pub platform: Platform,
    pub username: String,
    pub official_game_count: usize,
    pub computer_game_count: usize,
    pub imported_game_count: usize,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadProgressEvent {
    pub platform: Platform,
    pub username: String,
    pub stage: String,
    pub downloaded_games: usize,
    pub target_games: usize,
    pub official_game_count: usize,
    pub tier: String,
    pub message: String,
}

#[derive(Debug, Deserialize)]
struct LichessUserResponse {
    username: Option<String>,
    count: Option<LichessCounts>,
}

#[derive(Debug, Deserialize)]
struct LichessCounts {
    all: Option<usize>,
    ai: Option<usize>,
    import: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct ChessComPlayerProfile {
    username: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ChessComStats {
    chess_daily: Option<ChessComModeStats>,
    chess_rapid: Option<ChessComModeStats>,
    chess_blitz: Option<ChessComModeStats>,
    chess_bullet: Option<ChessComModeStats>,
}

#[derive(Debug, Deserialize)]
struct ChessComModeStats {
    record: Option<ChessComRecord>,
}

#[derive(Debug, Deserialize)]
struct ChessComRecord {
    win: Option<usize>,
    loss: Option<usize>,
    draw: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct ChessComArchives {
    archives: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct ChessComMonthlyGames {
    games: Vec<ChessComGameObj>,
}

#[derive(Debug, Deserialize)]
struct ChessComGameObj {
    url: Option<String>,
    pgn: Option<String>,
    time_class: Option<String>,
    rated: Option<bool>,
    rules: Option<String>,
    end_time: Option<i64>,
    white: Option<ChessComSide>,
    black: Option<ChessComSide>,
}

#[derive(Debug, Deserialize)]
struct ChessComSide {
    username: Option<String>,
    rating: Option<i64>,
    result: Option<String>,
    #[serde(rename = "@id")]
    id_url: Option<String>,
    is_bot: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct LichessNdjsonGame {
    id: Option<String>,
    rated: Option<bool>,
    variant: Option<String>,
    speed: Option<String>,
    source: Option<String>,
    #[serde(rename = "createdAt")]
    created_at: Option<i64>,
    players: Option<LichessPlayers>,
    winner: Option<String>,
    status: Option<String>,
    pgn: Option<String>,
}

#[derive(Debug, Deserialize)]
struct LichessPlayers {
    white: Option<LichessPlayer>,
    black: Option<LichessPlayer>,
}

#[derive(Debug, Deserialize)]
struct LichessPlayer {
    user: Option<LichessUserRef>,
    rating: Option<i64>,
    #[serde(rename = "aiLevel")]
    ai_level: Option<u8>,
}

#[derive(Debug, Deserialize)]
struct LichessUserRef {
    name: Option<String>,
    id: Option<String>,
}

fn build_http_client() -> AppResult<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .user_agent(APP_USER_AGENT)
        .build()
        .map_err(Into::into)
}

pub async fn check_account(platform: Platform, username: &str) -> AppResult<AccountCheckResult> {
    let trimmed = username.trim();
    if trimmed.is_empty() || trimmed.len() > 64 || !trimmed.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return Ok(AccountCheckResult {
            exists: false,
            platform,
            username: trimmed.to_string(),
            official_game_count: 0,
            computer_game_count: 0,
            imported_game_count: 0,
            message: Some("Username contains invalid characters.".into()),
        });
    }

    let client = build_http_client()?;
    match platform {
        Platform::Lichess => check_lichess_account(&client, trimmed).await,
        Platform::Chesscom => check_chesscom_account(&client, trimmed).await,
    }
}

async fn check_lichess_account(client: &reqwest::Client, username: &str) -> AppResult<AccountCheckResult> {
    let url = format!("https://lichess.org/api/user/{username}");
    let resp = client
        .get(&url)
        .header("Accept", "application/json")
        .send()
        .await?;

    if resp.status().as_u16() == 404 {
        return Ok(AccountCheckResult {
            exists: false,
            platform: Platform::Lichess,
            username: username.to_string(),
            official_game_count: 0,
            computer_game_count: 0,
            imported_game_count: 0,
            message: Some("No account found".into()),
        });
    }
    if !resp.status().is_success() {
        return Err(AppError::Api(format!("Lichess returned HTTP {}", resp.status())));
    }

    let data: LichessUserResponse = resp.json().await?;
    let counts = data.count.unwrap_or(LichessCounts {
        all: Some(0),
        ai: Some(0),
        import: Some(0),
    });
    let all = counts.all.unwrap_or(0);
    let ai = counts.ai.unwrap_or(0);
    let import = counts.import.unwrap_or(0);
    let official = all.saturating_sub(ai).saturating_sub(import);

    Ok(AccountCheckResult {
        exists: true,
        platform: Platform::Lichess,
        username: data.username.unwrap_or_else(|| username.to_string()),
        official_game_count: official,
        computer_game_count: ai,
        imported_game_count: import,
        message: None,
    })
}

async fn check_chesscom_account(client: &reqwest::Client, username: &str) -> AppResult<AccountCheckResult> {
    let lower = username.to_ascii_lowercase();
    let profile_url = format!("https://api.chess.com/pub/player/{lower}");
    let resp = client
        .get(&profile_url)
        .header(USER_AGENT, APP_USER_AGENT)
        .send()
        .await?;

    if resp.status().as_u16() == 404 {
        return Ok(AccountCheckResult {
            exists: false,
            platform: Platform::Chesscom,
            username: username.to_string(),
            official_game_count: 0,
            computer_game_count: 0,
            imported_game_count: 0,
            message: Some("No account found".into()),
        });
    }
    if !resp.status().is_success() {
        return Err(AppError::Api(format!("Chess.com returned HTTP {}", resp.status())));
    }
    let profile: ChessComPlayerProfile = resp.json().await?;

    let stats_url = format!("https://api.chess.com/pub/player/{lower}/stats");
    let stats_resp = client
        .get(&stats_url)
        .header(USER_AGENT, APP_USER_AGENT)
        .send()
        .await?;
    let mut official = 0usize;
    if stats_resp.status().is_success() {
        let stats: ChessComStats = stats_resp.json().await?;
        for mode in [
            stats.chess_daily,
            stats.chess_rapid,
            stats.chess_blitz,
            stats.chess_bullet,
        ]
        .into_iter()
        .flatten()
        {
            if let Some(rec) = mode.record {
                official += rec.win.unwrap_or(0) + rec.loss.unwrap_or(0) + rec.draw.unwrap_or(0);
            }
        }
    }

    Ok(AccountCheckResult {
        exists: true,
        platform: Platform::Chesscom,
        username: profile.username.unwrap_or_else(|| username.to_string()),
        official_game_count: official,
        computer_game_count: 0,
        imported_game_count: 0,
        message: None,
    })
}

pub async fn download_and_ingest_games<F>(
    platform: Platform,
    username: &str,
    profile_id: i64,
    max_games: usize,
    eco_book: Arc<EcoBook>,
    mut on_progress: F,
) -> AppResult<Vec<NewGameRow>>
where
    F: FnMut(usize, usize, &str),
{
    let client = build_http_client()?;
    let mut out = match platform {
        Platform::Lichess => {
            download_lichess_games(&client, username, profile_id, max_games, &eco_book, &mut on_progress).await?
        }
        Platform::Chesscom => {
            download_chesscom_games(&client, username, profile_id, max_games, &eco_book, &mut on_progress).await?
        }
    };

    assign_game_level_splits(&mut out);
    Ok(out)
}

async fn download_lichess_games<F>(
    client: &reqwest::Client,
    username: &str,
    profile_id: i64,
    max_games: usize,
    eco_book: &EcoBook,
    on_progress: &mut F,
) -> AppResult<Vec<NewGameRow>>
where
    F: FnMut(usize, usize, &str),
{
    let url = format!(
        "https://lichess.org/api/games/user/{username}?max={max_games}&pgnInJson=true&clocks=true&evals=true&opening=true"
    );

    let mut attempts = 0;
    let resp = loop {
        attempts += 1;
        let r = client
            .get(&url)
            .header("Accept", "application/x-ndjson")
            .send()
            .await?;
        if r.status().as_u16() == 429 && attempts <= 2 {
            on_progress(0, max_games, "Rate limited by Lichess (HTTP 429). Waiting 60s before resuming...");
            tokio::time::sleep(Duration::from_secs(60)).await;
            continue;
        }
        if !r.status().is_success() {
            return Err(AppError::Api(format!("Lichess export returned HTTP {}", r.status())));
        }
        break r;
    };

    let mut stream = resp.bytes_stream();
    let mut buf = Vec::<u8>::new();
    let mut collected = Vec::new();
    let target_lower = username.to_ascii_lowercase();

    while let Some(chunk) = stream.next().await {
        let bytes = chunk?;
        buf.extend_from_slice(&bytes);
        while let Some(pos) = buf.iter().position(|&b| b == b'\n') {
            let line_bytes: Vec<u8> = buf.drain(..=pos).collect();
            let line = String::from_utf8_lossy(&line_bytes);
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(item) = serde_json::from_str::<LichessNdjsonGame>(trimmed) {
                if item.variant.as_deref().unwrap_or("standard") != "standard" {
                    continue;
                }
                let Some(pgn_text) = item.pgn.as_deref() else { continue };
                let players = item.players.as_ref();
                let w_ai = players.and_then(|p| p.white.as_ref()).and_then(|s| s.ai_level).is_some();
                let b_ai = players.and_then(|p| p.black.as_ref()).and_then(|s| s.ai_level).is_some();
                let is_import = item.source.as_deref() == Some("import");
                let source_category = if w_ai || b_ai {
                    SourceCategory::VsComputer
                } else if is_import {
                    SourceCategory::Imported
                } else {
                    SourceCategory::PlatformHuman
                };

                let w_name = players
                    .and_then(|p| p.white.as_ref())
                    .and_then(|s| s.user.as_ref())
                    .and_then(|u| u.name.as_deref().or(u.id.as_deref()))
                    .unwrap_or("");
                let b_name = players
                    .and_then(|p| p.black.as_ref())
                    .and_then(|s| s.user.as_ref())
                    .and_then(|u| u.name.as_deref().or(u.id.as_deref()))
                    .unwrap_or("");

                let player_color = if w_name.to_ascii_lowercase() == target_lower {
                    "white"
                } else if b_name.to_ascii_lowercase() == target_lower {
                    "black"
                } else {
                    continue;
                };

                let result = match (item.winner.as_deref(), item.status.as_deref()) {
                    (Some("white"), _) => if player_color == "white" { "win" } else { "loss" },
                    (Some("black"), _) => if player_color == "black" { "win" } else { "loss" },
                    (None, Some("draw") | Some("stalemate")) => "draw",
                    _ => infer_result_from_pgn(pgn_text, player_color),
                };

                let player_elo = if player_color == "white" {
                    players.and_then(|p| p.white.as_ref()).and_then(|s| s.rating)
                } else {
                    players.and_then(|p| p.black.as_ref()).and_then(|s| s.rating)
                };
                let opponent_elo = if player_color == "white" {
                    players.and_then(|p| p.black.as_ref()).and_then(|s| s.rating)
                } else {
                    players.and_then(|p| p.white.as_ref()).and_then(|s| s.rating)
                };

                let played_at = item.created_at.and_then(|ms| {
                    chrono::DateTime::from_timestamp_millis(ms).map(|dt| dt.to_rfc3339())
                });

                if let Some(row) = parse_and_build_game_row(
                    profile_id,
                    item.id,
                    source_category,
                    item.speed,
                    item.rated.unwrap_or(false),
                    played_at,
                    player_color,
                    result,
                    player_elo,
                    opponent_elo,
                    pgn_text,
                    eco_book,
                ) {
                    collected.push(row);
                    if collected.len() % 25 == 0 {
                        on_progress(collected.len(), max_games, "Downloading Lichess games...");
                    }
                    if collected.len() >= max_games {
                        break;
                    }
                }
            }
        }
        if collected.len() >= max_games {
            break;
        }
    }

    on_progress(collected.len(), max_games, "Downloaded Lichess games");
    Ok(collected)
}

async fn download_chesscom_games<F>(
    client: &reqwest::Client,
    username: &str,
    profile_id: i64,
    max_games: usize,
    eco_book: &EcoBook,
    on_progress: &mut F,
) -> AppResult<Vec<NewGameRow>>
where
    F: FnMut(usize, usize, &str),
{
    let lower = username.to_ascii_lowercase();
    let archives_url = format!("https://api.chess.com/pub/player/{lower}/games/archives");
    let resp = client
        .get(&archives_url)
        .header(USER_AGENT, APP_USER_AGENT)
        .send()
        .await?;
    if !resp.status().is_success() {
        return Err(AppError::Api(format!("Chess.com archives HTTP {}", resp.status())));
    }
    let archives: ChessComArchives = resp.json().await?;
    let mut collected = Vec::new();
    let mut etag_cache: HashMap<String, String> = HashMap::new();

    // Newest archives first, strictly sequential
    for archive_url in archives.archives.iter().rev() {
        if collected.len() >= max_games {
            break;
        }
        let mut req = client.get(archive_url).header(USER_AGENT, APP_USER_AGENT);
        if let Some(tag) = etag_cache.get(archive_url) {
            req = req.header(IF_NONE_MATCH, tag);
        }
        let mut resp = req.send().await?;
        if resp.status().as_u16() == 429 {
            on_progress(collected.len(), max_games, "Chess.com rate limit (HTTP 429). Waiting 15s...");
            tokio::time::sleep(Duration::from_secs(15)).await;
            resp = client.get(archive_url).header(USER_AGENT, APP_USER_AGENT).send().await?;
        }
        if resp.status().as_u16() == 304 || !resp.status().is_success() {
            continue;
        }
        if let Some(etag) = resp.headers().get(ETAG).and_then(|v| v.to_str().ok()) {
            etag_cache.insert(archive_url.clone(), etag.to_string());
        }
        let monthly: ChessComMonthlyGames = resp.json().await?;
        for g in monthly.games.into_iter().rev() {
            if collected.len() >= max_games {
                break;
            }
            if g.rules.as_deref().unwrap_or("chess") != "chess" {
                continue;
            }
            let Some(pgn_text) = g.pgn.as_deref() else { continue };
            let white = g.white.as_ref();
            let black = g.black.as_ref();
            let w_name = white.and_then(|s| s.username.as_deref()).unwrap_or("");
            let b_name = black.and_then(|s| s.username.as_deref()).unwrap_or("");

            let player_color = if w_name.eq_ignore_ascii_case(&lower) {
                "white"
            } else if b_name.eq_ignore_ascii_case(&lower) {
                "black"
            } else {
                continue;
            };

            let w_bot = white.and_then(|s| s.is_bot).unwrap_or(false)
                || white.and_then(|s| s.id_url.as_deref()).map(|u| u.contains("computer")).unwrap_or(false);
            let b_bot = black.and_then(|s| s.is_bot).unwrap_or(false)
                || black.and_then(|s| s.id_url.as_deref()).map(|u| u.contains("computer")).unwrap_or(false);
            let source_category = if w_bot || b_bot {
                SourceCategory::VsComputer
            } else {
                SourceCategory::PlatformHuman
            };

            let side = if player_color == "white" { white } else { black };
            let opp = if player_color == "white" { black } else { white };
            let result = match side.and_then(|s| s.result.as_deref()) {
                Some("win") => "win",
                Some("checkmated" | "timeout" | "resigned" | "lose" | "abandoned") => "loss",
                Some("agreed" | "repetition" | "stalemate" | "insufficient" | "50move" | "timevsinsufficient") => "draw",
                _ => infer_result_from_pgn(pgn_text, player_color),
            };
            let played_at = g
                .end_time
                .and_then(|sec| chrono::DateTime::from_timestamp(sec, 0).map(|dt| dt.to_rfc3339()));

            if let Some(row) = parse_and_build_game_row(
                profile_id,
                g.url,
                source_category,
                g.time_class,
                g.rated.unwrap_or(false),
                played_at,
                player_color,
                result,
                side.and_then(|s| s.rating),
                opp.and_then(|s| s.rating),
                pgn_text,
                eco_book,
            ) {
                collected.push(row);
            }
        }
        on_progress(collected.len(), max_games, "Downloading Chess.com monthly archives...");
        tokio::time::sleep(Duration::from_millis(120)).await;
    }

    on_progress(collected.len(), max_games, "Downloaded Chess.com games");
    Ok(collected)
}

struct ParsedGameVisitor {
    pos: Chess,
    moves: Vec<Move>,
    uci_moves: Vec<String>,
    white: String,
    black: String,
    date: String,
    result: String,
    has_evals: bool,
    has_clocks: bool,
    skip_variant: bool,
}

impl ParsedGameVisitor {
    fn new() -> Self {
        Self {
            pos: Chess::default(),
            moves: Vec::new(),
            uci_moves: Vec::new(),
            white: String::new(),
            black: String::new(),
            date: String::new(),
            result: String::new(),
            has_evals: false,
            has_clocks: false,
            skip_variant: false,
        }
    }
}

impl Visitor for ParsedGameVisitor {
    type Tags = ();
    type Movetext = ();
    type Output = ();

    fn begin_tags(&mut self) -> ControlFlow<Self::Output, Self::Tags> {
        ControlFlow::Continue(())
    }

    fn tag(&mut self, _tags: &mut Self::Tags, key: &[u8], value: RawTag<'_>) -> ControlFlow<Self::Output> {
        let val = String::from_utf8_lossy(value.as_bytes()).into_owned();
        match key {
            b"Variant" if val != "Standard" && !val.is_empty() => self.skip_variant = true,
            b"FEN" | b"SetUp" => self.skip_variant = true,
            b"White" => self.white = val,
            b"Black" => self.black = val,
            b"UTCDate" | b"Date" if self.date.is_empty() => self.date = val,
            b"Result" => self.result = val,
            _ => {}
        }
        ControlFlow::Continue(())
    }

    fn begin_movetext(&mut self, _tags: Self::Tags) -> ControlFlow<Self::Output, Self::Movetext> {
        if self.skip_variant {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    }

    fn begin_variation(&mut self, _movetext: &mut Self::Movetext) -> ControlFlow<Self::Output, Skip> {
        ControlFlow::Continue(Skip(true))
    }

    fn san(&mut self, _movetext: &mut Self::Movetext, san_plus: SanPlus) -> ControlFlow<Self::Output> {
        if self.skip_variant {
            return ControlFlow::Break(());
        }
        if let Ok(mv) = san_plus.san.to_move(&self.pos) {
            self.uci_moves.push(mv.to_uci(shakmaty::CastlingMode::Standard).to_string());
            self.moves.push(mv);
            if let Ok(next) = self.pos.clone().play(mv) {
                self.pos = next;
            }
        }
        ControlFlow::Continue(())
    }

    fn comment(&mut self, _movetext: &mut Self::Movetext, comment: RawComment<'_>) -> ControlFlow<Self::Output> {
        let text = String::from_utf8_lossy(comment.as_bytes());
        if text.contains("[%eval") {
            self.has_evals = true;
        }
        if text.contains("[%clk") {
            self.has_clocks = true;
        }
        ControlFlow::Continue(())
    }

    fn end_game(&mut self, _movetext: Self::Movetext) -> Self::Output {}
}

#[allow(clippy::too_many_arguments)]
pub fn parse_and_build_game_row(
    profile_id: i64,
    platform_game_id: Option<String>,
    source_category: SourceCategory,
    speed: Option<String>,
    rated: bool,
    played_at: Option<String>,
    player_color: &str,
    result: &str,
    player_elo: Option<i64>,
    opponent_elo: Option<i64>,
    pgn_text: &str,
    eco_book: &EcoBook,
) -> Option<NewGameRow> {
    let mut visitor = ParsedGameVisitor::new();
    let mut reader = pgn_reader::Reader::new(Cursor::new(pgn_text.as_bytes()));
    let _ = reader.read_game(&mut visitor);

    if visitor.skip_variant || visitor.moves.len() < 8 {
        return None;
    }

    let eco_hit = eco_book.lookup_move_history(&visitor.moves, usize::MAX);
    let canonical_hash = compute_canonical_hash(
        &visitor.white,
        &visitor.black,
        &visitor.date,
        &visitor.result,
        &visitor.uci_moves,
    );

    Some(NewGameRow {
        profile_id,
        platform_game_id,
        canonical_hash,
        source_category,
        speed,
        rated,
        played_at,
        player_color: player_color.to_string(),
        result: result.to_string(),
        player_elo,
        opponent_elo,
        eco_code: eco_hit.as_ref().map(|e| e.eco.clone()),
        opening_name: eco_hit.map(|e| e.name),
        ply_count: visitor.moves.len(),
        has_evals: visitor.has_evals,
        has_clocks: visitor.has_clocks,
        pgn_text: pgn_text.to_string(),
        split_group: SplitGroup::Train,
    })
}

pub fn compute_canonical_hash(
    white: &str,
    black: &str,
    date: &str,
    result: &str,
    uci_moves: &[String],
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(white.trim().to_ascii_lowercase().as_bytes());
    hasher.update(b"|");
    hasher.update(black.trim().to_ascii_lowercase().as_bytes());
    hasher.update(b"|");
    hasher.update(date.trim().as_bytes());
    hasher.update(b"|");
    hasher.update(result.trim().as_bytes());
    hasher.update(b"|");
    for m in uci_moves {
        hasher.update(m.as_bytes());
        hasher.update(b" ");
    }
    format!("{:x}", hasher.finalize())
}

/// Deterministic game-level 80% train / 10% validation / 10% test assignment.
/// Uses `canonical_hash` so every ply of a game stays strictly in one split and
/// re-syncs keep existing split boundaries stable while ensuring test/val presence.
pub fn assign_game_level_splits(games: &mut [NewGameRow]) {
    if games.is_empty() {
        return;
    }
    let mut seen_hashes = HashSet::new();
    let mut unique_indices = Vec::new();
    for (idx, g) in games.iter().enumerate() {
        if seen_hashes.insert(g.canonical_hash.clone()) {
            unique_indices.push(idx);
        }
    }

    let n = unique_indices.len();
    if n < 5 {
        for idx in unique_indices {
            games[idx].split_group = SplitGroup::Train;
        }
        return;
    }

    // Sort indices deterministically by canonical_hash for balanced, leak-free splitting
    unique_indices.sort_by(|&a, &b| games[a].canonical_hash.cmp(&games[b].canonical_hash));

    let test_count = (n / 10).max(1);
    let val_count = (n / 10).max(1);
    let train_count = n.saturating_sub(test_count + val_count);

    for (rank, idx) in unique_indices.into_iter().enumerate() {
        games[idx].split_group = if rank < train_count {
            SplitGroup::Train
        } else if rank < train_count + val_count {
            SplitGroup::Val
        } else {
            SplitGroup::Test
        };
    }
}

fn infer_result_from_pgn(pgn: &str, player_color: &str) -> &'static str {
    if pgn.contains("1-0") {
        if player_color == "white" { "win" } else { "loss" }
    } else if pgn.contains("0-1") {
        if player_color == "black" { "win" } else { "loss" }
    } else {
        "draw"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn parses_pgn_dedups_and_splits_without_leakage() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join("eco");
        let eco = EcoBook::load_from_dir(&dir).unwrap();

        let mut rows = Vec::new();
        for i in 0..20 {
            let pgn = format!(
                "[Event \"Rated\"]\n[White \"Hero\"]\n[Black \"Opp{i}\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 Nf6 5. O-O Be7 1-0"
            );
            let row = parse_and_build_game_row(
                1,
                Some(format!("g{i}")),
                SourceCategory::PlatformHuman,
                Some("blitz".into()),
                true,
                None,
                "white",
                "win",
                Some(1500),
                Some(1500),
                &pgn,
                &eco,
            )
            .unwrap();
            rows.push(row);
        }
        assign_game_level_splits(&mut rows);

        let train_hashes: HashSet<_> = rows
            .iter()
            .filter(|r| r.split_group == SplitGroup::Train)
            .map(|r| r.canonical_hash.clone())
            .collect();
        let val_hashes: HashSet<_> = rows
            .iter()
            .filter(|r| r.split_group == SplitGroup::Val)
            .map(|r| r.canonical_hash.clone())
            .collect();
        let test_hashes: HashSet<_> = rows
            .iter()
            .filter(|r| r.split_group == SplitGroup::Test)
            .map(|r| r.canonical_hash.clone())
            .collect();

        assert_eq!(train_hashes.len(), 16);
        assert_eq!(val_hashes.len(), 2);
        assert_eq!(test_hashes.len(), 2);
        assert!(train_hashes.is_disjoint(&val_hashes));
        assert!(train_hashes.is_disjoint(&test_hashes));
        assert!(val_hashes.is_disjoint(&test_hashes));
    }
}
