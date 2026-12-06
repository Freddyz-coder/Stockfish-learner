use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read};
use std::ops::ControlFlow;
use std::path::{Component, Path, PathBuf};

use bzip2::read::MultiBzDecoder;
use flate2::read::MultiGzDecoder;
use pgn_reader::{RawTag, SanPlus, Skip, Visitor};
use serde::{Deserialize, Serialize};
use shakmaty::{
    fen::Fen, uci::UciMove, CastlingMode, Chess, Color, EnPassantMode, Position,
};
use tar::Archive;
use xz2::read::XzDecoder;
use zip::ZipArchive;

use crate::db::{Database, NewPuzzleRow, PuzzleDatabaseStats, PuzzleRecord};
use crate::error::{AppError, AppResult};

const MAX_PUZZLES_PER_FILE: usize = 50_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PuzzleImportReport {
    pub scanned_directories: Vec<String>,
    pub files_processed: Vec<String>,
    pub files_skipped: Vec<PuzzleFileSkip>,
    pub puzzles_added: usize,
    pub stats: PuzzleDatabaseStats,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PuzzleFileSkip {
    pub file: String,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub struct PuzzleImportOutcome {
    pub added: usize,
    pub skipped_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PuzzleSessionState {
    pub puzzle_db_id: i64,
    pub puzzle_id: String,
    pub rating: i32,
    pub themes: Vec<String>,
    pub fen: String,
    pub turn: String,
    pub player_color: String,
    pub legal_dests: HashMap<String, Vec<String>>,
    pub promotion_ucis: Vec<String>,
    pub last_move: Option<[String; 2]>,
    pub is_check: bool,
    pub current_move_idx: usize,
    pub total_moves: usize,
    pub solved: bool,
    pub hint_stage: u8,
    pub hint_orig: Option<String>,
    pub hint_dest: Option<String>,
    pub hint_message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PuzzleMoveAttemptResponse {
    pub correct: bool,
    pub solved: bool,
    pub message: String,
    pub session: PuzzleSessionState,
}

pub fn puzzle_database_search_dirs(data_puzzle_dir: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        dirs.push(cwd.join("PuzzleDatabase"));
        if let Some(parent) = cwd.parent() {
            dirs.push(parent.join("PuzzleDatabase"));
        }
    }
    if let Some(root_puzzle) = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(|p| p.join("PuzzleDatabase"))
    {
        dirs.push(root_puzzle);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            dirs.push(exe_dir.join("PuzzleDatabase"));
        }
    }
    dirs.push(data_puzzle_dir.to_path_buf());

    let mut deduped = Vec::new();
    for d in dirs {
        if !deduped.contains(&d) {
            deduped.push(d);
        }
    }
    deduped
}

pub fn scan_and_import_puzzle_directories(
    db: &Database,
    data_puzzle_dir: &Path,
    unpacked_dir: &Path,
    force_reimport: bool,
) -> AppResult<PuzzleImportReport> {
    fs::create_dir_all(unpacked_dir)?;
    let search_dirs = puzzle_database_search_dirs(data_puzzle_dir);
    let mut scanned_directories = Vec::new();
    let mut files_processed = Vec::new();
    let mut files_skipped = Vec::new();
    let mut puzzles_added = 0usize;

    for dir in &search_dirs {
        if !dir.is_dir() {
            continue;
        }
        scanned_directories.push(dir.to_string_lossy().into_owned());
        let mut entries: Vec<PathBuf> = Vec::new();
        collect_files_recursive(dir, &mut entries)?;
        entries.sort();

        for path in entries {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_lowercase();
            if name == "readme.md" || name.starts_with('.') {
                continue;
            }
            if !is_supported_puzzle_path(&name) {
                continue;
            }
            let meta_len = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            let source_key = path.to_string_lossy().into_owned();
            if !force_reimport && db.has_imported_puzzle_source(&source_key, meta_len)? {
                continue;
            }

            let display_name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            match import_single_path(db, &path, unpacked_dir) {
                Ok(outcome) if outcome.added > 0 => {
                    puzzles_added += outcome.added;
                    files_processed.push(display_name);
                }
                Ok(outcome) => files_skipped.push(PuzzleFileSkip {
                    file: display_name,
                    reason: outcome
                        .skipped_reason
                        .unwrap_or_else(|| "no puzzles imported".to_string()),
                }),
                // One corrupt/unsupported archive must not abort the whole scan.
                Err(err) => files_skipped.push(PuzzleFileSkip {
                    file: display_name,
                    reason: format!("could not be imported: {err}"),
                }),
            }
        }
    }

    let stats = db.puzzle_stats()?;
    Ok(PuzzleImportReport {
        scanned_directories,
        files_processed,
        files_skipped,
        puzzles_added,
        stats,
    })
}

pub fn import_single_path(
    db: &Database,
    path: &Path,
    unpacked_dir: &Path,
) -> AppResult<PuzzleImportOutcome> {
    fs::create_dir_all(unpacked_dir)?;
    let meta_len = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let source_key = path.to_string_lossy().into_owned();
    let file_name_lower = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if !is_supported_puzzle_path(&file_name_lower) {
        return Err(AppError::Validation(format!(
            "Unsupported puzzle file '{file_name_lower}'. Use .csv, .pgn, .json/.jsonl, .zip, .tar[.gz|.zst|.bz2|.xz], or a compressed .csv/.pgn/.json (for example .csv.zst)."
        )));
    }

    if file_name_lower.ends_with(".zip") {
        let extracted = extract_zip(path, unpacked_dir)?;
        return import_extracted_files(db, &source_key, meta_len, &extracted);
    }
    if file_name_lower.ends_with(".tar") {
        let file = File::open(path)?;
        let extracted = extract_tar(file, unpacked_dir)?;
        return import_extracted_files(db, &source_key, meta_len, &extracted);
    }
    if file_name_lower.ends_with(".tar.gz") || file_name_lower.ends_with(".tgz") {
        let file = File::open(path)?;
        let extracted = extract_tar(MultiGzDecoder::new(file), unpacked_dir)?;
        return import_extracted_files(db, &source_key, meta_len, &extracted);
    }
    if file_name_lower.ends_with(".tar.zst") || file_name_lower.ends_with(".tzst") {
        let file = File::open(path)?;
        let dec = zstd::stream::read::Decoder::new(file)?;
        let extracted = extract_tar(dec, unpacked_dir)?;
        return import_extracted_files(db, &source_key, meta_len, &extracted);
    }
    if file_name_lower.ends_with(".tar.bz2") || file_name_lower.ends_with(".tbz2") {
        let file = File::open(path)?;
        let extracted = extract_tar(MultiBzDecoder::new(file), unpacked_dir)?;
        return import_extracted_files(db, &source_key, meta_len, &extracted);
    }
    if file_name_lower.ends_with(".tar.xz") || file_name_lower.ends_with(".txz") {
        let file = File::open(path)?;
        let extracted = extract_tar(XzDecoder::new_multi_decoder(file), unpacked_dir)?;
        return import_extracted_files(db, &source_key, meta_len, &extracted);
    }

    // Single compressed or raw puzzle file
    let rows = parse_puzzle_file(path, &file_name_lower)?;
    if rows.is_empty() {
        // Record the source even though nothing was added, so a huge game PGN is
        // not re-read from disk (and de/recompressed) on every single scan.
        db.insert_puzzles_batch(&source_key, meta_len, &[])?;
        return Ok(PuzzleImportOutcome {
            added: 0,
            skipped_reason: Some(empty_import_reason(&file_name_lower)),
        });
    }
    let added = db.insert_puzzles_batch(&source_key, meta_len, &rows)?;
    Ok(PuzzleImportOutcome {
        added,
        skipped_reason: if added == 0 {
            Some("all puzzles in this file are already in the database".to_string())
        } else {
            None
        },
    })
}

fn import_extracted_files(
    db: &Database,
    archive_source_key: &str,
    archive_size: u64,
    extracted_paths: &[PathBuf],
) -> AppResult<PuzzleImportOutcome> {
    let mut total_added = 0usize;
    let mut parsed_any = false;
    let mut empty_reasons: Vec<String> = Vec::new();
    for p in extracted_paths {
        let lower = p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !is_puzzle_data_name(&lower) {
            continue;
        }
        let rows = parse_puzzle_file(p, &lower)?;
        if rows.is_empty() {
            let reason = empty_import_reason(&lower);
            if !empty_reasons.contains(&reason) {
                empty_reasons.push(reason);
            }
            continue;
        }
        parsed_any = true;
        total_added += db.insert_puzzles_batch(archive_source_key, archive_size, &rows)?;
    }
    if !parsed_any {
        // Remember the archive so it is not re-extracted on every scan.
        db.insert_puzzles_batch(archive_source_key, archive_size, &[])?;
        let reason = if empty_reasons.is_empty() {
            "archive contains no supported puzzle files (.csv, .pgn, .json/.jsonl)".to_string()
        } else {
            format!(
                "archive contains no importable puzzles: {}",
                empty_reasons.join("; ")
            )
        };
        return Ok(PuzzleImportOutcome {
            added: 0,
            skipped_reason: Some(reason),
        });
    }
    Ok(PuzzleImportOutcome {
        added: total_added,
        skipped_reason: if total_added == 0 {
            Some("all puzzles in this archive are already in the database".to_string())
        } else {
            None
        },
    })
}

/// Strips one compression suffix so the underlying puzzle format can be detected.
fn stripped_compression_suffix(file_name_lower: &str) -> &str {
    for suffix in [".zst", ".gz", ".bz2", ".xz"] {
        if let Some(inner) = file_name_lower.strip_suffix(suffix) {
            return inner;
        }
    }
    file_name_lower
}

fn is_puzzle_data_name(file_name_lower: &str) -> bool {
    [".csv", ".txt", ".pgn", ".json", ".jsonl"]
        .iter()
        .any(|suffix| file_name_lower.ends_with(suffix))
}

fn is_supported_puzzle_path(file_name_lower: &str) -> bool {
    const ARCHIVE_SUFFIXES: &[&str] = &[
        ".zip", ".tar", ".tar.gz", ".tgz", ".tar.zst", ".tzst", ".tar.bz2", ".tbz2",
        ".tar.xz", ".txz",
    ];
    if ARCHIVE_SUFFIXES
        .iter()
        .any(|suffix| file_name_lower.ends_with(suffix))
    {
        return true;
    }
    is_puzzle_data_name(stripped_compression_suffix(file_name_lower))
}

fn empty_import_reason(file_name_lower: &str) -> String {
    let inner = stripped_compression_suffix(file_name_lower);
    if inner.ends_with(".pgn") {
        "no puzzle positions found: PGN games need a [FEN \"...\"] tag, so standard game archives are skipped".to_string()
    } else if inner.ends_with(".csv") || inner.ends_with(".txt") {
        "no valid puzzle rows found (expected columns PuzzleId,FEN,Moves,...)".to_string()
    } else if inner.ends_with(".json") || inner.ends_with(".jsonl") {
        "no valid puzzle entries found (expected JSON objects with fen and moves)".to_string()
    } else {
        "no supported puzzle content found".to_string()
    }
}

fn collect_files_recursive(dir: &Path, out: &mut Vec<PathBuf>) -> AppResult<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let p = entry.path();
        if p.is_dir() {
            collect_files_recursive(&p, out)?;
        } else if p.is_file() {
            out.push(p);
        }
    }
    Ok(())
}

