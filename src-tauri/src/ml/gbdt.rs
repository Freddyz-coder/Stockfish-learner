use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::ml::features::{FEATURE_DIM, FEATURE_NAMES};

pub const MAX_BINS: usize = 32;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TreeNode {
    pub is_leaf: bool,
    pub leaf_value: f32,
    pub feature_idx: usize,
    pub threshold: f32,
    pub left: usize,
    pub right: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecisionTree {
    pub nodes: Vec<TreeNode>,
}

impl DecisionTree {
    #[inline]
    pub fn predict_one(&self, features: &[f32; FEATURE_DIM]) -> f32 {
        let mut idx = 0usize;
        loop {
            let node = &self.nodes[idx];
            if node.is_leaf {
                return node.leaf_value;
            }
            if features[node.feature_idx] <= node.threshold {
                idx = node.left;
            } else {
                idx = node.right;
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListwiseGbdtModel {
    pub trees: Vec<DecisionTree>,
    pub learning_rate: f32,
    pub temperature: f32,
    pub feature_importance: Vec<(String, f32)>,
}

impl ListwiseGbdtModel {
    pub fn score_candidates(&self, candidates: &[[f32; FEATURE_DIM]]) -> Vec<f32> {
        let mut logits = vec![0.0f32; candidates.len()];
        let lr = self.learning_rate;
        let inv_temp = 1.0 / self.temperature.max(0.2);
        for tree in &self.trees {
            for (i, feats) in candidates.iter().enumerate() {
                logits[i] += lr * tree.predict_one(feats);
            }
        }
        for v in &mut logits {
            *v *= inv_temp;
        }
        logits
    }

    pub fn predict_probabilities(&self, candidates: &[[f32; FEATURE_DIM]]) -> Vec<f32> {
        let logits = self.score_candidates(candidates);
        softmax_slice(&logits)
    }
}

#[derive(Debug, Clone)]
pub struct PositionGroup {
    pub start: usize,
    pub len: usize,
    pub target_offset: usize,
}

#[derive(Debug, Clone)]
pub struct TrainingHyperParams {
    pub max_trees: usize,
    pub max_depth: usize,
    pub learning_rate: f32,
    pub l2_lambda: f64,
    pub min_child_hessian: f64,
    pub min_split_gain: f64,
    pub row_subsample: f64,
    pub col_subsample: f64,
    pub early_stopping_rounds: usize,
    pub seed: u64,
}

impl Default for TrainingHyperParams {
    fn default() -> Self {
        Self {
            max_trees: 120,
            max_depth: 4,
            learning_rate: 0.08,
            l2_lambda: 5.0,
            min_child_hessian: 2.0,
            min_split_gain: 1e-4,
            row_subsample: 0.85,
            col_subsample: 0.80,
            early_stopping_rounds: 12,
            seed: 0x5EED_C4E5_5A11,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TrainReport {
    pub model: ListwiseGbdtModel,
    pub train_nll: f64,
    pub val_nll: f64,
    pub best_trees: usize,
}

pub fn softmax_slice(logits: &[f32]) -> Vec<f32> {
    if logits.is_empty() {
        return Vec::new();
    }
    let max_v = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let mut probs = Vec::with_capacity(logits.len());
    let mut sum = 0.0f64;
    for &x in logits {
        let e = ((x - max_v) as f64).exp();
        probs.push(e as f32);
        sum += e;
    }
    let inv = if sum > 0.0 { 1.0 / sum } else { 1.0 };
    for p in &mut probs {
        *p = ((*p as f64) * inv) as f32;
    }
    probs
}

pub fn train_listwise_gbdt(
    train_features: &[[f32; FEATURE_DIM]],
    train_groups: &[PositionGroup],
    val_features: &[[f32; FEATURE_DIM]],
    val_groups: &[PositionGroup],
    params: &TrainingHyperParams,
) -> TrainReport {
    if train_groups.is_empty() || train_features.is_empty() {
        return TrainReport {
            model: ListwiseGbdtModel {
                trees: Vec::new(),
                learning_rate: params.learning_rate,
                temperature: 1.0,
                feature_importance: Vec::new(),
            },
            train_nll: 0.0,
            val_nll: 0.0,
            best_trees: 0,
        };
    }

    let bin_spec = FeatureBins::fit(train_features);
    let train_binned = bin_spec.quantize_all(train_features);

    let mut train_preds = vec![0.0f32; train_features.len()];
    let mut val_preds = vec![0.0f32; val_features.len()];

    let mut grads = vec![0.0f64; train_features.len()];
    let mut hessians = vec![0.0f64; train_features.len()];
    let mut feature_gains = [0.0f64; FEATURE_DIM];

    let mut trees = Vec::with_capacity(params.max_trees);
    let mut best_val_nll = f64::INFINITY;
    let mut best_tree_count = 0usize;
    let mut rounds_without_improve = 0usize;
    let mut last_train_nll = 0.0f64;

    let mut rng = SplitMix64::new(params.seed);

    for round in 0..params.max_trees {
        // 1. Compute exact Listwise Softmax gradients & hessians across all position groups
        last_train_nll = compute_listwise_grads(
            train_groups,
            &train_preds,
            &mut grads,
            &mut hessians,
        );

        // 2. Group-level row subsampling (never breaks a position's candidate set)
        let mut active_rows = Vec::with_capacity((train_features.len() as f64 * params.row_subsample) as usize + 64);
        for grp in train_groups {
            if rng.next_f64() <= params.row_subsample || train_groups.len() < 20 {
                for row_idx in grp.start..(grp.start + grp.len) {
                    active_rows.push(row_idx);
                }
            }
        }
        if active_rows.is_empty() {
            active_rows.extend(0..train_features.len());
        }

        // 3. Column subsampling
        let mut active_cols = Vec::with_capacity(FEATURE_DIM);
        for col in 0..FEATURE_DIM {
            if rng.next_f64() <= params.col_subsample {
                active_cols.push(col);
            }
        }
        if active_cols.is_empty() {
            active_cols.extend(0..FEATURE_DIM);
        }

        // 4. Fit histogram tree
        let tree = fit_histogram_tree(
            &train_binned,
            &bin_spec,
            &grads,
            &hessians,
            active_rows,
            &active_cols,
            params,
            &mut feature_gains,
        );

        // 5. Update train & validation raw logits
        let lr = params.learning_rate;
        train_preds
            .par_iter_mut()
            .enumerate()
            .for_each(|(idx, pred)| {
                *pred += lr * tree.predict_one(&train_features[idx]);
            });
        if !val_groups.is_empty() {
            val_preds
                .par_iter_mut()
                .enumerate()
                .for_each(|(idx, pred)| {
                    *pred += lr * tree.predict_one(&val_features[idx]);
                });
        }

        trees.push(tree);

        if !val_groups.is_empty() {
            let val_nll = eval_listwise_nll(val_groups, &val_preds, 1.0);
            if val_nll + 1e-5 < best_val_nll {
                best_val_nll = val_nll;
                best_tree_count = round + 1;
                rounds_without_improve = 0;
            } else {
                rounds_without_improve += 1;
                if rounds_without_improve >= params.early_stopping_rounds {
                    break;
                }
            }
        } else {
            best_tree_count = round + 1;
            best_val_nll = last_train_nll;
        }
    }

    if !val_groups.is_empty() && best_tree_count > 0 {
        trees.truncate(best_tree_count);
    }

    // Recompute validation logits for final pruned tree ensemble and calibrate temperature
    let mut final_val_logits = vec![0.0f32; val_features.len()];
    if !val_groups.is_empty() {
        for tree in &trees {
            for (i, feats) in val_features.iter().enumerate() {
                final_val_logits[i] += params.learning_rate * tree.predict_one(feats);
            }
        }
    }
    let temperature = if !val_groups.is_empty() {
        calibrate_temperature(val_groups, &final_val_logits)
    } else {
        1.0
    };
    let calibrated_val_nll = if !val_groups.is_empty() {
        eval_listwise_nll(val_groups, &final_val_logits, temperature)
    } else {
        last_train_nll
    };

    let gain_sum: f64 = feature_gains.iter().sum();
    let mut importance: Vec<(String, f32)> = FEATURE_NAMES
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let norm = if gain_sum > 0.0 {
                (feature_gains[i] / gain_sum) as f32
            } else {
                0.0
            };
            ((*name).to_string(), norm)
        })
        .collect();
    importance.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

    TrainReport {
        model: ListwiseGbdtModel {
            trees,
            learning_rate: params.learning_rate,
            temperature,
            feature_importance: importance,
        },
        train_nll: last_train_nll,
        val_nll: calibrated_val_nll,
        best_trees: best_tree_count,
    }
}

fn compute_listwise_grads(
    groups: &[PositionGroup],
    preds: &[f32],
    grads: &mut [f64],
    hessians: &mut [f64],
) -> f64 {
    let mut total_nll = 0.0f64;
    for grp in groups {
        let slice = &preds[grp.start..grp.start + grp.len];
        let max_v = slice.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let mut exp_sum = 0.0f64;
        for &v in slice {
            exp_sum += ((v - max_v) as f64).exp();
        }
        let inv_sum = if exp_sum > 0.0 { 1.0 / exp_sum } else { 1.0 };

        for offset in 0..grp.len {
            let idx = grp.start + offset;
            let p = (((slice[offset] - max_v) as f64).exp() * inv_sum).clamp(1e-7, 1.0 - 1e-7);
            let y = if offset == grp.target_offset { 1.0 } else { 0.0 };
            if offset == grp.target_offset {
                total_nll -= p.ln();
            }
            grads[idx] = p - y;
            hessians[idx] = (p * (1.0 - p)).max(1e-5);
        }
    }
    total_nll / (groups.len().max(1) as f64)
}

pub fn eval_listwise_nll(groups: &[PositionGroup], logits: &[f32], temperature: f32) -> f64 {
    if groups.is_empty() {
        return 0.0;
    }
    let inv_t = 1.0 / (temperature.max(0.2) as f64);
    let mut total_nll = 0.0f64;
    for grp in groups {
        let slice = &logits[grp.start..grp.start + grp.len];
        let max_v = slice.iter().copied().fold(f32::NEG_INFINITY, f32::max) as f64 * inv_t;
        let mut exp_sum = 0.0f64;
        for &v in slice {
            exp_sum += ((v as f64) * inv_t - max_v).exp();
        }
        let target_v = (slice[grp.target_offset] as f64) * inv_t - max_v;
        let log_p = target_v - exp_sum.ln();
        total_nll -= log_p;
    }
    total_nll / (groups.len() as f64)
}

fn calibrate_temperature(groups: &[PositionGroup], logits: &[f32]) -> f32 {
    let mut best_t = 1.0f32;
    let mut best_nll = eval_listwise_nll(groups, logits, 1.0);
    for step in 5..=25 {
        let t = (step as f32) * 0.1;
        let nll = eval_listwise_nll(groups, logits, t);
        if nll < best_nll {
            best_nll = nll;
            best_t = t;
        }
    }
    best_t
}

struct FeatureBins {
    thresholds: Vec<Vec<f32>>, // per feature, sorted unique cutpoints (len <= MAX_BINS - 1)
}

impl FeatureBins {
    fn fit(features: &[[f32; FEATURE_DIM]]) -> Self {
        let step = (features.len() / 8192).max(1);
        let thresholds: Vec<Vec<f32>> = (0..FEATURE_DIM)
            .into_par_iter()
            .map(|col| {
                let mut vals: Vec<f32> = features
                    .iter()
                    .step_by(step)
                    .map(|row| row[col])
                    .filter(|v| v.is_finite())
                    .collect();
                vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                let mut cuts = Vec::new();
                if vals.is_empty() {
                    return cuts;
                }
                for q in 1..MAX_BINS {
                    let idx = (q * vals.len()) / MAX_BINS;
                    let candidate = vals[idx.min(vals.len() - 1)];
                    if cuts.last().map(|&prev: &f32| (candidate - prev).abs() > 1e-6).unwrap_or(true) {
                        cuts.push(candidate);
                    }
                }
                cuts
            })
            .collect();
        Self { thresholds }
    }

    #[inline]
    fn bin_of(&self, col: usize, val: f32) -> usize {
        let cuts = &self.thresholds[col];
        cuts.partition_point(|&c| val > c)
    }

    fn quantize_all(&self, features: &[[f32; FEATURE_DIM]]) -> Vec<[u8; FEATURE_DIM]> {
        features
            .par_iter()
            .map(|row| {
                let mut out = [0u8; FEATURE_DIM];
                for col in 0..FEATURE_DIM {
                    out[col] = self.bin_of(col, row[col]) as u8;
                }
                out
            })
            .collect()
    }
}

#[allow(clippy::too_many_arguments)]
fn fit_histogram_tree(
    binned: &[[u8; FEATURE_DIM]],
    bin_spec: &FeatureBins,
    grads: &[f64],
    hessians: &[f64],
    root_rows: Vec<usize>,
    active_cols: &[usize],
    params: &TrainingHyperParams,
    feature_gains: &mut [f64; FEATURE_DIM],
) -> DecisionTree {
    struct PendingNode {
        node_idx: usize,
        depth: usize,
        rows: Vec<usize>,
    }

    let mut nodes = vec![TreeNode {
        is_leaf: true,
        leaf_value: 0.0,
        feature_idx: 0,
        threshold: 0.0,
        left: 0,
        right: 0,
    }];
    let mut queue = vec![PendingNode {
        node_idx: 0,
        depth: 0,
        rows: root_rows,
    }];

    while let Some(PendingNode {
        node_idx,
        depth,
        rows,
    }) = queue.pop()
    {
        let (sum_g, sum_h) = rows.iter().fold((0.0f64, 0.0f64), |(ag, ah), &r| {
            (ag + grads[r], ah + hessians[r])
        });
        let leaf_val = (-sum_g / (sum_h + params.l2_lambda)).clamp(-4.0, 4.0) as f32;

        if depth >= params.max_depth || sum_h < 2.0 * params.min_child_hessian || rows.len() < 4 {
            nodes[node_idx].leaf_value = leaf_val;
            continue;
        }

        let parent_score = (sum_g * sum_g) / (sum_h + params.l2_lambda);
        let best_split = active_cols
            .par_iter()
            .filter_map(|&col| {
                let num_cuts = bin_spec.thresholds[col].len();
                if num_cuts == 0 {
                    return None;
                }
                let num_bins = num_cuts + 1;
                let mut g_hist = [0.0f64; MAX_BINS];
                let mut h_hist = [0.0f64; MAX_BINS];
                for &r in &rows {
                    let b = binned[r][col] as usize;
                    g_hist[b] += grads[r];
                    h_hist[b] += hessians[r];
                }

                let mut gl = 0.0f64;
                let mut hl = 0.0f64;
                let mut best_col_gain = f64::NEG_INFINITY;
                let mut best_bin = 0usize;

                for b in 0..num_cuts {
                    gl += g_hist[b];
                    hl += h_hist[b];
                    let gr = sum_g - gl;
                    let hr = sum_h - hl;
                    if hl < params.min_child_hessian || hr < params.min_child_hessian {
                        continue;
                    }
                    let gain = 0.5
                        * ((gl * gl) / (hl + params.l2_lambda)
                            + (gr * gr) / (hr + params.l2_lambda)
                            - parent_score);
                    if gain > best_col_gain {
                        best_col_gain = gain;
                        best_bin = b;
                    }
                }

                let _ = num_bins;
                if best_col_gain > params.min_split_gain {
                    Some((col, best_bin, best_col_gain))
                } else {
                    None
                }
            })
            .max_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal));

        let Some((best_col, best_bin, best_gain)) = best_split else {
            nodes[node_idx].leaf_value = leaf_val;
            continue;
        };

        let mut left_rows = Vec::with_capacity(rows.len() / 2);
        let mut right_rows = Vec::with_capacity(rows.len() / 2);
        for &r in &rows {
            if (binned[r][best_col] as usize) <= best_bin {
                left_rows.push(r);
            } else {
                right_rows.push(r);
            }
        }
        if left_rows.is_empty() || right_rows.is_empty() {
            nodes[node_idx].leaf_value = leaf_val;
            continue;
        }

        feature_gains[best_col] += best_gain;

        let left_idx = nodes.len();
        nodes.push(TreeNode {
            is_leaf: true,
            leaf_value: 0.0,
            feature_idx: 0,
            threshold: 0.0,
            left: 0,
            right: 0,
        });
        let right_idx = nodes.len();
        nodes.push(TreeNode {
            is_leaf: true,
            leaf_value: 0.0,
            feature_idx: 0,
            threshold: 0.0,
            left: 0,
            right: 0,
        });

        nodes[node_idx] = TreeNode {
            is_leaf: false,
            leaf_value: leaf_val,
            feature_idx: best_col,
            threshold: bin_spec.thresholds[best_col][best_bin],
            left: left_idx,
            right: right_idx,
        };

        queue.push(PendingNode {
            node_idx: right_idx,
            depth: depth + 1,
            rows: right_rows,
        });
        queue.push(PendingNode {
            node_idx: left_idx,
            depth: depth + 1,
            rows: left_rows,
        });
    }

    DecisionTree { nodes }
}

struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / ((1u64 << 53) as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listwise_gbdt_learns_candidate_ranking_preferences() {
        let mut rng = SplitMix64::new(42);
        let make_split = |n_pos: usize, rng: &mut SplitMix64| {
            let mut feats = Vec::new();
            let mut groups = Vec::new();
            for _ in 0..n_pos {
                let start = feats.len();
                let n_cand = 12;
                let mut best_score = f32::NEG_INFINITY;
                let mut best_idx = 0;
                for c in 0..n_cand {
                    let mut row = [0.0f32; FEATURE_DIM];
                    row[36] = (rng.next_f64() as f32) * 2.0 - 1.0; // see_cp
                    row[42] = if rng.next_f64() < 0.25 { 1.0 } else { 0.0 }; // fork
                    row[67] = if rng.next_f64() < 0.3 { 1.0 } else { 0.0 }; // king zone attack
                    let latent = 2.0 * row[42] + 1.5 * row[67] + 0.8 * row[36];
                    if latent > best_score {
                        best_score = latent;
                        best_idx = c;
                    }
                    feats.push(row);
                }
                groups.push(PositionGroup {
                    start,
                    len: n_cand,
                    target_offset: best_idx,
                });
            }
            (feats, groups)
        };

        let (train_x, train_g) = make_split(300, &mut rng);
        let (val_x, val_g) = make_split(60, &mut rng);
        let (test_x, test_g) = make_split(80, &mut rng);

        let report = train_listwise_gbdt(
            &train_x,
            &train_g,
            &val_x,
            &val_g,
            &TrainingHyperParams::default(),
        );
        assert!(!report.model.trees.is_empty());

        let mut top1_hits = 0usize;
        for grp in &test_g {
            let probs = report
                .model
                .predict_probabilities(&test_x[grp.start..grp.start + grp.len]);
            let pred = probs
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
                .unwrap()
                .0;
            if pred == grp.target_offset {
                top1_hits += 1;
            }
        }
        let acc = top1_hits as f64 / test_g.len() as f64;
        assert!(acc > 0.75, "expected >75% top-1 accuracy, got {:.2}%", acc * 100.0);
    }
}
