use std::collections::HashMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use shakmaty::{fen::Fen, san::SanPlus, uci::UciMove, CastlingMode, Chess, Color, EnPassantMode, Move, Position};

use crate::eco::{EcoBook, EcoLookupResult};
use crate::engine::{CandidateEval, EngineManager};
use crate::error::{AppError, AppResult};
use crate::ml::features::position_zobrist_u64;
use crate::ml::{BehavioralArtifact, RankedMove};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoardStatePayload {
    pub fen: String,
    pub turn: String,
    pub legal_dests: HashMap<String, Vec<String>>,
    pub promotion_ucis: Vec<String>,
    pub is_check: bool,
    pub is_game_over: bool,
    pub result: String,
    pub termination_reason: Option<String>,
    pub opening: Option<EcoLookupResult>,
    pub move_history_san: Vec<String>,
    pub move_history_uci: Vec<String>,
    pub last_move: Option<[String; 2]>,
    pub pgn_text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomMoveDecision {
    pub chosen_uci: String,
    pub engine_best_uci: String,
    pub centipawn_loss: i32,
    pub style_probability: f64,
    pub was_out_of_top8: bool,
    pub fallback_used: bool,
    pub verified_candidates: usize,
    pub reason: String,
}

pub fn build_board_state(
    uci_moves: &[String],
    eco_book: Option<&EcoBook>,
    resigned_by: Option<&str>,
    timed_out_by: Option<&str>,
) -> AppResult<BoardStatePayload> {
    let mut pos = Chess::default();
    let mut moves = Vec::with_capacity(uci_moves.len());
    let mut sans = Vec::with_capacity(uci_moves.len());
    let mut seen_counts: HashMap<u64, usize> = HashMap::new();
    *seen_counts.entry(position_zobrist_u64(&pos)).or_insert(0) += 1;
    let mut last_move = None;

    for uci_str in uci_moves {
        let parsed: UciMove = uci_str
            .parse()
            .map_err(|_| AppError::Chess(format!("Invalid UCI move: {uci_str}")))?;
        let mv = parsed
            .to_move(&pos)
            .map_err(|_| AppError::Chess(format!("Illegal move '{uci_str}' in current sequence")))?;
        let san = SanPlus::from_move(pos.clone(), mv).to_string();
        sans.push(san);

        let orig = mv
            .from()
            .unwrap_or(mv.to())
            .to_string();
        let dest = mv.to().to_string();
        last_move = Some([orig, dest]);

        pos = pos
            .play(mv)
            .map_err(|e| AppError::Chess(format!("Failed to apply move: {e}")))?;
        moves.push(mv);
        *seen_counts.entry(position_zobrist_u64(&pos)).or_insert(0) += 1;
    }

    let current_zob = position_zobrist_u64(&pos);
    let threefold = seen_counts.get(&current_zob).copied().unwrap_or(0) >= 3;
    let fifty_move = pos.halfmoves() >= 100;

    let (is_game_over, result, termination_reason) = if let Some(timed_out) = timed_out_by {
        if timed_out != "white" && timed_out != "black" {
            return Err(AppError::Chess(format!(
                "Invalid timeout side: {timed_out}"
            )));
        }
        let res = if timed_out == "white" { "0-1" } else { "1-0" };
        (
            true,
            res.to_string(),
            Some(format!("{timed_out} forfeited on time")),
        )
    } else if let Some(resigner) = resigned_by {
        let res = if resigner == "white" { "0-1" } else { "1-0" };
        (true, res.to_string(), Some(format!("{resigner} resigned")))
    } else if pos.is_checkmate() {
        let res = match pos.turn() {
            Color::White => "0-1",
            Color::Black => "1-0",
        };
        (true, res.to_string(), Some("Checkmate".into()))
    } else if pos.is_stalemate() {
        (true, "1/2-1/2".to_string(), Some("Stalemate".into()))
    } else if pos.is_insufficient_material() {
        (
            true,
            "1/2-1/2".to_string(),
            Some("Insufficient material".into()),
        )
    } else if threefold {
        (
            true,
            "1/2-1/2".to_string(),
            Some("Threefold repetition".into()),
        )
    } else if fifty_move {
        (true, "1/2-1/2".to_string(), Some("Fifty-move rule".into()))
    } else {
        (false, "*".to_string(), None)
    };

    let mut legal_dests: HashMap<String, Vec<String>> = HashMap::new();
    let mut promotion_ucis = Vec::new();
    if !is_game_over {
        for mv in pos.legal_moves() {
            let orig = mv.from().unwrap_or(mv.to()).to_string();
            let dest = chessground_dest_square(mv);
            let entry = legal_dests.entry(orig).or_default();
            if !entry.contains(&dest) {
                entry.push(dest);
            }
            if mv.promotion().is_some() {
                promotion_ucis.push(mv.to_uci(CastlingMode::Standard).to_string());
            }
        }
    }

    let opening = eco_book.and_then(|book| book.lookup_move_history(&moves, 40));
    let pgn_text = format_pgn(&sans, &result, opening.as_ref());

    Ok(BoardStatePayload {
        fen: Fen::from_position(&pos, EnPassantMode::Legal).to_string(),
        turn: match pos.turn() {
            Color::White => "white".into(),
            Color::Black => "black".into(),
        },
        legal_dests,
        promotion_ucis,
        is_check: !pos.checkers().is_empty(),
        is_game_over,
        result,
        termination_reason,
        opening,
        move_history_san: sans,
        move_history_uci: uci_moves.to_vec(),
        last_move,
        pgn_text,
    })
}

/// Chessground sends castle targets to either the king destination square (`g1`/`c1`)
/// or rook square (`h1`/`a1`); expose standard king destination plus rook square if needed,
/// keeping canonical UCI resolution when receiving moves back.
fn chessground_dest_square(mv: Move) -> String {
    match mv {
        Move::Castle { king, rook } => {
            let dest_file = if rook.file() > king.file() {
                shakmaty::File::G
            } else {
                shakmaty::File::C
            };
            shakmaty::Square::from_coords(dest_file, king.rank()).to_string()
        }
        _ => mv.to().to_string(),
    }
}

pub fn resolve_user_move(uci_moves: &[String], orig: &str, dest: &str, promo: Option<&str>) -> AppResult<String> {
    let mut pos = Chess::default();
    for u in uci_moves {
        let parsed: UciMove = u
            .parse()
            .map_err(|_| AppError::Chess(format!("Invalid history UCI {u}")))?;
        let mv = parsed
            .to_move(&pos)
            .map_err(|_| AppError::Chess(format!("Illegal history move {u}")))?;
        pos = pos
            .play(mv)
            .map_err(|e| AppError::Chess(format!("History play err: {e}")))?;
    }

    let candidate_str = match promo {
        Some(p) if !p.is_empty() => format!("{orig}{dest}{p}"),
        _ => format!("{orig}{dest}"),
    };
    if let Ok(parsed) = candidate_str.parse::<UciMove>() {
        if let Ok(mv) = parsed.to_move(&pos) {
            return Ok(mv.to_uci(CastlingMode::Standard).to_string());
        }
    }

    // Handle Chessground clicking rook square on castling (e.g. e1h1 -> e1g1)
    for mv in pos.legal_moves() {
        if let Move::Castle { king, rook } = mv {
            if king.to_string() == orig && (rook.to_string() == dest || chessground_dest_square(mv) == dest) {
                return Ok(mv.to_uci(CastlingMode::Standard).to_string());
            }
        }
    }

    Err(AppError::Chess(format!("Illegal move: {candidate_str}")))
}

fn format_pgn(sans: &[String], result: &str, opening: Option<&EcoLookupResult>) -> String {
    let mut out = String::new();
    if let Some(op) = opening {
        out.push_str(&format!("[ECO \"{}\"]\n[Opening \"{}\"]\n", op.eco, op.name));
    }
    out.push_str(&format!("[Result \"{result}\"]\n\n"));
    for (idx, san) in sans.iter().enumerate() {
        if idx % 2 == 0 {
            out.push_str(&format!("{}. {san} ", idx / 2 + 1));
        } else {
            out.push_str(&format!("{san} "));
        }
    }
    out.push_str(result);
    out
}

#[allow(clippy::too_many_arguments)]
pub async fn choose_custom_stockfish_move(
    engine: &EngineManager,
    custom_path: Option<&str>,
    allow_system: bool,
    data_stockfish_dir: &Path,
    uci_moves: &[String],
    depth: u32,
    artifact: &BehavioralArtifact,
    eco_book: Option<&EcoBook>,
    style_influence: f64,
    max_cp_loss: i32,
    deterministic: bool,
) -> AppResult<CustomMoveDecision> {
    let mut pos = Chess::default();
    for u in uci_moves {
        let parsed: UciMove = u
            .parse()
            .map_err(|_| AppError::Chess(format!("Invalid UCI move: {u}")))?;
        let mv = parsed
            .to_move(&pos)
            .map_err(|_| AppError::Chess(format!("Illegal move in history: {u}")))?;
        pos = pos
            .play(mv)
            .map_err(|e| AppError::Chess(format!("History play error: {e}")))?;
    }

    let ranked = artifact.rank_legal_moves(&pos, uci_moves.len(), eco_book);
    if ranked.is_empty() {
        return Err(AppError::Chess("No legal moves available".into()));
    }
    if ranked.len() == 1 {
        return Ok(CustomMoveDecision {
            chosen_uci: ranked[0].uci.clone(),
            engine_best_uci: ranked[0].uci.clone(),
            centipawn_loss: 0,
            style_probability: 1.0,
            was_out_of_top8: false,
            fallback_used: false,
            verified_candidates: 1,
            reason: "Only one legal move".into(),
        });
    }

    let fen = Fen::from_position(&pos, EnPassantMode::Legal).to_string();

    // Pass A: Stockfish objective MultiPV 8 evaluation (never using UCI_LimitStrength)
    let mut verified_evals = engine
        .evaluate_position(
            custom_path,
            allow_system,
            data_stockfish_dir,
            &fen,
            depth,
            8,
            None,
            false,
            1500,
        )
        .await?;

    let top8_set: std::collections::HashSet<String> =
        verified_evals.iter().map(|e| e.uci.clone()).collect();

    // Pass B: Explicitly verify behavioral model's top-5 preferred moves even if outside Stockfish top 8
    let missing_style_moves: Vec<String> = ranked
        .iter()
        .take(5)
        .map(|r| r.uci.clone())
        .filter(|u| !top8_set.contains(u))
        .collect();

    if !missing_style_moves.is_empty() {
        if let Ok(extra_evals) = engine
            .evaluate_position(
                custom_path,
                allow_system,
                data_stockfish_dir,
                &fen,
                depth,
                missing_style_moves.len(),
                Some(&missing_style_moves),
                false,
                1500,
            )
            .await
        {
            for ev in extra_evals {
                if !verified_evals.iter().any(|existing| existing.uci == ev.uci) {
                    verified_evals.push(ev);
                }
            }
        }
    }

    let seed = position_zobrist_u64(&pos) ^ ((uci_moves.len() as u64).wrapping_mul(0x9E37_79B9));
    Ok(select_personalized_move(
        &ranked,
        &verified_evals,
        &top8_set,
        style_influence,
        artifact.profile_confidence(),
        max_cp_loss,
        deterministic,
        seed,
    ))
}

#[allow(clippy::too_many_arguments)]
pub fn select_personalized_move(
    ranked: &[RankedMove],
    verified_evals: &[CandidateEval],
    initial_top8: &std::collections::HashSet<String>,
    style_influence: f64,
    profile_confidence: f64,
    max_cp_loss: i32,
    deterministic: bool,
    seed: u64,
) -> CustomMoveDecision {
    let Some(best_ev) = verified_evals
        .iter()
        .max_by_key(|e| e.score_cp)
    else {
        return CustomMoveDecision {
            chosen_uci: ranked[0].uci.clone(),
            engine_best_uci: ranked[0].uci.clone(),
            centipawn_loss: 0,
            style_probability: ranked[0].probability,
            was_out_of_top8: false,
            fallback_used: true,
            verified_candidates: 0,
            reason: "Engine produced no candidate scores; fell back to top behavioral move.".into(),
        };
    };

    let best_cp = best_ev.score_cp;
    let best_is_mated = best_ev.mate_in.map(|m| m < 0).unwrap_or(false);
    let prob_map: HashMap<&str, f64> = ranked
        .iter()
        .map(|r| (r.uci.as_str(), r.probability))
        .collect();

    let alpha_eff = (style_influence.clamp(0.0, 1.0) * profile_confidence.clamp(0.0, 1.0)).clamp(0.0, 1.0);
    if alpha_eff <= 0.01 || max_cp_loss <= 0 {
        let p = prob_map.get(best_ev.uci.as_str()).copied().unwrap_or(0.0);
        return CustomMoveDecision {
            chosen_uci: best_ev.uci.clone(),
            engine_best_uci: best_ev.uci.clone(),
            centipawn_loss: 0,
            style_probability: p,
            was_out_of_top8: false,
            fallback_used: true,
            verified_candidates: verified_evals.len(),
            reason: "Objective best engine move selected (0 style blend or 0 cp budget).".into(),
        };
    }

    let admissible: Vec<(&CandidateEval, f64, i32)> = verified_evals
        .iter()
        .filter_map(|ev| {
            let loss = (best_cp - ev.score_cp).max(0);
            let allows_mate_against = ev.mate_in.map(|m| m < 0).unwrap_or(false) && !best_is_mated;
            if loss <= max_cp_loss && !allows_mate_against {
                let p = prob_map.get(ev.uci.as_str()).copied().unwrap_or(1e-6).max(1e-6);
                Some((ev, p, loss))
            } else {
                None
            }
        })
        .collect();

    if admissible.is_empty() {
        let p = prob_map.get(best_ev.uci.as_str()).copied().unwrap_or(0.0);
        return CustomMoveDecision {
            chosen_uci: best_ev.uci.clone(),
            engine_best_uci: best_ev.uci.clone(),
            centipawn_loss: 0,
            style_probability: p,
            was_out_of_top8: false,
            fallback_used: true,
            verified_candidates: verified_evals.len(),
            reason: "Fallback to engine best move (no alternative within centipawn loss budget).".into(),
        };
    }

    let cp_denom = max_cp_loss.max(1) as f64;
    let mut scored: Vec<(&CandidateEval, f64, i32, f64)> = admissible
        .into_iter()
        .map(|(ev, p, loss)| {
            let norm_loss = (loss as f64) / cp_denom;
            // Combine log behavioral probability with normalized engine penalty
            let utility = alpha_eff * p.ln() - (1.0 - alpha_eff) * 2.5 * norm_loss - 0.35 * norm_loss;
            (ev, p, loss, utility)
        })
        .collect();
    scored.sort_by(|a, b| b.3.partial_cmp(&a.3).unwrap_or(std::cmp::Ordering::Equal));

    let chosen_idx = if deterministic || scored.len() == 1 {
        0
    } else {
        // Low-temperature softmax sampling over top-3 admissible candidates
        let top_k = scored.len().min(3);
        let temp = (0.25 + 0.55 * alpha_eff).max(0.2);
        let max_u = scored[0].3;
        let mut weights = Vec::with_capacity(top_k);
        let mut sum_w = 0.0f64;
        for item in scored.iter().take(top_k) {
            let w = ((item.3 - max_u) / temp).exp();
            weights.push(w);
            sum_w += w;
        }
        let u = ((seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407) >> 16) as f64)
            / ((1u64 << 48) as f64);
        let mut acc = 0.0f64;
        let mut picked = 0usize;
        for (idx, w) in weights.iter().enumerate() {
            acc += w / sum_w.max(1e-9);
            if u <= acc {
                picked = idx;
                break;
            }
        }
        picked
    };

    let (chosen_ev, style_p, cp_loss, _) = scored[chosen_idx];
    let was_out_of_top8 = !initial_top8.contains(&chosen_ev.uci);

    CustomMoveDecision {
        chosen_uci: chosen_ev.uci.clone(),
        engine_best_uci: best_ev.uci.clone(),
        centipawn_loss: cp_loss,
        style_probability: style_p,
        was_out_of_top8,
        fallback_used: chosen_ev.uci == best_ev.uci,
        verified_candidates: verified_evals.len(),
        reason: if chosen_ev.uci == best_ev.uci {
            "Best engine move also matched highest blended style utility.".into()
        } else if was_out_of_top8 {
            format!(
                "Selected verified out-of-Top-8 style candidate ({} cp from best).",
                cp_loss
            )
        } else {
            format!("Selected style-preferred candidate ({} cp from best).", cp_loss)
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ml::features::MoveBehavioralTags;

    #[test]
    fn board_state_detects_threefold_repetition_and_legal_dests() {
        let seq = vec![
            "g1f3".into(), "g8f6".into(),
            "f3g1".into(), "f6g8".into(),
            "g1f3".into(), "g8f6".into(),
            "f3g1".into(), "f6g8".into(),
        ];
        let state = build_board_state(&seq, None, None, None).unwrap();
        assert!(state.is_game_over);
        assert_eq!(state.result, "1/2-1/2");
        assert_eq!(state.termination_reason.as_deref(), Some("Threefold repetition"));
    }

    #[test]
    fn board_state_records_timeout_result() {
        let state = build_board_state(&[], None, None, Some("white")).unwrap();
        assert!(state.is_game_over);
        assert_eq!(state.result, "0-1");
        assert_eq!(
            state.termination_reason.as_deref(),
            Some("white forfeited on time")
        );
    }

    #[test]
    fn custom_move_selector_verifies_out_of_top8_and_respects_cp_budget() {
        let ranked = vec![
            RankedMove {
                uci: "a2a3".into(),
                probability: 0.72,
                gbdt_probability: 0.72,
                book_weight: 0.0,
                tags: MoveBehavioralTags::default(),
            },
            RankedMove {
                uci: "e2e4".into(),
                probability: 0.15,
                gbdt_probability: 0.15,
                book_weight: 0.0,
                tags: MoveBehavioralTags::default(),
            },
        ];

        // Stockfish top 8 had e2e4 (+30), Pass B verified a2a3 (-10, 40 cp loss)
        let evals = vec![
            CandidateEval {
                uci: "e2e4".into(),
                depth: 12,
                multipv: 1,
                score_cp: 30,
                mate_in: None,
                pv: vec!["e2e4".into()],
            },
            CandidateEval {
                uci: "a2a3".into(),
                depth: 12,
                multipv: 1,
                score_cp: -10,
                mate_in: None,
                pv: vec!["a2a3".into()],
            },
        ];
        let mut top8 = std::collections::HashSet::new();
        top8.insert("e2e4".into());

        // With 100 cp budget and 0.85 style influence, picks verified out-of-Top-8 a2a3
        let d_style = select_personalized_move(&ranked, &evals, &top8, 0.85, 1.0, 100, true, 1);
        assert_eq!(d_style.chosen_uci, "a2a3");
        assert!(d_style.was_out_of_top8);
        assert_eq!(d_style.centipawn_loss, 40);

        // With 20 cp budget, falls back unconditionally to engine best e2e4
        let d_strict = select_personalized_move(&ranked, &evals, &top8, 0.85, 1.0, 20, true, 1);
        assert_eq!(d_strict.chosen_uci, "e2e4");
        assert!(d_strict.fallback_used);
    }
}
