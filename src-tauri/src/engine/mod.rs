use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use shakmaty::{fen::Fen, uci::UciMove, CastlingMode, Chess, EnPassantMode, Position};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::{Mutex, Notify};

use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineStatus {
    pub found: bool,
    pub binary_path: Option<String>,
    pub engine_name: Option<String>,
    pub is_stockfish_19: bool,
    pub version_warning: Option<String>,
    pub uci_elo_min: u32,
    pub uci_elo_max: u32,
    pub supports_limit_strength: bool,
    pub supports_multipv: bool,
    pub searched_paths: Vec<String>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CandidateEval {
    pub uci: String,
    pub depth: u32,
    pub multipv: usize,
    pub score_cp: i32,
    pub mate_in: Option<i32>,
    pub pv: Vec<String>,
}

#[derive(Debug, Clone)]
struct DiscoveredCapabilities {
    engine_name: Option<String>,
    uci_elo_min: u32,
    uci_elo_max: u32,
    supports_limit_strength: bool,
    supports_multipv: bool,
}

struct RunningEngine {
    binary_path: PathBuf,
    child: Child,
    stdin: Arc<Mutex<ChildStdin>>,
    stdout: BufReader<ChildStdout>,
    caps: DiscoveredCapabilities,
}

pub struct EngineManager {
    process: Mutex<Option<RunningEngine>>,
    active_stdin: Mutex<Option<Arc<Mutex<ChildStdin>>>>,
    stop_notify: Arc<Notify>,
    last_error: Mutex<Option<String>>,
}

impl EngineManager {
    pub fn new() -> Self {
        Self {
            process: Mutex::new(None),
            active_stdin: Mutex::new(None),
            stop_notify: Arc::new(Notify::new()),
            last_error: Mutex::new(None),
        }
    }

    pub fn candidate_search_paths(
        custom_path: Option<&str>,
        allow_system: bool,
        data_stockfish_dir: &Path,
    ) -> Vec<PathBuf> {
        let mut dirs_or_files = Vec::new();
        if let Some(custom) = custom_path {
            let trimmed = custom.trim();
            if !trimmed.is_empty() {
                dirs_or_files.push(PathBuf::from(trimmed));
            }
        }
        if let Ok(cwd) = std::env::current_dir() {
            dirs_or_files.push(cwd.join("stockfish"));
            if let Some(parent) = cwd.parent() {
                dirs_or_files.push(parent.join("stockfish"));
            }
        }
        let manifest_stockfish = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .map(|p| p.join("stockfish"));
        if let Some(ms) = manifest_stockfish {
            dirs_or_files.push(ms);
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(exe_dir) = exe.parent() {
                dirs_or_files.push(exe_dir.join("stockfish"));
            }
        }
        dirs_or_files.push(data_stockfish_dir.to_path_buf());
        if allow_system {
            dirs_or_files.push(PathBuf::from("/usr/bin/stockfish"));
            dirs_or_files.push(PathBuf::from("/usr/local/bin/stockfish"));
        }

        // Deduplicate preserving priority order
        let mut deduped = Vec::new();
        for p in dirs_or_files {
            if !deduped.contains(&p) {
                deduped.push(p);
            }
        }
        deduped
    }

    pub fn find_binary(
        custom_path: Option<&str>,
        allow_system: bool,
        data_stockfish_dir: &Path,
    ) -> (Option<PathBuf>, Vec<String>) {
        let candidates = Self::candidate_search_paths(custom_path, allow_system, data_stockfish_dir);
        let searched_paths: Vec<String> = candidates
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();

        for path in candidates {
            if path.is_file() && is_executable(&path) {
                return (Some(path), searched_paths);
            }
            if path.is_dir() {
                if let Some(found) = find_stockfish_in_dir(&path) {
                    return (Some(found), searched_paths);
                }
            }
        }
        (None, searched_paths)
    }

    pub async fn probe_status(
        &self,
        custom_path: Option<&str>,
        allow_system: bool,
        data_stockfish_dir: &Path,
    ) -> EngineStatus {
        let (binary_opt, searched_paths) =
            Self::find_binary(custom_path, allow_system, data_stockfish_dir);
        let last_err = self.last_error.lock().await.clone();

        let Some(binary_path) = binary_opt else {
            return EngineStatus {
                found: false,
                binary_path: None,
                engine_name: None,
                is_stockfish_19: false,
                version_warning: None,
                uci_elo_min: 1320,
                uci_elo_max: 3190,
                supports_limit_strength: false,
                supports_multipv: false,
                searched_paths,
                last_error: last_err,
            };
        };

        match self.ensure_started(&binary_path).await {
            Ok(caps) => {
                let name = caps.engine_name.clone();
                let is_sf19 = name
                    .as_deref()
                    .map(|n| n.to_lowercase().contains("stockfish 19"))
                    .unwrap_or(false);
                let version_warning = if is_sf19 {
                    None
                } else {
                    Some(format!(
                        "Detected '{}', which does not report Stockfish 19. Standard UCI commands will still be attempted.",
                        name.as_deref().unwrap_or("unknown UCI engine")
                    ))
                };
                EngineStatus {
                    found: true,
                    binary_path: Some(binary_path.to_string_lossy().into_owned()),
                    engine_name: name,
                    is_stockfish_19: is_sf19,
                    version_warning,
                    uci_elo_min: caps.uci_elo_min,
                    uci_elo_max: caps.uci_elo_max,
                    supports_limit_strength: caps.supports_limit_strength,
                    supports_multipv: caps.supports_multipv,
                    searched_paths,
                    last_error: self.last_error.lock().await.clone(),
                }
            }
            Err(err) => {
                *self.last_error.lock().await = Some(err.to_string());
                EngineStatus {
                    found: false,
                    binary_path: Some(binary_path.to_string_lossy().into_owned()),
                    engine_name: None,
                    is_stockfish_19: false,
                    version_warning: None,
                    uci_elo_min: 1320,
                    uci_elo_max: 3190,
                    supports_limit_strength: false,
                    supports_multipv: false,
                    searched_paths,
                    last_error: Some(err.to_string()),
                }
            }
        }
    }

    async fn ensure_started(&self, binary_path: &Path) -> AppResult<DiscoveredCapabilities> {
        let mut proc_guard = self.process.lock().await;
        if let Some(running) = proc_guard.as_mut() {
            let path_matches = running.binary_path == binary_path;
            let alive = running.child.try_wait().ok().flatten().is_none();
            if path_matches && alive {
                return Ok(running.caps.clone());
            }
            let _ = running.child.kill().await;
            *proc_guard = None;
            *self.active_stdin.lock().await = None;
        }

        let running = spawn_and_handshake(binary_path).await?;
        let caps = running.caps.clone();
        *self.active_stdin.lock().await = Some(running.stdin.clone());
        *proc_guard = Some(running);
        Ok(caps)
    }

    pub async fn force_restart(
        &self,
        custom_path: Option<&str>,
        allow_system: bool,
        data_stockfish_dir: &Path,
    ) -> AppResult<EngineStatus> {
        {
            let mut proc_guard = self.process.lock().await;
            if let Some(mut running) = proc_guard.take() {
                let _ = running.child.kill().await;
            }
            *self.active_stdin.lock().await = None;
        }
        *self.last_error.lock().await = None;
        Ok(self
            .probe_status(custom_path, allow_system, data_stockfish_dir)
            .await)
    }

    pub async fn stop_search(&self) -> AppResult<()> {
        self.stop_notify.notify_waiters();
        if let Some(stdin) = self.active_stdin.lock().await.clone() {
            let mut writer = stdin.lock().await;
            let _ = writer.write_all(b"stop\n").await;
            let _ = writer.flush().await;
        }
        Ok(())
    }

    pub async fn new_game(
        &self,
        custom_path: Option<&str>,
        allow_system: bool,
        data_stockfish_dir: &Path,
    ) -> AppResult<()> {
        let (binary_opt, _) = Self::find_binary(custom_path, allow_system, data_stockfish_dir);
        let Some(binary_path) = binary_opt else {
            return Ok(());
        };
        let _ = self.ensure_started(&binary_path).await?;
        let mut proc_guard = self.process.lock().await;
        if let Some(running) = proc_guard.as_mut() {
            send_cmd(&running.stdin, "ucinewgame").await?;
            wait_readyok(running, Duration::from_secs(5)).await?;
        }
        Ok(())
    }

    /// Evaluates legal moves in `fen` at `depth`, optionally restricted to `searchmoves`.
    /// Validates FEN and moves through `shakmaty` before sending anything to Stockfish 19.
    pub async fn evaluate_position(
        &self,
        custom_path: Option<&str>,
        allow_system: bool,
        data_stockfish_dir: &Path,
        fen: &str,
        depth: u32,
        multipv: usize,
        searchmoves: Option<&[String]>,
        limit_strength: bool,
        uci_elo: u32,
    ) -> AppResult<Vec<CandidateEval>> {
        let pos = validate_fen(fen)?;
        let legal_moves = pos.legal_moves();
        if legal_moves.is_empty() {
            return Err(AppError::Chess("Position has no legal moves".into()));
        }

        let validated_searchmoves = if let Some(moves) = searchmoves {
            let mut list = Vec::with_capacity(moves.len());
            for uci_str in moves {
                let parsed: UciMove = uci_str
                    .parse()
                    .map_err(|_| AppError::Chess(format!("Invalid UCI move: {uci_str}")))?;
                parsed
                    .to_move(&pos)
                    .map_err(|_| AppError::Chess(format!("Illegal move for FEN: {uci_str}")))?;
                list.push(uci_str.clone());
            }
            Some(list)
        } else {
            None
        };

        let (binary_opt, _) = Self::find_binary(custom_path, allow_system, data_stockfish_dir);
        let binary_path = binary_opt.ok_or_else(|| {
            AppError::NotFound("Stockfish binary not found in the stockfish folder".into())
        })?;

        let canonical_fen = Fen::from_position(&pos, EnPassantMode::Legal).to_string();
        let target_multipv = match &validated_searchmoves {
            Some(sm) if !sm.is_empty() => multipv.clamp(1, sm.len()),
            _ => multipv.clamp(1, legal_moves.len().min(500)),
        };

        // Run with one automatic crash-recovery retry if Stockfish dies mid-search
        for attempt in 0..2 {
            let caps = self.ensure_started(&binary_path).await?;
            let result = {
                let mut proc_guard = self.process.lock().await;
                let running = proc_guard
                    .as_mut()
                    .ok_or_else(|| AppError::Engine("Engine failed to start".into()))?;
                run_search_inner(
                    running,
                    &caps,
                    &canonical_fen,
                    depth.clamp(1, 99),
                    target_multipv,
                    validated_searchmoves.as_deref(),
                    limit_strength,
                    uci_elo,
                )
                .await
            };

            match result {
                Ok(evals) => {
                    *self.last_error.lock().await = None;
                    return Ok(evals);
                }
                Err(err) => {
                    *self.last_error.lock().await = Some(err.to_string());
                    let mut proc_guard = self.process.lock().await;
                    if let Some(mut dead) = proc_guard.take() {
                        let _ = dead.child.kill().await;
                    }
                    *self.active_stdin.lock().await = None;
                    if attempt == 1 {
                        return Err(err);
                    }
                }
            }
        }

        Err(AppError::Engine("Engine search failed after restart".into()))
    }
}

async fn run_search_inner(
    running: &mut RunningEngine,
    caps: &DiscoveredCapabilities,
    canonical_fen: &str,
    depth: u32,
    multipv: usize,
    searchmoves: Option<&[String]>,
    limit_strength: bool,
    uci_elo: u32,
) -> AppResult<Vec<CandidateEval>> {
    if caps.supports_multipv {
        send_cmd(
            &running.stdin,
            &format!("setoption name MultiPV value {multipv}"),
        )
        .await?;
    }
    if caps.supports_limit_strength {
        if limit_strength {
            let clamped_elo = uci_elo.clamp(caps.uci_elo_min, caps.uci_elo_max);
            send_cmd(&running.stdin, "setoption name UCI_LimitStrength value true").await?;
            send_cmd(
                &running.stdin,
                &format!("setoption name UCI_Elo value {clamped_elo}"),
            )
            .await?;
        } else {
            send_cmd(
                &running.stdin,
                "setoption name UCI_LimitStrength value false",
            )
            .await?;
        }
    }

    wait_readyok(running, Duration::from_secs(5)).await?;
    send_cmd(&running.stdin, &format!("position fen {canonical_fen}")).await?;

    let go_cmd = match searchmoves {
        Some(moves) if !moves.is_empty() => {
            format!("go depth {depth} searchmoves {}", moves.join(" "))
        }
        _ => format!("go depth {depth}"),
    };
    send_cmd(&running.stdin, &go_cmd).await?;

    let mut by_multipv: BTreeMap<usize, CandidateEval> = BTreeMap::new();
    let mut bestmove_uci: Option<String> = None;
    let mut line = String::new();
    let timeout = Duration::from_secs(180);

    loop {
        line.clear();
        let read_res = tokio::time::timeout(timeout, running.stdout.read_line(&mut line)).await;
        match read_res {
            Ok(Ok(0)) => {
                return Err(AppError::Engine(
                    "Stockfish process terminated unexpectedly (EOF)".into(),
                ));
            }
            Ok(Ok(_)) => {
                let trimmed = line.trim();
                if trimmed.contains("CRITICAL ERROR") {
                    return Err(AppError::Engine(trimmed.to_string()));
                }
                if trimmed.starts_with("info ") {
                    if let Some(parsed) = parse_info_line(trimmed) {
                        let slot = by_multipv.entry(parsed.multipv).or_insert_with(|| parsed.clone());
                        if parsed.depth >= slot.depth {
                            *slot = parsed;
                        }
                    }
                } else if let Some(rest) = trimmed.strip_prefix("bestmove ") {
                    let mv = rest.split_whitespace().next().unwrap_or("");
                    if !mv.is_empty() && mv != "(none)" {
                        bestmove_uci = Some(mv.to_string());
                    }
                    break;
                }
            }
            Ok(Err(io_err)) => return Err(AppError::Io(io_err)),
            Err(_) => {
                let _ = send_cmd(&running.stdin, "stop").await;
                return Err(AppError::Engine("Stockfish search timed out".into()));
            }
        }
    }

    let mut out: Vec<CandidateEval> = by_multipv.into_values().collect();
    if out.is_empty() {
        if let Some(bm) = bestmove_uci {
            out.push(CandidateEval {
                uci: bm.clone(),
                depth,
                multipv: 1,
                score_cp: 0,
                mate_in: None,
                pv: vec![bm],
            });
        }
    } else if let Some(bm) = bestmove_uci {
        if !out.iter().any(|c| c.uci == bm) {
            out.insert(
                0,
                CandidateEval {
                    uci: bm.clone(),
                    depth,
                    multipv: 1,
                    score_cp: out.first().map(|c| c.score_cp).unwrap_or(0),
                    mate_in: None,
                    pv: vec![bm],
                },
            );
        }
    }
    Ok(out)
}

async fn spawn_and_handshake(binary_path: &Path) -> AppResult<RunningEngine> {
    let mut cmd = Command::new(binary_path);
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = cmd.spawn().map_err(|e| {
        AppError::Engine(format!(
            "Failed to launch '{}': {e}",
            binary_path.display()
        ))
    })?;

    let stdin = Arc::new(Mutex::new(
        child
            .stdin
            .take()
            .ok_or_else(|| AppError::Engine("Failed to open engine stdin".into()))?,
    ));
    let stdout = BufReader::new(
        child
            .stdout
            .take()
            .ok_or_else(|| AppError::Engine("Failed to open engine stdout".into()))?,
    );

    send_cmd(&stdin, "uci").await?;

    let mut engine_name = None;
    let mut uci_elo_min = 1320u32;
    let mut uci_elo_max = 3190u32;
    let mut supports_limit_strength = false;
    let mut supports_multipv = false;

    let mut running = RunningEngine {
        binary_path: binary_path.to_path_buf(),
        child,
        stdin,
        stdout,
        caps: DiscoveredCapabilities {
            engine_name: None,
            uci_elo_min,
            uci_elo_max,
            supports_limit_strength,
            supports_multipv,
        },
    };

    let mut line = String::new();
    let deadline = Duration::from_secs(5);
    loop {
        line.clear();
        let bytes = tokio::time::timeout(deadline, running.stdout.read_line(&mut line))
            .await
            .map_err(|_| AppError::Engine("Timed out waiting for UCI handshake".into()))??;
        if bytes == 0 {
            return Err(AppError::Engine(
                "Engine exited before completing UCI handshake".into(),
            ));
        }
        let trimmed = line.trim();
        if trimmed.contains("CRITICAL ERROR") {
            return Err(AppError::Engine(trimmed.to_string()));
        }
        if let Some(name) = trimmed.strip_prefix("id name ") {
            engine_name = Some(name.trim().to_string());
        } else if trimmed.starts_with("option name MultiPV ") {
            supports_multipv = true;
        } else if trimmed.starts_with("option name UCI_LimitStrength ") {
            supports_limit_strength = true;
        } else if trimmed.starts_with("option name UCI_Elo ") {
            if let Some((min_v, max_v)) = parse_uci_spin_bounds(trimmed) {
                uci_elo_min = min_v;
                uci_elo_max = max_v;
            }
        } else if trimmed == "uciok" {
            break;
        }
    }

    running.caps = DiscoveredCapabilities {
        engine_name,
        uci_elo_min,
        uci_elo_max,
        supports_limit_strength,
        supports_multipv,
    };

    wait_readyok(&mut running, Duration::from_secs(5)).await?;
    Ok(running)
}

async fn send_cmd(stdin: &Arc<Mutex<ChildStdin>>, cmd: &str) -> AppResult<()> {
    let mut guard = stdin.lock().await;
    guard.write_all(cmd.as_bytes()).await?;
    guard.write_all(b"\n").await?;
    guard.flush().await?;
    Ok(())
}

async fn wait_readyok(running: &mut RunningEngine, timeout: Duration) -> AppResult<()> {
    send_cmd(&running.stdin, "isready").await?;
    let mut line = String::new();
    loop {
        line.clear();
        let bytes = tokio::time::timeout(timeout, running.stdout.read_line(&mut line))
            .await
            .map_err(|_| AppError::Engine("Timed out waiting for readyok".into()))??;
        if bytes == 0 {
            return Err(AppError::Engine(
                "Engine terminated while waiting for readyok".into(),
            ));
        }
        let trimmed = line.trim();
        if trimmed.contains("CRITICAL ERROR") {
            return Err(AppError::Engine(trimmed.to_string()));
        }
        if trimmed == "readyok" {
            return Ok(());
        }
    }
}

pub fn validate_fen(fen_str: &str) -> AppResult<Chess> {
    let fen: Fen = fen_str
        .parse()
        .map_err(|e| AppError::Chess(format!("Invalid FEN '{fen_str}': {e}")))?;
    fen.into_position(CastlingMode::Standard)
        .map_err(|e| AppError::Chess(format!("Illegal chess position '{fen_str}': {e}")))
}

fn find_stockfish_in_dir(dir: &Path) -> Option<PathBuf> {
    let preferred_names = [
        "stockfish",
        "stockfish-linux-x86-64",
        "stockfish-ubuntu-x86-64-avx2",
        "stockfish-ubuntu-x86-64",
    ];
    for name in preferred_names {
        let candidate = dir.join(name);
        if candidate.is_file() && is_executable(&candidate) {
            return Some(candidate);
        }
    }

    let entries = fs::read_dir(dir).ok()?;
    let mut matches: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|entry| entry.path()))
        .filter(|p| {
            if !p.is_file() || !is_executable(p) {
                return false;
            }
            let name = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_lowercase();
            name.contains("stockfish")
                && !name.ends_with(".md")
                && !name.ends_with(".txt")
                && !name.ends_with(".exe")
                && !name.ends_with(".dll")
        })
        .collect();
    matches.sort();
    matches.into_iter().next()
}

