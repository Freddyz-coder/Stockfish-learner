use std::collections::HashMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use shakmaty::{fen::Fen, Chess, EnPassantMode, Move, Position};

use crate::error::AppResult;

#[derive(Debug, Clone, Deserialize)]
struct RawEcoEntry {
    eco: Option<String>,
    name: Option<String>,
    moves: Option<String>,
    src: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EcoEntry {
    pub eco: String,
    pub name: String,
    pub moves: String,
    pub is_interpolated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EcoLookupResult {
    pub eco: String,
    pub name: String,
    pub moves: String,
    pub is_interpolated: bool,
    pub moves_back: usize,
}

/// In-memory offline opening recognizer backed by bundled `JeffML/eco.json` files.
pub struct EcoBook {
    /// Keyed by 4-part FEN: "<board> <turn> <castling> <ep>"
    by_full_pos: HashMap<String, EcoEntry>,
    /// Fallback keyed by 3-part FEN: "<board> <turn> <castling>"
    by_core_pos: HashMap<String, EcoEntry>,
    /// Fallback keyed by board-only placement: "<board>"
    by_board_only: HashMap<String, EcoEntry>,
    total_entries: usize,
}

impl EcoBook {
    pub fn load_from_dir(dir: &Path) -> AppResult<Self> {
        let mut by_full_pos = HashMap::with_capacity(16_384);
        let mut by_core_pos = HashMap::with_capacity(16_384);
        let mut by_board_only = HashMap::with_capacity(16_384);

        // Load interpolated first, then overwrite with authoritative ecoA..ecoE
        let ordered_files = [
            ("eco_interpolated.json", true),
            ("ecoA.json", false),
            ("ecoB.json", false),
            ("ecoC.json", false),
            ("ecoD.json", false),
            ("ecoE.json", false),
        ];

        for (filename, default_interpolated) in ordered_files {
            let file_path = dir.join(filename);
            if !file_path.exists() {
                continue;
            }
            let raw_str = fs::read_to_string(&file_path)?;
            let map: HashMap<String, RawEcoEntry> = serde_json::from_str(&raw_str)?;
            for (fen_key, raw) in map {
                let Some(name) = raw.name else { continue };
                let eco = raw.eco.unwrap_or_default();
                let moves = raw.moves.unwrap_or_default();
                let is_interpolated = default_interpolated
                    || raw.src.as_deref() == Some("interpolated");

                let entry = EcoEntry {
                    eco,
                    name,
                    moves,
                    is_interpolated,
                };

                let (full_key, core_key, board_key) = normalize_fen_keys(&fen_key);
                insert_preferring_authoritative(&mut by_full_pos, full_key, &entry);
                insert_preferring_authoritative(&mut by_core_pos, core_key, &entry);
                insert_preferring_authoritative(&mut by_board_only, board_key, &entry);
            }
        }

        let total_entries = by_full_pos.len();
        Ok(Self {
            by_full_pos,
            by_core_pos,
            by_board_only,
            total_entries,
        })
    }

    pub fn entry_count(&self) -> usize {
        self.total_entries
    }

    pub fn lookup_position(&self, pos: &Chess) -> Option<&EcoEntry> {
        let fen_str = Fen::from_position(pos, EnPassantMode::Legal).to_string();
        let (full_key, core_key, board_key) = normalize_fen_keys(&fen_str);
        self.by_full_pos
            .get(&full_key)
            .or_else(|| self.by_core_pos.get(&core_key))
            .or_else(|| self.by_board_only.get(&board_key))
    }

    /// Replays `moves` from the standard initial position and walks backward from
    /// the deepest opening ply (up to `max_walkback` plies; pass `usize::MAX` to search
    /// back all the way to move 1) to find the deepest matching ECO opening.
    pub fn lookup_move_history(&self, moves: &[Move], max_walkback: usize) -> Option<EcoLookupResult> {
        if moves.is_empty() {
            return None;
        }
        let capped_len = moves.len().min(50);
        let mut positions = Vec::with_capacity(capped_len + 1);
        let mut pos = Chess::default();
        positions.push(pos.clone());
        for mv in moves.iter().take(capped_len) {
            pos = match pos.play(*mv) {
                Ok(next) => next,
                Err(_) => break,
            };
            positions.push(pos.clone());
        }

        let last_idx = positions.len() - 1;
        let stop_idx = last_idx.saturating_sub(max_walkback);
        for (steps_back, idx) in (stop_idx..=last_idx).rev().enumerate() {
            if idx == 0 {
                break;
            }
            if let Some(found) = self.lookup_position(&positions[idx]) {
                return Some(EcoLookupResult {
                    eco: found.eco.clone(),
                    name: found.name.clone(),
                    moves: found.moves.clone(),
                    is_interpolated: found.is_interpolated,
                    moves_back: steps_back,
                });
            }
        }
        None
    }
}

fn insert_preferring_authoritative(
    map: &mut HashMap<String, EcoEntry>,
    key: String,
    candidate: &EcoEntry,
) {
    match map.get(&key) {
        Some(existing) if !existing.is_interpolated && candidate.is_interpolated => {}
        _ => {
            map.insert(key, candidate.clone());
        }
    }
}

fn normalize_fen_keys(fen: &str) -> (String, String, String) {
    let parts: Vec<&str> = fen.split_whitespace().collect();
    let board = parts.first().copied().unwrap_or("");
    let turn = parts.get(1).copied().unwrap_or("w");
    let castling = parts.get(2).copied().unwrap_or("-");
    let ep = parts.get(3).copied().unwrap_or("-");

    let full_key = format!("{board} {turn} {castling} {ep}");
    let core_key = format!("{board} {turn} {castling}");
    let board_key = board.to_string();
    (full_key, core_key, board_key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn loads_bundled_eco_and_identifies_ruy_lopez() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join("eco");
        let book = EcoBook::load_from_dir(&dir).expect("failed to load bundled eco.json");
        assert!(
            book.entry_count() > 12_000,
            "expected >12,000 openings, got {}",
            book.entry_count()
        );

        let mut pos = Chess::default();
        let uci_seq = ["e2e4", "e7e5", "g1f3", "b8c6", "f1b5", "a7a6"];
        let mut moves = Vec::new();
        for uci in uci_seq {
            let parsed: shakmaty::uci::UciMove = uci.parse().unwrap();
            let mv = parsed.to_move(&pos).unwrap();
            pos = pos.play(mv).unwrap();
            moves.push(mv);
        }

        let found = book
            .lookup_move_history(&moves, 40)
            .expect("Ruy Lopez should resolve");
        assert!(found.eco.starts_with('C'), "got ECO {}", found.eco);
        assert!(
            found.name.contains("Ruy Lopez"),
            "unexpected opening name: {}",
            found.name
        );
    }
}
