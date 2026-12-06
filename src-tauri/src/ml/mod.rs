pub mod features;
pub mod gbdt;

use std::collections::HashMap;
use std::fs;
use std::io::Cursor;
use std::ops::ControlFlow;
use std::path::Path;
use std::time::Instant;

use pgn_reader::{RawComment, RawTag, SanPlus, Skip, Visitor};
use serde::{Deserialize, Serialize};
use shakmaty::{Chess, Color, Move, Position};

use crate::db::{SplitGroup, StoredGameRow};
use crate::eco::EcoBook;
use crate::error::{AppError, AppResult};
use crate::ml::features::{
    extract_all_legal_move_features, position_zobrist_u64, MoveBehavioralTags, PositionContext,
    FEATURE_DIM, FEATURE_SCHEMA_VERSION,
};
use crate::ml::gbdt::{
    eval_listwise_nll, train_listwise_gbdt, ListwiseGbdtModel, PositionGroup, TrainingHyperParams,
};

const MAX_TRAIN_POSITIONS: usize = 45_000;
const MAX_VAL_POSITIONS: usize = 8_000;
const MAX_TEST_POSITIONS: usize = 8_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookBucket {
    pub total: usize,
    pub moves: HashMap<String, usize>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EmpiricalBookTable {
    /// Key: "<color>:<zobrist_u64>"
    pub entries: HashMap<String, BookBucket>,
}

impl EmpiricalBookTable {
    pub fn record(&mut self, color: &str, zobrist: u64, uci: &str) {
        let key = format!("{color}:{zobrist}");
        let bucket = self.entries.entry(key).or_insert_with(|| BookBucket {
            total: 0,
            moves: HashMap::new(),
        });
        bucket.total += 1;
        *bucket.moves.entry(uci.to_string()).or_insert(0) += 1;
    }

    pub fn lookup(&self, color: &str, zobrist: u64) -> Option<&BookBucket> {
        let key = format!("{color}:{zobrist}");
        self.entries.get(&key)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RateComparison {
    pub label: String,
    pub actual_rate: f64,
    pub predicted_rate: f64,
    pub abs_diff: f64,
    pub sample_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValidationReport {
    pub train_games: usize,
    pub val_games: usize,
    pub test_games: usize,
    pub train_positions: usize,
    pub val_positions: usize,
    pub test_positions: usize,
    pub trees_trained: usize,
    pub calibrated_temperature: f32,
    pub train_nll: f64,
    pub val_nll: f64,
    pub test_nll: f64,
    pub top1_accuracy: f64,
    pub top3_accuracy: f64,
    pub mrr: f64,
    pub random_baseline_top1: f64,
    pub random_baseline_top3: f64,
    pub heuristic_baseline_top1: f64,
    pub heuristic_baseline_top3: f64,
    pub opening_cosine_similarity: Option<f64>,
    pub tactical_comparisons: Vec<RateComparison>,
    pub exchange_comparisons: Vec<RateComparison>,
    pub inference_p50_ms: f64,
    pub inference_p95_ms: f64,
    pub training_duration_ms: u64,
    pub model_size_bytes: usize,
    pub top_feature_importances: Vec<(String, f32)>,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BehavioralArtifact {
    pub schema_version: i64,
    pub algorithm: String,
    pub official_game_count: usize,
    pub gbdt: ListwiseGbdtModel,
    pub book: EmpiricalBookTable,
    pub validation: ValidationReport,
}

impl BehavioralArtifact {
    pub fn save_to_file(&self, path: &Path) -> AppResult<usize> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_vec(self)?;
        let size = json.len();
        let tmp = path.with_extension("bin.tmp");
        fs::write(&tmp, &json)?;
        fs::rename(&tmp, path)?;
        Ok(size)
    }

    pub fn load_from_file(path: &Path) -> AppResult<Self> {
        let raw = fs::read(path)?;
        let parsed: Self = serde_json::from_slice(&raw)?;
        if parsed.schema_version != FEATURE_SCHEMA_VERSION {
            return Err(AppError::Validation(format!(
                "Model schema version {} incompatible with current {}",
                parsed.schema_version, FEATURE_SCHEMA_VERSION
            )));
        }
        Ok(parsed)
    }

    pub fn profile_confidence(&self) -> f64 {
        ((self.official_game_count as f64) / 500.0).sqrt().clamp(0.15, 1.0)
    }

    pub fn rank_legal_moves(
        &self,
        pos: &Chess,
        ply: usize,
        eco_book: Option<&EcoBook>,
    ) -> Vec<RankedMove> {
        let color_str = match pos.turn() {
            Color::White => "white",
            Color::Black => "black",
        };
        let zob = position_zobrist_u64(pos);
        let ctx = PositionContext {
            ply,
            clock_seconds: None,
            train_piece_priors: None,
        };
        let extracted = extract_all_legal_move_features(pos, &ctx, eco_book);
        if extracted.is_empty() {
            return Vec::new();
        }

        let feat_slice: Vec<[f32; FEATURE_DIM]> = extracted.iter().map(|e| e.features).collect();
        let gbdt_probs = if self.gbdt.trees.is_empty() {
            vec![1.0 / (extracted.len() as f32); extracted.len()]
        } else {
            self.gbdt.predict_probabilities(&feat_slice)
        };

        let book_bucket = self.book.lookup(color_str, zob);
        let (book_weight, book_total) = match book_bucket {
            Some(b) if b.total > 0 => {
                let w = (b.total as f64) / ((b.total as f64) + 4.0);
                (w, b.total as f64)
            }
            _ => (0.0, 0.0),
        };

        let mut ranked = Vec::with_capacity(extracted.len());
        for (idx, item) in extracted.into_iter().enumerate() {
            let p_gbdt = gbdt_probs[idx] as f64;
            let p_model = if let Some(b) = book_bucket {
                let count = *b.moves.get(&item.uci).unwrap_or(&0) as f64;
                let kappa = 5.0;
                let p_book = (count + kappa * p_gbdt) / (book_total + kappa);
                book_weight * p_book + (1.0 - book_weight) * p_gbdt
            } else {
                p_gbdt
            };
            ranked.push(RankedMove {
                uci: item.uci,
                probability: p_model.max(1e-8),
                gbdt_probability: p_gbdt.max(1e-8),
                book_weight,
                tags: item.tags,
            });
        }

        ranked.sort_by(|a, b| {
            b.probability
                .partial_cmp(&a.probability)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        ranked
    }
}

#[derive(Debug, Clone)]
pub struct RankedMove {
    pub uci: String,
    pub probability: f64,
    pub gbdt_probability: f64,
    pub book_weight: f64,
    pub tags: MoveBehavioralTags,
}

struct SplitDataset {
    features: Vec<[f32; FEATURE_DIM]>,
    groups: Vec<PositionGroup>,
    tags: Vec<MoveBehavioralTags>,
    ucis: Vec<String>,
    plies: Vec<usize>,
    zobrists: Vec<u64>,
    colors: Vec<String>,
}

impl SplitDataset {
    fn new() -> Self {
        Self {
            features: Vec::new(),
            groups: Vec::new(),
            tags: Vec::new(),
            ucis: Vec::new(),
            plies: Vec::new(),
            zobrists: Vec::new(),
            colors: Vec::new(),
        }
    }
}

pub fn train_behavioral_model_from_games(
    games: &[StoredGameRow],
    official_game_count: usize,
    eco_book: &EcoBook,
    artifact_path: &Path,
) -> AppResult<BehavioralArtifact> {
    let start_clock = Instant::now();

    let mut train_ds = SplitDataset::new();
    let mut val_ds = SplitDataset::new();
    let mut test_ds = SplitDataset::new();
    let mut book = EmpiricalBookTable::default();

    let mut train_games = 0usize;
    let mut val_games = 0usize;
    let mut test_games = 0usize;

    for game in games {
        let target_split = match game.split_group.as_str() {
            "train" => {
                if train_ds.groups.len() >= MAX_TRAIN_POSITIONS {
                    continue;
                }
                train_games += 1;
                SplitGroup::Train
            }
            "val" => {
                if val_ds.groups.len() >= MAX_VAL_POSITIONS {
                    continue;
                }
                val_games += 1;
                SplitGroup::Val
            }
            "test" => {
                if test_ds.groups.len() >= MAX_TEST_POSITIONS {
                    continue;
                }
                test_games += 1;
                SplitGroup::Test
            }
            _ => continue,
        };

        let target_color = if game.player_color == "black" {
            Color::Black
        } else {
            Color::White
        };

        let played_positions = replay_player_positions(&game.pgn_text, target_color);
        for (ply, pos, played_mv, clk_sec) in played_positions {
            let played_uci = played_mv
                .to_uci(shakmaty::CastlingMode::Standard)
                .to_string();
            let zob = position_zobrist_u64(&pos);

            if target_split == SplitGroup::Train && ply <= 24 {
                book.record(&game.player_color, zob, &played_uci);
            }

            let ctx = PositionContext {
                ply,
                clock_seconds: clk_sec,
                train_piece_priors: None,
            };
            let extracted = extract_all_legal_move_features(&pos, &ctx, Some(eco_book));
            if extracted.len() <= 1 {
                continue;
            }
            let Some(target_offset) = extracted.iter().position(|e| e.uci == played_uci) else {
                continue;
            };

            let ds = match target_split {
                SplitGroup::Train => &mut train_ds,
                SplitGroup::Val => &mut val_ds,
                SplitGroup::Test => &mut test_ds,
                SplitGroup::Excluded => continue,
            };

            let start = ds.features.len();
            let len = extracted.len();
            for item in extracted {
                ds.features.push(item.features);
                ds.tags.push(item.tags);
                ds.ucis.push(item.uci);
            }
            ds.groups.push(PositionGroup {
                start,
                len,
                target_offset,
            });
            ds.plies.push(ply);
            ds.zobrists.push(zob);
            ds.colors.push(game.player_color.clone());
        }
    }

    if train_ds.groups.is_empty() {
        return Err(AppError::Validation(
            "Not enough valid training positions to train a behavioral model.".into(),
        ));
    }

    let report = train_listwise_gbdt(
        &train_ds.features,
        &train_ds.groups,
        &val_ds.features,
        &val_ds.groups,
        &TrainingHyperParams::default(),
    );

    let eval_source = if !test_ds.groups.is_empty() {
        &test_ds
    } else if !val_ds.groups.is_empty() {
        &val_ds
    } else {
        &train_ds
    };

    let mut validation = evaluate_on_split(
        &report.model,
        &book,
        eval_source,
        train_games,
        val_games,
        test_games,
        train_ds.groups.len(),
        val_ds.groups.len(),
        test_ds.groups.len(),
        report.train_nll,
        report.val_nll,
    );

    if test_ds.groups.is_empty() {
        validation.warning = Some(
            "Insufficient held-out test games; metrics reflect validation or training fallback."
                .into(),
        );
    }

    let duration_ms = start_clock.elapsed().as_millis() as u64;
    validation.training_duration_ms = duration_ms;

    let mut artifact = BehavioralArtifact {
        schema_version: FEATURE_SCHEMA_VERSION,
        algorithm: "listwise_gbdt_v1".into(),
        official_game_count,
        gbdt: report.model,
        book,
        validation,
    };

    let model_size_bytes = artifact.save_to_file(artifact_path)?;
    artifact.validation.model_size_bytes = model_size_bytes;
    // Re-save once with exact serialized byte size recorded inside report
    let _ = artifact.save_to_file(artifact_path)?;

    Ok(artifact)
}

#[allow(clippy::too_many_arguments)]
fn evaluate_on_split(
    model: &ListwiseGbdtModel,
    book: &EmpiricalBookTable,
    ds: &SplitDataset,
    train_games: usize,
    val_games: usize,
    test_games: usize,
    train_positions: usize,
    val_positions: usize,
    test_positions: usize,
    train_nll: f64,
    val_nll: f64,
) -> ValidationReport {
    let mut top1_hits = 0usize;
    let mut top3_hits = 0usize;
    let mut mrr_sum = 0.0f64;
    let mut rand_top1 = 0.0f64;
    let mut rand_top3 = 0.0f64;
    let mut heur_top1 = 0usize;
    let mut heur_top3 = 0usize;

    let mut raw_logits = vec![0.0f32; ds.features.len()];
    let mut latencies_ms = Vec::with_capacity(ds.groups.len());

    // Similarity accumulators
    let mut opening_actual: HashMap<String, f64> = HashMap::new();
    let mut opening_pred: HashMap<String, f64> = HashMap::new();

    let mut tac_counts = [(0usize, 0usize); 5]; // capture, check, fork/pin, king_zone, quiet
    let mut exch_counts = [(0usize, 0usize, 0usize); 3]; // B-for-N, Q-trade, doubles-own-pawn (legal_opp, actual_hit, pred_hit)

    for (g_idx, grp) in ds.groups.iter().enumerate() {
        let t0 = Instant::now();
        let slice = &ds.features[grp.start..grp.start + grp.len];
        let mut probs = if model.trees.is_empty() {
            vec![1.0 / (grp.len as f32); grp.len]
        } else {
            let scores = model.score_candidates(slice);
            for (k, &s) in scores.iter().enumerate() {
                raw_logits[grp.start + k] = s * model.temperature.max(0.2);
            }
            gbdt::softmax_slice(&scores)
        };

        // Blend empirical opening book during opening plies
        let ply = ds.plies[g_idx];
        if ply <= 24 {
            if let Some(bucket) = book.lookup(&ds.colors[g_idx], ds.zobrists[g_idx]) {
                let w = (bucket.total as f64) / ((bucket.total as f64) + 4.0);
                let tot = bucket.total as f64;
                for k in 0..grp.len {
                    let uci = &ds.ucis[grp.start + k];
                    let cnt = *bucket.moves.get(uci).unwrap_or(&0) as f64;
                    let p_gbdt = probs[k] as f64;
                    let p_book = (cnt + 5.0 * p_gbdt) / (tot + 5.0);
                    probs[k] = (w * p_book + (1.0 - w) * p_gbdt) as f32;
                }
            }
        }
        latencies_ms.push(t0.elapsed().as_secs_f64() * 1000.0);

        let mut order: Vec<usize> = (0..grp.len).collect();
        order.sort_by(|&a, &b| probs[b].partial_cmp(&probs[a]).unwrap_or(std::cmp::Ordering::Equal));

        let pred_idx = order[0];
        if pred_idx == grp.target_offset {
            top1_hits += 1;
        }
        if order.iter().take(3).any(|&idx| idx == grp.target_offset) {
            top3_hits += 1;
        }
        if let Some(rank_pos) = order.iter().position(|&idx| idx == grp.target_offset) {
            mrr_sum += 1.0 / ((rank_pos + 1) as f64);
        }

        let n_c = grp.len as f64;
        rand_top1 += 1.0 / n_c;
        rand_top3 += (3.0 / n_c).min(1.0);

        // Simple static-SEE + check heuristic baseline
        let mut h_order: Vec<usize> = (0..grp.len).collect();
        h_order.sort_by(|&a, &b| {
            let ta = &ds.tags[grp.start + a];
            let tb = &ds.tags[grp.start + b];
            let sa = ta.see_cp + if ta.is_check { 60 } else { 0 };
            let sb = tb.see_cp + if tb.is_check { 60 } else { 0 };
            sb.cmp(&sa)
        });
        if h_order[0] == grp.target_offset {
            heur_top1 += 1;
        }
        if h_order.iter().take(3).any(|&idx| idx == grp.target_offset) {
            heur_top3 += 1;
        }

        let actual_tag = &ds.tags[grp.start + grp.target_offset];
        let pred_tag = &ds.tags[grp.start + pred_idx];

        if ply <= 16 {
            let a_key = format!("{}:{}", ply, ds.ucis[grp.start + grp.target_offset]);
            let p_key = format!("{}:{}", ply, ds.ucis[grp.start + pred_idx]);
            *opening_actual.entry(a_key).or_insert(0.0) += 1.0;
            *opening_pred.entry(p_key).or_insert(0.0) += 1.0;
        }

        let check_flags = [
            (actual_tag.is_capture, pred_tag.is_capture),
            (actual_tag.is_check, pred_tag.is_check),
            (
                actual_tag.is_fork || actual_tag.is_pin_or_skewer,
                pred_tag.is_fork || pred_tag.is_pin_or_skewer,
            ),
            (actual_tag.is_king_zone_attack, pred_tag.is_king_zone_attack),
            (actual_tag.is_quiet_maneuver, pred_tag.is_quiet_maneuver),
        ];
        for (i, (a, p)) in check_flags.into_iter().enumerate() {
            if a {
                tac_counts[i].0 += 1;
            }
            if p {
                tac_counts[i].1 += 1;
            }
        }

        // Condition exchange comparisons strictly on positions where such a trade was legal
        let has_bn = (0..grp.len).any(|k| ds.tags[grp.start + k].is_bishop_for_knight_trade);
        if has_bn {
            exch_counts[0].0 += 1;
            if actual_tag.is_bishop_for_knight_trade {
                exch_counts[0].1 += 1;
            }
            if pred_tag.is_bishop_for_knight_trade {
                exch_counts[0].2 += 1;
            }
        }
        let has_q = (0..grp.len).any(|k| ds.tags[grp.start + k].is_queen_trade);
        if has_q {
            exch_counts[1].0 += 1;
            if actual_tag.is_queen_trade {
                exch_counts[1].1 += 1;
            }
            if pred_tag.is_queen_trade {
                exch_counts[1].2 += 1;
            }
        }
        let has_dp = (0..grp.len).any(|k| ds.tags[grp.start + k].trade_doubles_own_pawns);
        if has_dp {
            exch_counts[2].0 += 1;
            if actual_tag.trade_doubles_own_pawns {
                exch_counts[2].1 += 1;
            }
            if pred_tag.trade_doubles_own_pawns {
                exch_counts[2].2 += 1;
            }
        }
    }

    let n = ds.groups.len().max(1) as f64;
    let test_nll = eval_listwise_nll(&ds.groups, &raw_logits, model.temperature);

    latencies_ms.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let p50 = percentile(&latencies_ms, 0.50);
    let p95 = percentile(&latencies_ms, 0.95);

    let tac_labels = [
        "Captures",
        "Checks",
        "Forks / Pins",
        "King-Zone Attacks",
        "Quiet Maneuvers",
    ];
    let tactical_comparisons = tac_labels
        .iter()
        .enumerate()
        .map(|(i, lbl)| {
            let act = tac_counts[i].0 as f64 / n;
            let pre = tac_counts[i].1 as f64 / n;
            RateComparison {
                label: (*lbl).to_string(),
                actual_rate: act,
                predicted_rate: pre,
                abs_diff: (act - pre).abs(),
                sample_count: ds.groups.len(),
            }
        })
        .collect();

    let exch_labels = [
        "Bishop-for-Knight Trades",
        "Queen Trades",
        "Trades Doubling Own Pawns",
    ];
    let exchange_comparisons = exch_labels
        .iter()
        .enumerate()
        .map(|(i, lbl)| {
            let opp = exch_counts[i].0;
            let act = if opp > 0 { exch_counts[i].1 as f64 / opp as f64 } else { 0.0 };
            let pre = if opp > 0 { exch_counts[i].2 as f64 / opp as f64 } else { 0.0 };
            RateComparison {
                label: (*lbl).to_string(),
                actual_rate: act,
                predicted_rate: pre,
                abs_diff: (act - pre).abs(),
                sample_count: opp,
            }
        })
        .collect();

    let opening_cosine_similarity = cosine_similarity_maps(&opening_actual, &opening_pred);

    ValidationReport {
        train_games,
        val_games,
        test_games,
        train_positions,
        val_positions,
        test_positions,
        trees_trained: model.trees.len(),
        calibrated_temperature: model.temperature,
        train_nll,
        val_nll,
        test_nll,
        top1_accuracy: top1_hits as f64 / n,
        top3_accuracy: top3_hits as f64 / n,
        mrr: mrr_sum / n,
        random_baseline_top1: rand_top1 / n,
        random_baseline_top3: rand_top3 / n,
        heuristic_baseline_top1: heur_top1 as f64 / n,
        heuristic_baseline_top3: heur_top3 as f64 / n,
        opening_cosine_similarity,
        tactical_comparisons,
        exchange_comparisons,
        inference_p50_ms: p50,
        inference_p95_ms: p95,
        training_duration_ms: 0,
        model_size_bytes: 0,
        top_feature_importances: model.feature_importance.iter().take(12).cloned().collect(),
        warning: None,
    }
}

fn cosine_similarity_maps(a: &HashMap<String, f64>, b: &HashMap<String, f64>) -> Option<f64> {
    if a.is_empty() || b.is_empty() {
        return None;
    }
    let norm_a: f64 = a.values().map(|v| v * v).sum::<f64>().sqrt();
    let norm_b: f64 = b.values().map(|v| v * v).sum::<f64>().sqrt();
    if norm_a <= 0.0 || norm_b <= 0.0 {
        return None;
    }
    let mut dot = 0.0f64;
    for (k, &va) in a {
        if let Some(&vb) = b.get(k) {
            dot += va * vb;
        }
    }
    Some((dot / (norm_a * norm_b)).clamp(0.0, 1.0))
}

fn percentile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * q).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

struct ReplayVisitor {
    pos: Chess,
    target_color: Color,
    ply: usize,
    pending_clock: Option<f32>,
    out: Vec<(usize, Chess, Move, Option<f32>)>,
    skip_variant: bool,
}

impl ReplayVisitor {
    fn new(target_color: Color) -> Self {
        Self {
            pos: Chess::default(),
            target_color,
            ply: 0,
            pending_clock: None,
            out: Vec::new(),
            skip_variant: false,
        }
    }
}

impl Visitor for ReplayVisitor {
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
            if self.pos.turn() == self.target_color {
                self.out.push((self.ply, self.pos.clone(), mv, self.pending_clock));
            }
            if let Ok(next) = self.pos.clone().play(mv) {
                self.pos = next;
                self.ply += 1;
                self.pending_clock = None;
            }
        }
        ControlFlow::Continue(())
    }

    fn comment(&mut self, _movetext: &mut Self::Movetext, comment: RawComment<'_>) -> ControlFlow<Self::Output> {
        let text = String::from_utf8_lossy(comment.as_bytes());
        if let Some(secs) = parse_pgn_clock_seconds(&text) {
            if let Some(last) = self.out.last_mut() {
                if last.0 + 1 == self.ply && last.3.is_none() {
                    last.3 = Some(secs);
                }
            }
        }
        ControlFlow::Continue(())
    }

    fn end_game(&mut self, _movetext: Self::Movetext) -> Self::Output {}
}

pub fn replay_player_positions(
    pgn_text: &str,
    target_color: Color,
) -> Vec<(usize, Chess, Move, Option<f32>)> {
    let mut visitor = ReplayVisitor::new(target_color);
    let mut reader = pgn_reader::Reader::new(Cursor::new(pgn_text.as_bytes()));
    let _ = reader.read_game(&mut visitor);
    if visitor.skip_variant {
        Vec::new()
    } else {
        visitor.out
    }
}

pub fn parse_pgn_clock_seconds(comment: &str) -> Option<f32> {
    let start = comment.find("[%clk ")? + 6;
    let rest = &comment[start..];
    let end = rest.find(']')?;
    let time_str = rest[..end].trim();
    let parts: Vec<&str> = time_str.split(':').collect();
    match parts.as_slice() {
        [h, m, s] => {
            let hf = h.parse::<f32>().ok()?;
            let mf = m.parse::<f32>().ok()?;
            let sf = s.parse::<f32>().ok()?;
            Some(hf * 3600.0 + mf * 60.0 + sf)
        }
        [m, s] => {
            let mf = m.parse::<f32>().ok()?;
            let sf = s.parse::<f32>().ok()?;
            Some(mf * 60.0 + sf)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn trains_and_evaluates_on_synthetic_player_corpus() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join("eco");
        let eco = EcoBook::load_from_dir(&dir).unwrap();

        let mut games = Vec::new();
        let sample_pgns = [
            "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 Nf6 5. O-O Be7 6. Re1 b5 7. Bb3 d6 8. c3 O-O 9. h3 1-0",
            "1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 4. c3 Nf6 5. d3 d6 6. O-O a6 7. Bb3 Ba7 8. Nbd2 O-O 1-0",
            "1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nf6 5. Nc3 a6 6. Be3 e5 7. Nb3 Be6 8. f3 Be7 1-0",
        ];
        for i in 0..15 {
            let split = if i < 11 {
                "train"
            } else if i < 13 {
                "val"
            } else {
                "test"
            };
            games.push(StoredGameRow {
                id: i as i64,
                source_category: "platform_human".into(),
                player_color: "white".into(),
                result: "win".into(),
                speed: Some("blitz".into()),
                played_at: None,
                eco_code: Some("C65".into()),
                opening_name: Some("Ruy Lopez".into()),
                ply_count: 16,
                has_evals: false,
                has_clocks: false,
                split_group: split.into(),
                pgn_text: sample_pgns[i % sample_pgns.len()].into(),
            });
        }

        let tmp_model = std::env::temp_dir().join(format!(
            "sf_learner_model_test_{}.bin",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));

        let artifact = train_behavioral_model_from_games(&games, 15, &eco, &tmp_model).unwrap();
        assert!(artifact.validation.top1_accuracy > artifact.validation.random_baseline_top1);
        assert!(artifact.validation.model_size_bytes > 0);
        let reloaded = BehavioralArtifact::load_from_file(&tmp_model).unwrap();
        let ranked = reloaded.rank_legal_moves(&Chess::default(), 0, Some(&eco));
        assert_eq!(ranked[0].uci, "e2e4");
        let _ = fs::remove_file(&tmp_model);
    }
}