fn is_executable(path: &Path) -> bool {
    fs::metadata(path)
        .map(|m| m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

fn parse_uci_spin_bounds(line: &str) -> Option<(u32, u32)> {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    let mut min_v = None;
    let mut max_v = None;
    for w in tokens.windows(2) {
        if w[0] == "min" {
            min_v = w[1].parse::<u32>().ok();
        } else if w[0] == "max" {
            max_v = w[1].parse::<u32>().ok();
        }
    }
    match (min_v, max_v) {
        (Some(lo), Some(hi)) if lo <= hi => Some((lo, hi)),
        _ => None,
    }
}

pub fn parse_info_line(line: &str) -> Option<CandidateEval> {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    let mut depth = 0u32;
    let mut multipv = 1usize;
    let mut score_cp = 0i32;
    let mut mate_in = None;
    let mut has_score = false;
    let mut pv = Vec::new();

    let mut i = 0;
    while i < tokens.len() {
        match tokens[i] {
            "depth" if i + 1 < tokens.len() => {
                if let Ok(d) = tokens[i + 1].parse::<u32>() {
                    depth = d;
                }
                i += 2;
            }
            "multipv" if i + 1 < tokens.len() => {
                if let Ok(m) = tokens[i + 1].parse::<usize>() {
                    multipv = m;
                }
                i += 2;
            }
            "score" if i + 2 < tokens.len() => {
                if tokens[i + 1] == "cp" {
                    if let Ok(cp) = tokens[i + 2].parse::<i32>() {
                        score_cp = cp;
                        has_score = true;
                    }
                    i += 3;
                } else if tokens[i + 1] == "mate" {
                    if let Ok(m) = tokens[i + 2].parse::<i32>() {
                        mate_in = Some(m);
                        score_cp = if m > 0 { 30_000 - m } else { -30_000 - m };
                        has_score = true;
                    }
                    i += 3;
                } else {
                    i += 1;
                }
            }
            "pv" => {
                pv = tokens[i + 1..].iter().map(|s| (*s).to_string()).collect();
                break;
            }
            _ => {
                i += 1;
            }
        }
    }

    if !has_score || pv.is_empty() {
        return None;
    }

    Some(CandidateEval {
        uci: pv[0].clone(),
        depth,
        multipv,
        score_cp,
        mate_in,
        pv,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_uci_info_cp_and_mate() {
        let cp_line = "info depth 14 seldepth 21 multipv 2 score cp -45 nodes 12345 pv e7e5 g1f3";
        let parsed = parse_info_line(cp_line).unwrap();
        assert_eq!(parsed.depth, 14);
        assert_eq!(parsed.multipv, 2);
        assert_eq!(parsed.score_cp, -45);
        assert_eq!(parsed.mate_in, None);
        assert_eq!(parsed.uci, "e7e5");

        let mate_line = "info depth 12 multipv 1 score mate 3 pv d8h4 g2g3";
        let parsed_mate = parse_info_line(mate_line).unwrap();
        assert_eq!(parsed_mate.mate_in, Some(3));
        assert!(parsed_mate.score_cp > 29_000);
    }

    #[test]
    fn parses_uci_elo_bounds() {
        let opt = "option name UCI_Elo type spin default 1320 min 1320 max 3190";
        assert_eq!(parse_uci_spin_bounds(opt), Some((1320, 3190)));
    }

    #[test]
    fn validates_fen_and_rejects_bad_fen() {
        assert!(validate_fen(
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"
        )
        .is_ok());
        assert!(validate_fen("not a valid fen string").is_err());
    }
}
