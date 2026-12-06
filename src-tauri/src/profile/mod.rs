use std::collections::HashMap;
use std::io::Cursor;
use std::ops::ControlFlow;

use chrono::Utc;
use pgn_reader::{RawComment, RawTag, SanPlus, Skip, Visitor};
use serde::{Deserialize, Serialize};
use shakmaty::{Chess, Color, Position};

use crate::db::{ProfileMetricRecord, StoredGameRow};
use crate::engine::EngineManager;
use crate::error::AppResult;
use crate::ml::features::{extract_all_legal_move_features, PositionContext};
use crate::ml::parse_pgn_clock_seconds;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpeningStatEntry {
    pub eco: String,
    pub name: String,
    pub color: String,
    pub games: usize,
    pub wins: usize,
    pub draws: usize,
    pub losses: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetailedProfileMetric {
    pub metric_key: String,
    pub label: String,
    pub category: String,
    pub epistemic_type: String, // "measured" | "heuristic"
    pub numerator: usize,
    pub denominator: usize,
    pub value: Option<f64>,
    pub ci_low: Option<f64>,
    pub ci_high: Option<f64>,
    pub reliability: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerProfileSummary {
    pub metrics: Vec<DetailedProfileMetric>,
    pub top_openings: Vec<OpeningStatEntry>,
    pub unavailable_from_pgn: Vec<String>,
    pub games_analyzed: usize,
    pub positions_analyzed: usize,
}

#[derive(Default)]
struct Counter {
    num: usize,
    den: usize,
}

impl Counter {
    fn hit(&mut self, cond: bool) {
        self.den += 1;
        if cond {
            self.num += 1;
        }
    }
}

pub fn build_player_profile(games: &[StoredGameRow]) -> (PlayerProfileSummary, Vec<ProfileMetricRecord>) {
    let mut openings_map: HashMap<(String, String, String), (usize, usize, usize, usize)> =
        HashMap::new();

    let mut c_castle_any = Counter::default();
    let mut c_castle_k = Counter::default();
    let mut c_castle_q = Counter::default();
    let mut c_capture = Counter::default();
    let mut c_check = Counter::default();
    let mut c_bn_trade = Counter::default();
    let mut c_q_trade = Counter::default();
    let mut c_double_pawn_trade = Counter::default();

    let mut c_win_cap_conv = Counter::default();
    let mut c_fork_conv = Counter::default();
    let mut c_threat_escape = Counter::default();
    let mut c_leaves_hanging = Counter::default();

    let mut c_kz_attack = Counter::default();
    let mut c_pawn_break = Counter::default();
    let mut c_def_relief = Counter::default();
    let mut c_quiet = Counter::default();

    let mut c_clock_cov = Counter::default();
    let mut c_low_clock = Counter::default();

    let mut c_eval_blunder = Counter::default();
    let mut acpl_sum = 0.0f64;
    let mut acpl_n = 0usize;

    let mut total_positions = 0usize;
    let max_games_for_profile = games.len().min(600);

    for game in games.iter().take(max_games_for_profile) {
        let eco = game.eco_code.clone().unwrap_or_else(|| "?".into());
        let oname = game
            .opening_name
            .clone()
            .unwrap_or_else(|| "Unclassified Opening".into());
        let entry = openings_map
            .entry((game.player_color.clone(), eco, oname))
            .or_insert((0, 0, 0, 0));
        entry.0 += 1;
        match game.result.as_str() {
            "win" => entry.1 += 1,
            "draw" => entry.2 += 1,
            _ => entry.3 += 1,
        }

        c_clock_cov.hit(game.has_clocks);

        let target_color = if game.player_color == "black" {
            Color::Black
        } else {
            Color::White
        };

        let turns = replay_with_annotations(&game.pgn_text, target_color);
        let mut game_castled_k = false;
        let mut game_castled_q = false;
        let mut could_castle = false;

        for step in turns {
            total_positions += 1;
            let ctx = PositionContext {
                ply: step.ply,
                clock_seconds: step.clock_sec,
                train_piece_priors: None,
            };
            let extracted = extract_all_legal_move_features(&step.pos, &ctx, None);
            let Some(played) = extracted.iter().find(|e| e.uci == step.uci) else {
                continue;
            };

            if extracted.iter().any(|e| e.tags.is_castling) {
                could_castle = true;
            }
            if played.tags.is_kingside_castle {
                game_castled_k = true;
            }
            if played.tags.is_queenside_castle {
                game_castled_q = true;
            }

            c_capture.hit(played.tags.is_capture);
            c_check.hit(played.tags.is_check);

            if extracted.iter().any(|e| e.tags.is_bishop_for_knight_trade) {
                c_bn_trade.hit(played.tags.is_bishop_for_knight_trade);
            }
            if extracted.iter().any(|e| e.tags.is_queen_trade) {
                c_q_trade.hit(played.tags.is_queen_trade);
            }
            if extracted.iter().any(|e| e.tags.trade_doubles_own_pawns) {
                c_double_pawn_trade.hit(played.tags.trade_doubles_own_pawns);
            }

            if extracted.iter().any(|e| e.tags.is_winning_capture) {
                c_win_cap_conv.hit(played.tags.is_winning_capture);
            }
            if extracted.iter().any(|e| e.tags.is_fork) {
                c_fork_conv.hit(played.tags.is_fork);
            }
            if extracted.iter().any(|e| e.tags.escapes_threat) {
                c_threat_escape.hit(played.tags.escapes_threat);
            }

            c_leaves_hanging.hit(played.tags.leaves_hanging);
            c_kz_attack.hit(played.tags.is_king_zone_attack);
            c_pawn_break.hit(played.tags.is_pawn_break);
            c_def_relief.hit(played.tags.is_defensive_relief);
            c_quiet.hit(played.tags.is_quiet_maneuver);

            if let Some(clk) = step.clock_sec {
                c_low_clock.hit(clk < 30.0);
            }
            if let Some(cpl) = step.cp_loss_from_pgn {
                acpl_sum += cpl as f64;
                acpl_n += 1;
                c_eval_blunder.hit(cpl >= 200);
            }
        }

        if could_castle || game_castled_k || game_castled_q {
            c_castle_any.hit(game_castled_k || game_castled_q);
            c_castle_k.hit(game_castled_k);
            c_castle_q.hit(game_castled_q);
        }
    }

    let mut top_openings: Vec<OpeningStatEntry> = openings_map
        .into_iter()
        .map(|((color, eco, name), (games, wins, draws, losses))| OpeningStatEntry {
            eco,
            name,
            color,
            games,
            wins,
            draws,
            losses,
        })
        .collect();
    top_openings.sort_by(|a, b| b.games.cmp(&a.games));
    top_openings.truncate(15);

    let now = Utc::now().to_rfc3339();
    let specs = vec![
        ("castling_any_rate", "Castling Frequency", "opening", "measured", c_castle_any, "Share of games with legal castling where you castled."),
        ("castling_kingside_rate", "Kingside Castling (O-O)", "opening", "measured", c_castle_k, "Share of games where you castled kingside."),
        ("castling_queenside_rate", "Queenside Castling (O-O-O)", "opening", "measured", c_castle_q, "Share of games where you castled queenside."),
        ("exchange_bn_rate", "Bishop-for-Knight Trade Rate", "exchange", "measured", c_bn_trade, "When a B-for-N capture was legal, how often you took it."),
        ("exchange_queen_rate", "Queen Exchange Rate", "exchange", "measured", c_q_trade, "When a queen trade was legal, how often you traded queens."),
        ("exchange_double_pawn_rate", "Trades Doubling Own Pawns", "exchange", "measured", c_double_pawn_trade, "When a capture doubled your own pawns, how often you accepted."),
        ("capture_rate", "Overall Capture Rate", "positional", "measured", c_capture, "Fraction of your moves that are captures."),
        ("check_rate", "Checking Move Rate", "positional", "measured", c_check, "Fraction of your moves that give check."),
        ("clock_coverage_rate", "Clock Tag Coverage", "clock", "measured", c_clock_cov, "Games containing PGN [%clk] timestamps."),
        ("low_clock_move_share", "Moves Under 30s Clock", "clock", "measured", c_low_clock, "Share of clocked moves played with <30s remaining."),
        ("tactical_win_cap_conv", "Winning SEE Capture Conversion", "tactical", "heuristic", c_win_cap_conv, "Heuristic: played a positive-SEE capture when one existed."),
        ("tactical_fork_conv", "1-Ply Fork Conversion", "tactical", "heuristic", c_fork_conv, "Heuristic: played a 1-ply fork when one existed."),
        ("tactical_threat_escape", "Threatened Piece Rescue Rate", "tactical", "heuristic", c_threat_escape, "Heuristic: moved an attacked piece to safety when possible."),
        ("tactical_leaves_hanging", "Moves Leaving Piece Hanging", "tactical", "heuristic", c_leaves_hanging, "Heuristic: moves after which a friendly piece appears undefended/at risk."),
        ("style_king_zone_attack", "King-Zone Pressure Rate", "positional", "heuristic", c_kz_attack, "Heuristic: moves attacking or adding attackers to the enemy king zone."),
        ("style_pawn_break", "Pawn Break Rate", "positional", "heuristic", c_pawn_break, "Heuristic: non-capture pawn pushes challenging enemy pawns."),
        ("style_defensive_relief", "Defensive Relief Rate", "positional", "heuristic", c_def_relief, "Heuristic: moves resolving checks or reducing hanging material."),
        ("style_quiet_maneuver", "Quiet Maneuvering Rate", "positional", "heuristic", c_quiet, "Heuristic: non-capture, non-check, non-pawn-break positioning moves."),
        ("engine_pgn_blunder_rate", "Annotated Blunder Rate (>=200 cp)", "engine", "heuristic", c_eval_blunder, "Measured strictly on positions carrying PGN [%eval] annotations."),
    ];

    let mut detailed = Vec::with_capacity(specs.len() + 1);
    let mut db_records = Vec::with_capacity(specs.len() + 1);

    for (key, label, category, epistemic, cnt, desc) in specs {
        let (val, ci_low, ci_high) = if cnt.den > 0 {
            let p = cnt.num as f64 / cnt.den as f64;
            let (lo, hi) = wilson_interval(cnt.num, cnt.den);
            (Some(p), Some(lo), Some(hi))
        } else {
            (None, None, None)
        };
        let rel = reliability_label(cnt.den);
        detailed.push(DetailedProfileMetric {
            metric_key: key.to_string(),
            label: label.to_string(),
            category: category.to_string(),
            epistemic_type: epistemic.to_string(),
            numerator: cnt.num,
            denominator: cnt.den,
            value: val,
            ci_low,
            ci_high,
            reliability: rel,
            description: desc.to_string(),
        });
        db_records.push(ProfileMetricRecord {
            metric_key: key.to_string(),
            category: category.to_string(),
            epistemic_type: epistemic.to_string(),
            numerator: cnt.num,
            denominator: cnt.den,
            value: val,
            ci_low,
            ci_high,
            updated_at: now.clone(),
        });
    }

    if acpl_n > 0 {
        let mean_acpl = acpl_sum / (acpl_n as f64);
        detailed.push(DetailedProfileMetric {
            metric_key: "engine_pgn_acpl".into(),
            label: "Annotated Avg Centipawn Loss".into(),
            category: "engine".into(),
            epistemic_type: "heuristic".into(),
            numerator: acpl_sum.round() as usize,
            denominator: acpl_n,
            value: Some(mean_acpl),
            ci_low: None,
            ci_high: None,
            reliability: reliability_label(acpl_n),
            description: "Mean centipawn loss across positions already containing [%eval] tags in PGNs.".into(),
        });
        db_records.push(ProfileMetricRecord {
            metric_key: "engine_pgn_acpl".into(),
            category: "engine".into(),
            epistemic_type: "heuristic".into(),
            numerator: acpl_sum.round() as usize,
            denominator: acpl_n,
            value: Some(mean_acpl),
            ci_low: None,
            ci_high: None,
            updated_at: now,
        });
    }

    let summary = PlayerProfileSummary {
        metrics: detailed,
        top_openings,
        unavailable_from_pgn: vec![
            "Cognitive calculation depth (how many plies ahead you mentally calculated) cannot be observed from PGNs.".into(),
            "Rejected candidate moves considered during your think time are not recorded in PGNs.".into(),
            "Visual scan path / why a tactical capture was overlooked (time blindness vs intentional gambit) is unavailable without annotations.".into(),
        ],
        games_analyzed: max_games_for_profile,
        positions_analyzed: total_positions,
    };

    (summary, db_records)
}

/// Optional bounded selective Stockfish evaluation (single-PV at modest depth on <= `max_positions`
/// representative positions) so objective ACPL & blunder rate can be measured without full MultiPV passes.
pub async fn run_selective_engine_calibration(
    engine: &EngineManager,
    custom_path: Option<&str>,
    allow_system: bool,
    data_stockfish_dir: &std::path::Path,
    games: &[StoredGameRow],
    max_positions: usize,
    depth: u32,
) -> AppResult<(f64, usize, usize)> {
    let mut sampled = Vec::new();
    let step_games = (games.len() / 30).max(1);
    for game in games.iter().step_by(step_games) {
        let color = if game.player_color == "black" {
            Color::Black
        } else {
            Color::White
        };
        let turns = replay_with_annotations(&game.pgn_text, color);
        for t in turns.into_iter().skip(4).step_by(5) {
            sampled.push((t.pos, t.uci));
            if sampled.len() >= max_positions {
                break;
            }
        }
        if sampled.len() >= max_positions {
            break;
        }
    }

    if sampled.is_empty() {
        return Ok((0.0, 0, 0));
    }

    let mut total_cpl = 0.0f64;
    let mut blunders = 0usize;
    let mut count = 0usize;

    for (pos, played_uci) in sampled {
        let fen_before = shakmaty::fen::Fen::from_position(&pos, shakmaty::EnPassantMode::Legal).to_string();
        let best = engine
            .evaluate_position(
                custom_path,
                allow_system,
                data_stockfish_dir,
                &fen_before,
                depth.clamp(6, 14),
                1,
                None,
                false,
                1500,
            )
            .await?;
        let Some(best_eval) = best.first() else { continue };
        let cpl = if best_eval.uci == played_uci {
            0
        } else {
            let played_eval = engine
                .evaluate_position(
                    custom_path,
                    allow_system,
                    data_stockfish_dir,
                    &fen_before,
                    depth.clamp(6, 14),
                    1,
                    Some(std::slice::from_ref(&played_uci)),
                    false,
                    1500,
                )
                .await?;
            played_eval
                .first()
                .map(|pe| (best_eval.score_cp - pe.score_cp).max(0))
                .unwrap_or(0)
        };
        total_cpl += cpl as f64;
        if cpl >= 200 {
            blunders += 1;
        }
        count += 1;
    }

    let mean = if count > 0 { total_cpl / count as f64 } else { 0.0 };
    Ok((mean, blunders, count))
}

pub fn wilson_interval(successes: usize, trials: usize) -> (f64, f64) {
    if trials == 0 {
        return (0.0, 1.0);
    }
    let z = 1.96f64;
    let n = trials as f64;
    let p = successes as f64 / n;
    let z2 = z * z;
    let denom = 1.0 + z2 / n;
    let center = (p + z2 / (2.0 * n)) / denom;
    let half = (z * ((p * (1.0 - p) + z2 / (4.0 * n)) / n).sqrt()) / denom;
    ((center - half).clamp(0.0, 1.0), (center + half).clamp(0.0, 1.0))
}

pub fn reliability_label(sample_count: usize) -> String {
    match sample_count {
        0..=19 => "Insufficient data (<20)".into(),
        20..=99 => "Early estimate (20–99)".into(),
        100..=499 => "Moderate sample (100–499)".into(),
        _ => "Strong sample (500+)".into(),
    }
}

struct TurnAnnotation {
    ply: usize,
    pos: Chess,
    uci: String,
    clock_sec: Option<f32>,
    cp_loss_from_pgn: Option<i32>,
}

struct ProfilePgnVisitor {
    pos: Chess,
    target_color: Color,
    ply: usize,
    turns: Vec<TurnAnnotation>,
    prev_eval_cp: Option<i32>,
    skip_variant: bool,
}

impl ProfilePgnVisitor {
    fn new(target_color: Color) -> Self {
        Self {
            pos: Chess::default(),
            target_color,
            ply: 0,
            turns: Vec::new(),
            prev_eval_cp: None,
            skip_variant: false,
        }
    }
}

impl Visitor for ProfilePgnVisitor {
    type Tags = ();
    type Movetext = ();
    type Output = ();

    fn begin_tags(&mut self) -> ControlFlow<Self::Output, Self::Tags> {
        ControlFlow::Continue(())
    }

    fn tag(&mut self, _tags: &mut Self::Tags, key: &[u8], value: RawTag<'_>) -> ControlFlow<Self::Output> {
        if key == b"Variant" {
            let val = String::from_utf8_lossy(value.as_bytes());
            if val != "Standard" && !val.is_empty() {
                self.skip_variant = true;
            }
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
            let uci = mv.to_uci(shakmaty::CastlingMode::Standard).to_string();
            if self.pos.turn() == self.target_color {
                self.turns.push(TurnAnnotation {
                    ply: self.ply,
                    pos: self.pos.clone(),
                    uci,
                    clock_sec: None,
                    cp_loss_from_pgn: None,
                });
            }
            if let Ok(next) = self.pos.clone().play(mv) {
                self.pos = next;
                self.ply += 1;
            }
        }
        ControlFlow::Continue(())
    }

    fn comment(&mut self, _movetext: &mut Self::Movetext, comment: RawComment<'_>) -> ControlFlow<Self::Output> {
        let text = String::from_utf8_lossy(comment.as_bytes());
        let clk = parse_pgn_clock_seconds(&text);
        let eval_white_cp = parse_pgn_eval_cp(&text);

        let moved_color = !self.pos.turn();
        if moved_color == self.target_color {
            if let Some(last) = self.turns.last_mut() {
                if last.ply + 1 == self.ply {
                    if last.clock_sec.is_none() {
                        last.clock_sec = clk;
                    }
                    if let (Some(prev), Some(curr)) = (self.prev_eval_cp, eval_white_cp) {
                        let loss = match self.target_color {
                            Color::White => (prev - curr).max(0),
                            Color::Black => (curr - prev).max(0),
                        };
                        last.cp_loss_from_pgn = Some(loss.min(1500));
                    }
                }
            }
        }
        if eval_white_cp.is_some() {
            self.prev_eval_cp = eval_white_cp;
        }
        ControlFlow::Continue(())
    }

    fn end_game(&mut self, _movetext: Self::Movetext) -> Self::Output {}
}

fn replay_with_annotations(pgn_text: &str, target_color: Color) -> Vec<TurnAnnotation> {
    let mut visitor = ProfilePgnVisitor::new(target_color);
    let mut reader = pgn_reader::Reader::new(Cursor::new(pgn_text.as_bytes()));
    let _ = reader.read_game(&mut visitor);
    if visitor.skip_variant {
        Vec::new()
    } else {
        visitor.turns
    }
}

fn parse_pgn_eval_cp(comment: &str) -> Option<i32> {
    let start = comment.find("[%eval ")? + 7;
    let rest = &comment[start..];
    let end = rest.find(']')?;
    let val = rest[..end].trim();
    if let Some(mate_str) = val.strip_prefix('#') {
        let m = mate_str.parse::<i32>().ok()?;
        Some(if m > 0 { 1500 } else { -1500 })
    } else {
        let pawns = val.parse::<f64>().ok()?;
        Some((pawns * 100.0).round().clamp(-1500.0, 1500.0) as i32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_profile_metrics_and_wilson_cis() {
        let games = vec![StoredGameRow {
            id: 1,
            source_category: "platform_human".into(),
            player_color: "white".into(),
            result: "win".into(),
            speed: Some("blitz".into()),
            played_at: None,
            eco_code: Some("C50".into()),
            opening_name: Some("Italian Game".into()),
            ply_count: 14,
            has_evals: true,
            has_clocks: true,
            split_group: "train".into(),
            pgn_text: "1. e4 {[%clk 0:03:00] [%eval 0.25]} e5 {[%clk 0:03:00] [%eval 0.25]} 2. Nf3 {[%clk 0:02:58] [%eval 0.30]} Nc6 {[%clk 0:02:57] [%eval 0.30]} 3. Bc4 {[%clk 0:02:55] [%eval 0.20]} Bc5 {[%clk 0:02:56] [%eval 0.25]} 4. O-O {[%clk 0:02:52] [%eval 0.20]} Nf6 1-0".into(),
        }];

        let (summary, records) = build_player_profile(&games);
        assert_eq!(summary.games_analyzed, 1);
        assert!(!summary.unavailable_from_pgn.is_empty());
        assert!(records.iter().any(|r| r.metric_key == "castling_kingside_rate" && r.numerator == 1));
        assert!(records.iter().any(|r| r.metric_key == "engine_pgn_acpl"));
    }
}