fn sanitize_rel_path(raw: &Path) -> Option<PathBuf> {
    let mut clean = PathBuf::new();
    for comp in raw.components() {
        match comp {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            _ => return None,
        }
    }
    if clean.as_os_str().is_empty() {
        None
    } else {
        Some(clean)
    }
}

fn extract_zip(archive_path: &Path, dest_dir: &Path) -> AppResult<Vec<PathBuf>> {
    let file = File::open(archive_path)?;
    let mut zip = ZipArchive::new(file)
        .map_err(|e| AppError::Validation(format!("Invalid ZIP archive: {e}")))?;
    let mut out = Vec::new();
    for idx in 0..zip.len() {
        let mut entry = zip
            .by_index(idx)
            .map_err(|e| AppError::Validation(format!("ZIP read error: {e}")))?;
        if entry.is_dir() {
            continue;
        }
        let Some(rel) = entry.enclosed_name().as_ref().and_then(|p| sanitize_rel_path(p)) else {
            continue;
        };
        let target = dest_dir.join(rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out_file = File::create(&target)?;
        std::io::copy(&mut entry, &mut out_file)?;
        out.push(target);
    }
    Ok(out)
}

fn extract_tar<R: Read>(reader: R, dest_dir: &Path) -> AppResult<Vec<PathBuf>> {
    let mut archive = Archive::new(reader);
    let mut out = Vec::new();
    for entry_res in archive.entries()? {
        let mut entry = entry_res?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let raw_path = entry.path()?.into_owned();
        let Some(rel) = sanitize_rel_path(&raw_path) else {
            continue;
        };
        let target = dest_dir.join(rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out_file = File::create(&target)?;
        std::io::copy(&mut entry, &mut out_file)?;
        out.push(target);
    }
    Ok(out)
}

fn parse_puzzle_file(path: &Path, file_name_lower: &str) -> AppResult<Vec<NewPuzzleRow>> {
    let file = File::open(path)?;
    let source_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("puzzle_db")
        .to_string();

    // `Multi*` decoders handle concatenated/multi-member streams, which are
    // produced by tools like bgzip and `cat a.gz b.gz`; single-stream decoders
    // silently stop after the first member.
    if file_name_lower.ends_with(".zst") {
        let inner = file_name_lower.trim_end_matches(".zst");
        let dec = zstd::stream::read::Decoder::new(file)?;
        return dispatch_inner_reader(dec, inner, &source_name);
    }
    if file_name_lower.ends_with(".gz") {
        let inner = file_name_lower.trim_end_matches(".gz");
        return dispatch_inner_reader(MultiGzDecoder::new(file), inner, &source_name);
    }
    if file_name_lower.ends_with(".bz2") {
        let inner = file_name_lower.trim_end_matches(".bz2");
        return dispatch_inner_reader(MultiBzDecoder::new(file), inner, &source_name);
    }
    if file_name_lower.ends_with(".xz") {
        let inner = file_name_lower.trim_end_matches(".xz");
        return dispatch_inner_reader(XzDecoder::new_multi_decoder(file), inner, &source_name);
    }

    dispatch_inner_reader(file, file_name_lower, &source_name)
}

fn dispatch_inner_reader<R: Read>(
    reader: R,
    inner_name_lower: &str,
    source_name: &str,
) -> AppResult<Vec<NewPuzzleRow>> {
    if inner_name_lower.ends_with(".csv") || inner_name_lower.ends_with(".txt") {
        Ok(parse_csv_puzzles(reader, source_name))
    } else if inner_name_lower.ends_with(".pgn") {
        parse_pgn_puzzles(reader, source_name)
    } else if inner_name_lower.ends_with(".json") || inner_name_lower.ends_with(".jsonl") {
        Ok(parse_json_puzzles(reader, source_name))
    } else {
        Ok(Vec::new())
    }
}

fn parse_csv_puzzles<R: Read>(reader: R, source_name: &str) -> Vec<NewPuzzleRow> {
    let buf = BufReader::new(reader);
    let mut out = Vec::new();
    for (line_idx, line_res) in buf.lines().enumerate() {
        if out.len() >= MAX_PUZZLES_PER_FILE {
            break;
        }
        let Ok(line) = line_res else { continue };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if line_idx == 0 && (trimmed.starts_with("PuzzleId,") || trimmed.to_ascii_lowercase().starts_with("id,")) {
            continue;
        }
        let cols: Vec<&str> = trimmed.split(',').collect();
        if cols.len() < 3 {
            continue;
        }
        let puzzle_id = cols[0].trim();
        let fen_str = cols[1].trim();
        let moves_str = cols[2].trim();
        let rating = cols.get(3).and_then(|s| s.trim().parse::<i32>().ok()).unwrap_or(1500);
        let themes = cols.get(7).or_else(|| cols.get(4)).map(|s| s.trim()).unwrap_or("");

        if let Some(validated) = validate_puzzle_sequence(fen_str, moves_str, true) {
            out.push(NewPuzzleRow {
                puzzle_id: if puzzle_id.is_empty() {
                    format!("{source_name}_{line_idx}")
                } else {
                    puzzle_id.to_string()
                },
                fen: validated.0,
                moves_uci: validated.1,
                needs_setup_move: true,
                rating,
                themes: themes.to_string(),
                source_file: source_name.to_string(),
            });
        }
    }
    out
}

#[derive(Deserialize)]
struct JsonPuzzleItem {
    id: Option<String>,
    #[serde(rename = "puzzle_id")]
    puzzle_id: Option<String>,
    fen: String,
    moves: String,
    rating: Option<i32>,
    themes: Option<String>,
    needs_setup_move: Option<bool>,
}

fn parse_json_puzzles<R: Read>(mut reader: R, source_name: &str) -> Vec<NewPuzzleRow> {
    let mut raw = String::new();
    if reader.read_to_string(&mut raw).is_err() {
        return Vec::new();
    }
    let items: Vec<JsonPuzzleItem> = if raw.trim_start().starts_with('[') {
        serde_json::from_str(&raw).unwrap_or_default()
    } else {
        raw.lines()
            .filter_map(|l| serde_json::from_str::<JsonPuzzleItem>(l).ok())
            .collect()
    };

    let mut out = Vec::new();
    for (idx, item) in items.into_iter().take(MAX_PUZZLES_PER_FILE).enumerate() {
        let needs_setup = item.needs_setup_move.unwrap_or(true);
        if let Some((fen, moves_uci)) = validate_puzzle_sequence(&item.fen, &item.moves, needs_setup) {
            out.push(NewPuzzleRow {
                puzzle_id: item
                    .puzzle_id
                    .or(item.id)
                    .unwrap_or_else(|| format!("{source_name}_json_{idx}")),
                fen,
                moves_uci,
                needs_setup_move: needs_setup,
                rating: item.rating.unwrap_or(1500),
                themes: item.themes.unwrap_or_default(),
                source_file: source_name.to_string(),
            });
        }
    }
    out
}

struct PgnPuzzleVisitor {
    pos: Chess,
    start_fen: Option<String>,
    uci_moves: Vec<String>,
    event: String,
    rating: i32,
    themes: String,
    skip: bool,
}

impl PgnPuzzleVisitor {
    fn new() -> Self {
        Self {
            pos: Chess::default(),
            start_fen: None,
            uci_moves: Vec::new(),
            event: String::new(),
            rating: 1500,
            themes: String::new(),
            skip: false,
        }
    }
}

impl Visitor for PgnPuzzleVisitor {
    type Tags = ();
    type Movetext = ();
    type Output = Option<NewPuzzleRow>;

    fn begin_tags(&mut self) -> ControlFlow<Self::Output, Self::Tags> {
        *self = Self::new();
        ControlFlow::Continue(())
    }

    fn tag(&mut self, _tags: &mut Self::Tags, key: &[u8], value: RawTag<'_>) -> ControlFlow<Self::Output> {
        let val = String::from_utf8_lossy(value.as_bytes()).into_owned();
        match key {
            b"FEN" => {
                if let Ok(parsed_fen) = val.parse::<Fen>() {
                    if let Ok(p) = parsed_fen.into_position(CastlingMode::Standard) {
                        self.pos = p;
                        self.start_fen = Some(val);
                    } else {
                        self.skip = true;
                    }
                } else {
                    self.skip = true;
                }
            }
            b"Event" | b"Site" if self.event.is_empty() => self.event = val,
            b"Themes" | b"Theme" => self.themes = val,
            b"Rating" => {
                if let Ok(r) = val.parse::<i32>() {
                    self.rating = r;
                }
            }
            _ => {}
        }
        ControlFlow::Continue(())
    }

    fn begin_movetext(&mut self, _tags: Self::Tags) -> ControlFlow<Self::Output, Self::Movetext> {
        if self.skip || self.start_fen.is_none() {
            ControlFlow::Break(None)
        } else {
            ControlFlow::Continue(())
        }
    }

    fn begin_variation(&mut self, _movetext: &mut Self::Movetext) -> ControlFlow<Self::Output, Skip> {
        ControlFlow::Continue(Skip(true))
    }

    fn san(&mut self, _movetext: &mut Self::Movetext, san_plus: SanPlus) -> ControlFlow<Self::Output> {
        if let Ok(mv) = san_plus.san.to_move(&self.pos) {
            self.uci_moves
                .push(mv.to_uci(CastlingMode::Standard).to_string());
            if let Ok(next) = self.pos.clone().play(mv) {
                self.pos = next;
            }
        }
        ControlFlow::Continue(())
    }

    fn end_game(&mut self, _movetext: Self::Movetext) -> Self::Output {
        if self.skip || self.uci_moves.is_empty() {
            return None;
        }
        let fen = self.start_fen.take()?;
        let moves_uci = self.uci_moves.join(" ");
        Some(NewPuzzleRow {
            puzzle_id: String::new(),
            fen,
            moves_uci,
            needs_setup_move: false,
            rating: self.rating,
            themes: self.themes.clone(),
            source_file: String::new(),
        })
    }
}

fn parse_pgn_puzzles<R: Read>(reader: R, source_name: &str) -> AppResult<Vec<NewPuzzleRow>> {
    // Stream instead of reading the whole file into memory: a decompressed
    // PGN database can exceed 1 GB, which used to be buffered in full.
    let mut pgn_reader = pgn_reader::Reader::new(reader);
    let mut visitor = PgnPuzzleVisitor::new();
    let mut out = Vec::new();
    let mut idx = 0usize;
    loop {
        if out.len() >= MAX_PUZZLES_PER_FILE {
            break;
        }
        match pgn_reader.read_game(&mut visitor) {
            Ok(Some(Some(mut row))) => {
                idx += 1;
                row.puzzle_id = format!("{source_name}_pgn_{idx}");
                row.source_file = source_name.to_string();
                out.push(row);
            }
            Ok(Some(None)) => continue,
            Ok(None) => break,
            Err(err) => {
                // A corrupt/truncated compressed stream must be reported rather
                // than silently treated as an empty or complete puzzle file.
                if out.is_empty() {
                    return Err(AppError::Validation(format!(
                        "could not decode PGN '{source_name}': {err}"
                    )));
                }
                break;
            }
        }
    }
    Ok(out)
}

fn validate_puzzle_sequence(fen_str: &str, moves_str: &str, needs_setup: bool) -> Option<(String, String)> {
    let fen: Fen = fen_str.parse().ok()?;
    let mut pos: Chess = fen.into_position(CastlingMode::Standard).ok()?;
    let moves: Vec<&str> = moves_str.split_whitespace().collect();
    let min_moves = if needs_setup { 2 } else { 1 };
    if moves.len() < min_moves {
        return None;
    }
    let mut canonical_ucis = Vec::with_capacity(moves.len());
    for u in moves {
        let parsed: UciMove = u.parse().ok()?;
        let mv = parsed.to_move(&pos).ok()?;
        canonical_ucis.push(mv.to_uci(CastlingMode::Standard).to_string());
        pos = pos.play(mv).ok()?;
    }
    Some((fen_str.to_string(), canonical_ucis.join(" ")))
}

pub fn build_puzzle_session(
    puzzle: &PuzzleRecord,
    current_move_idx: usize,
    hint_stage: u8,
) -> AppResult<PuzzleSessionState> {
    let fen: Fen = puzzle
        .fen
        .parse()
        .map_err(|e| AppError::Chess(format!("Invalid puzzle FEN: {e}")))?;
    let mut pos: Chess = fen
        .into_position(CastlingMode::Standard)
        .map_err(|e| AppError::Chess(format!("Illegal puzzle position: {e}")))?;

    let moves: Vec<&str> = puzzle.moves_uci.split_whitespace().collect();
    let start_idx = if puzzle.needs_setup_move { 1 } else { 0 };
    let clamped_idx = current_move_idx.max(start_idx).min(moves.len());

    let mut last_move = None;
    for u in moves.iter().take(clamped_idx) {
        let parsed: UciMove = u
            .parse()
            .map_err(|_| AppError::Chess(format!("Invalid puzzle UCI {u}")))?;
        let mv = parsed
            .to_move(&pos)
            .map_err(|_| AppError::Chess(format!("Illegal puzzle move {u}")))?;
        let orig = mv.from().unwrap_or(mv.to()).to_string();
        let dest = mv.to().to_string();
        last_move = Some([orig, dest]);
        pos = pos
            .play(mv)
            .map_err(|e| AppError::Chess(format!("Puzzle play error: {e}")))?;
    }

    // Determine the human player's side from the first player move (`start_idx`)
    let player_color = {
        let mut temp: Chess = puzzle
            .fen
            .parse::<Fen>()
            .unwrap()
            .into_position(CastlingMode::Standard)
            .unwrap();
        if puzzle.needs_setup_move && !moves.is_empty() {
            if let Ok(parsed) = moves[0].parse::<UciMove>() {
                if let Ok(mv) = parsed.to_move(&temp) {
                    if let Ok(next) = temp.clone().play(mv) {
                        temp = next;
                    }
                }
            }
        }
        match temp.turn() {
            Color::White => "white".to_string(),
            Color::Black => "black".to_string(),
        }
    };

    let solved = clamped_idx >= moves.len();
    let mut legal_dests: HashMap<String, Vec<String>> = HashMap::new();
    let mut promotion_ucis = Vec::new();
    if !solved {
        for mv in pos.legal_moves() {
            let orig = mv.from().unwrap_or(mv.to()).to_string();
            let dest = match mv {
                shakmaty::Move::Castle { king, rook } => {
                    let f = if rook.file() > king.file() {
                        shakmaty::File::G
                    } else {
                        shakmaty::File::C
                    };
                    shakmaty::Square::from_coords(f, king.rank()).to_string()
                }
                _ => mv.to().to_string(),
            };
            let entry = legal_dests.entry(orig).or_default();
            if !entry.contains(&dest) {
                entry.push(dest);
            }
            if mv.promotion().is_some() {
                promotion_ucis.push(mv.to_uci(CastlingMode::Standard).to_string());
            }
        }
    }

    let (hint_orig, hint_dest, hint_message) = if !solved && hint_stage > 0 && clamped_idx < moves.len() {
        let expected_uci = moves[clamped_idx];
        let orig = expected_uci.get(0..2).map(|s| s.to_string());
        let dest = expected_uci.get(2..4).map(|s| s.to_string());
        if hint_stage == 1 {
            let msg = orig
                .as_ref()
                .map(|o| format!("Hint 1: Look at the highlighted piece on {o}."));
            (orig, None, msg)
        } else {
            let msg = match (&orig, &dest) {
                (Some(o), Some(d)) => Some(format!("Hint 2: Move {o} to {d}.")),
                _ => None,
            };
            (orig, dest, msg)
        }
    } else {
        (None, None, None)
    };

    let themes = puzzle
        .themes
        .split_whitespace()
        .map(|s| s.to_string())
        .collect();

    Ok(PuzzleSessionState {
        puzzle_db_id: puzzle.id,
        puzzle_id: puzzle.puzzle_id.clone(),
        rating: puzzle.rating,
        themes,
        fen: Fen::from_position(&pos, EnPassantMode::Legal).to_string(),
        turn: match pos.turn() {
            Color::White => "white".into(),
            Color::Black => "black".into(),
        },
        player_color,
        legal_dests,
        promotion_ucis,
        last_move,
        is_check: !pos.checkers().is_empty(),
        current_move_idx: clamped_idx,
        total_moves: moves.len(),
        solved,
        hint_stage,
        hint_orig,
        hint_dest,
        hint_message,
    })
}

pub fn submit_puzzle_move(
    db: &Database,
    puzzle: &PuzzleRecord,
    current_move_idx: usize,
    orig: &str,
    dest: &str,
    promo: Option<&str>,
) -> AppResult<PuzzleMoveAttemptResponse> {
    let moves: Vec<&str> = puzzle.moves_uci.split_whitespace().collect();
    if current_move_idx >= moves.len() {
        let session = build_puzzle_session(puzzle, moves.len(), 0)?;
        return Ok(PuzzleMoveAttemptResponse {
            correct: true,
            solved: true,
            message: "Puzzle already solved!".into(),
            session,
        });
    }

    let fen: Fen = puzzle.fen.parse().map_err(|e| AppError::Chess(format!("{e}")))?;
    let mut pos: Chess = fen.into_position(CastlingMode::Standard).map_err(|e| AppError::Chess(format!("{e}")))?;
    for u in moves.iter().take(current_move_idx) {
        let mv = u.parse::<UciMove>().unwrap().to_move(&pos).unwrap();
        pos = pos.play(mv).unwrap();
    }

    let candidate_str = match promo {
        Some(p) if !p.is_empty() => format!("{orig}{dest}{p}"),
        _ => format!("{orig}{dest}"),
    };
    let parsed_user = candidate_str
        .parse::<UciMove>()
        .map_err(|_| AppError::Chess(format!("Invalid move {candidate_str}")))?;
    let user_mv = parsed_user
        .to_move(&pos)
        .map_err(|_| AppError::Chess(format!("Illegal move {candidate_str}")))?;
    let user_uci = user_mv.to_uci(CastlingMode::Standard).to_string();

    let expected_uci = moves[current_move_idx];
    let after_user = pos.play(user_mv).map_err(|e| AppError::Chess(format!("{e}")))?;
    let is_mate_alt = after_user.is_checkmate();

    if user_uci != expected_uci && !is_mate_alt {
        let _ = db.record_puzzle_attempt(puzzle.id, false);
        let session = build_puzzle_session(puzzle, current_move_idx, 0)?;
        return Ok(PuzzleMoveAttemptResponse {
            correct: false,
            solved: false,
            message: format!("Not quite ({user_uci}). Try another move or use a Hint."),
            session,
        });
    }

    if is_mate_alt && user_uci != expected_uci {
        let _ = db.record_puzzle_attempt(puzzle.id, true);
        let mut session = build_puzzle_session(puzzle, moves.len(), 0)?;
        session.solved = true;
        return Ok(PuzzleMoveAttemptResponse {
            correct: true,
            solved: true,
            message: "Checkmate! Puzzle solved!".into(),
            session,
        });
    }

    // Advance past player's move and opponent's automatic reply (if any)
    let next_idx = (current_move_idx + 2).min(moves.len());
    let solved = next_idx >= moves.len();
    if solved {
        let _ = db.record_puzzle_attempt(puzzle.id, true);
    }

    let session = build_puzzle_session(puzzle, next_idx, 0)?;
    Ok(PuzzleMoveAttemptResponse {
        correct: true,
        solved,
        message: if solved {
            "Puzzle solved!".into()
        } else {
            "Good move! Find the continuation.".into()
        },
        session,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn imports_compressed_zip_and_tar_gz_and_provides_two_stage_hints() {
        let tmp = std::env::temp_dir().join(format!(
            "sf_learner_puzzle_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let puzzle_db_dir = tmp.join("PuzzleDatabase");
        let unpacked_dir = tmp.join("unpacked");
        fs::create_dir_all(&puzzle_db_dir).unwrap();

        // Create a real .zip containing a Lichess-format CSV puzzle
        // Start pos -> 1. e4 (setup) -> Black plays 1...e5 (wait: mate puzzle!)
        // Scholar's mate setup: r1bqkb1r/pppp1ppp/2n2n2/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR b KQkq - 3 3
        // Setup move: g8f6? No, white already on h5; let's use simple back-rank mate:
        // FEN: 6k1/5ppp/8/8/8/8/5PPP/3R2K1 b - - 0 1, setup move g8h8, white plays d1d8
        let csv_data = "PuzzleId,FEN,Moves,Rating,RatingDeviation,Popularity,NbPlays,Themes,GameUrl,OpeningTags\nP001,6k1/5ppp/8/8/8/8/5PPP/3R2K1 b - - 0 1,g8h8 d1d8,950,60,90,100,backRankMate mateIn1,,\n";
        let zip_path = puzzle_db_dir.join("puzzles_sample.zip");
        {
            let f = File::create(&zip_path).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            zw.start_file("sample.csv", zip::write::SimpleFileOptions::default()).unwrap();
            zw.write_all(csv_data.as_bytes()).unwrap();
            zw.finish().unwrap();
        }

        // Also create a .tar.gz with a second puzzle
        let csv_data2 = "PuzzleId,FEN,Moves,Rating,RatingDeviation,Popularity,NbPlays,Themes,GameUrl,OpeningTags\nP002,6k1/5ppp/8/8/8/8/5PPP/4R1K1 b - - 0 1,g8h8 e1e8,1020,60,90,100,backRankMate mateIn1,,\n";
        let tgz_path = puzzle_db_dir.join("more_puzzles.tar.gz");
        {
            let f = File::create(&tgz_path).unwrap();
            let enc = flate2::write::GzEncoder::new(f, flate2::Compression::default());
            let mut tar_b = tar::Builder::new(enc);
            let mut header = tar::Header::new_gnu();
            header.set_size(csv_data2.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            tar_b.append_data(&mut header, "nested/p2.csv", csv_data2.as_bytes()).unwrap();
            tar_b.finish().unwrap();
        }

        let db = Database::open_in_memory().unwrap();
        let added_zip = import_single_path(&db, &zip_path, &unpacked_dir).unwrap();
        let added_tgz = import_single_path(&db, &tgz_path, &unpacked_dir).unwrap();
        assert_eq!(added_zip.added, 1, "reason: {:?}", added_zip.skipped_reason);
        assert_eq!(added_tgz.added, 1, "reason: {:?}", added_tgz.skipped_reason);

        let p1 = db
            .get_next_puzzle(800, 1000, None, None, None)
            .unwrap()
            .unwrap();
        assert_eq!(p1.puzzle_id, "P001");

        // Hint 1 highlights only source square d1; Hint 2 adds target d8
        let s1 = build_puzzle_session(&p1, 1, 1).unwrap();
        assert_eq!(s1.hint_orig.as_deref(), Some("d1"));
        assert_eq!(s1.hint_dest, None);

        let s2 = build_puzzle_session(&p1, 1, 2).unwrap();
        assert_eq!(s2.hint_orig.as_deref(), Some("d1"));
        assert_eq!(s2.hint_dest.as_deref(), Some("d8"));

        // Wrong move fails; correct move d1d8 solves
        let wrong = submit_puzzle_move(&db, &p1, 1, "g1", "h1", None).unwrap();
        assert!(!wrong.correct);
        assert!(!wrong.solved);

        let right = submit_puzzle_move(&db, &p1, 1, "d1", "d8", None).unwrap();
        assert!(right.correct);
        assert!(right.solved);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn imports_fen_tagged_pgn_and_zstd_compressed_pgn() {
        let tmp = std::env::temp_dir().join(format!(
            "sf_learner_pgn_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let unpacked_dir = tmp.join("unpacked");
        fs::create_dir_all(&tmp).unwrap();

        let pgn = "[Event \"Puzzle\"]\n[FEN \"6k1/5ppp/8/8/8/8/5PPP/3R2K1 b - - 0 1\"]\n[Rating \"950\"]\n[Themes \"backRankMate mateIn1\"]\n\n1... Kh8 2. Rd8# 1-0\n";
        let pgn_path = tmp.join("puzzles.pgn");
        fs::write(&pgn_path, pgn).unwrap();

        let pgn_zst = "[Event \"Puzzle\"]\n[FEN \"6k1/5ppp/8/8/8/8/5PPP/4R1K1 b - - 0 1\"]\n[Rating \"1020\"]\n[Themes \"backRankMate mateIn1\"]\n\n1... Kh8 2. Re8# 1-0\n";
        let zst_path = tmp.join("more_puzzles.pgn.zst");
        {
            let f = File::create(&zst_path).unwrap();
            let mut enc = zstd::stream::write::Encoder::new(f, 3).unwrap();
            enc.write_all(pgn_zst.as_bytes()).unwrap();
            enc.finish().unwrap();
        }

        let db = Database::open_in_memory().unwrap();
        let from_pgn = import_single_path(&db, &pgn_path, &unpacked_dir).unwrap();
        assert_eq!(from_pgn.added, 1, "reason: {:?}", from_pgn.skipped_reason);
        let from_zst = import_single_path(&db, &zst_path, &unpacked_dir).unwrap();
        assert_eq!(from_zst.added, 1, "reason: {:?}", from_zst.skipped_reason);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn game_pgn_without_fen_reports_actionable_reason() {
        let tmp = std::env::temp_dir().join(format!(
            "sf_learner_game_pgn_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let unpacked_dir = tmp.join("unpacked");
        fs::create_dir_all(&tmp).unwrap();

        let pgn_path = tmp.join("games.pgn");
        fs::write(
            &pgn_path,
            "[Event \"Rated game\"]\n[White \"A\"]\n[Black \"B\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 1-0\n",
        )
        .unwrap();

        let db = Database::open_in_memory().unwrap();
        let outcome = import_single_path(&db, &pgn_path, &unpacked_dir).unwrap();
        assert_eq!(outcome.added, 0);
        let reason = outcome.skipped_reason.unwrap();
        assert!(reason.contains("[FEN"), "unexpected reason: {reason}");

        // Zero-yield sources are remembered so huge game PGNs are not re-parsed each scan.
        let size = fs::metadata(&pgn_path).unwrap().len();
        assert!(db
            .has_imported_puzzle_source(&pgn_path.to_string_lossy(), size)
            .unwrap());

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn imports_concatenated_multi_member_gzip() {
        let tmp = std::env::temp_dir().join(format!(
            "sf_learner_multigz_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let unpacked_dir = tmp.join("unpacked");
        fs::create_dir_all(&tmp).unwrap();

        let header = "PuzzleId,FEN,Moves,Rating,RatingDeviation,Popularity,NbPlays,Themes,GameUrl,OpeningTags\n";
        let row_a = "P101,6k1/5ppp/8/8/8/8/5PPP/3R2K1 b - - 0 1,g8h8 d1d8,950,60,90,100,backRankMate mateIn1,,\n";
        let row_b = "P102,6k1/5ppp/8/8/8/8/5PPP/4R1K1 b - - 0 1,g8h8 e1e8,1020,60,90,100,backRankMate mateIn1,,\n";

        // Two independent gzip members concatenated into one file (bgzip style).
        let mut combined = Vec::new();
        for member in [format!("{header}{row_a}"), row_b.to_string()] {
            let mut enc =
                flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
            enc.write_all(member.as_bytes()).unwrap();
            combined.extend_from_slice(&enc.finish().unwrap());
        }
        let gz_path = tmp.join("multi.csv.gz");
        fs::write(&gz_path, combined).unwrap();

        let db = Database::open_in_memory().unwrap();
        let outcome = import_single_path(&db, &gz_path, &unpacked_dir).unwrap();
        assert_eq!(outcome.added, 2, "reason: {:?}", outcome.skipped_reason);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn excludes_puzzle_types_and_respects_filters_when_falling_back() {
        let db = Database::open_in_memory().unwrap();
        let make = |id: &str, themes: &str| NewPuzzleRow {
            puzzle_id: id.to_string(),
            fen: "8/8/8/8/8/8/8/K6k w - - 0 1".to_string(),
            moves_uci: "a1a2".to_string(),
            needs_setup_move: false,
            rating: 500,
            themes: themes.to_string(),
            source_file: "test".to_string(),
        };
        db.insert_puzzles_batch(
            "test_source",
            1,
            &[
                make("fork", "fork"),
                make("mate", "mateIn1"),
                make("pin", "pin"),
            ],
        )
        .unwrap();

        // Excluding a puzzle type never returns that type.
        for _ in 0..10 {
            let picked = db
                .get_next_puzzle(100, 600, None, Some("mateIn1"), None)
                .unwrap()
                .unwrap();
            assert_ne!(picked.puzzle_id, "mate");
        }

        // Include and exclude filters can be combined.
        let fork_only = db
            .get_next_puzzle(100, 600, Some("fork"), Some("pin"), None)
            .unwrap()
            .unwrap();
        assert_eq!(fork_only.puzzle_id, "fork");

        // Excluding every type in the ELO band returns nothing instead of
        // falling back to an excluded puzzle.
        assert!(db
            .get_next_puzzle(100, 600, None, Some("fork, mateIn1, pin"), None)
            .unwrap()
            .is_none());
    }
}
