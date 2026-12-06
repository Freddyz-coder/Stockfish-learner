use std::collections::HashMap;

use shakmaty::{
    attacks, Bitboard, Board, Chess, Color, EnPassantMode, File, Move, Position, Rank, Role,
    Square, zobrist::Zobrist64,
};

use crate::eco::EcoBook;

pub const FEATURE_SCHEMA_VERSION: i64 = 1;
pub const FEATURE_DIM: usize = 72;

pub const FEATURE_NAMES: [&str; FEATURE_DIM] = [
    // 0..14: Global position context (STM normalized)
    "game_phase",
    "ply_norm",
    "material_diff_cp",
    "own_queens",
    "own_rooks",
    "own_bishops",
    "own_knights",
    "own_pawns",
    "opp_queens",
    "opp_rooks",
    "opp_bishops",
    "opp_knights",
    "opp_pawns",
    "stm_in_check",
    // 14..20: Castling / pair / tension / optional clock context
    "own_has_bishop_pair",
    "opp_has_bishop_pair",
    "own_castled_proxy",
    "opp_castled_proxy",
    "has_clock_info",
    "low_clock_flag",
    // 20..33: Move geometry & piece role
    "move_piece_pawn",
    "move_piece_knight",
    "move_piece_bishop",
    "move_piece_rook",
    "move_piece_queen",
    "move_piece_king",
    "orig_centrality",
    "dest_centrality",
    "dest_rank_stm",
    "rank_delta_stm",
    "chebyshev_distance",
    "is_castling",
    "is_promotion",
    // 33..47: Tactical & board vision (shakmaty SEE & bitboard rays)
    "is_capture",
    "captured_value_cp",
    "mvv_lva_score",
    "see_cp",
    "is_winning_capture",
    "is_losing_capture",
    "gives_check",
    "gives_double_check",
    "gives_checkmate",
    "creates_fork",
    "creates_pin_or_skewer",
    "discovers_attack",
    "escapes_hanging_threat",
    "leaves_friendly_hanging",
    // 47..56: Exchange tendencies
    "is_equal_trade",
    "trade_bishop_for_knight",
    "trade_knight_for_bishop",
    "trade_queen_for_queen",
    "trade_gives_up_bishop_pair",
    "trade_when_ahead",
    "trade_when_behind",
    "trade_doubles_own_pawns",
    "trade_doubles_opp_pawns",
    // 56..67: Pawn structure & positional
    "is_pawn_break",
    "doubled_pawn_delta_self",
    "isolated_pawn_delta_self",
    "passed_pawn_delta_self",
    "advances_passed_pawn",
    "lands_on_outpost",
    "center_control_delta",
    "mobility_delta",
    "develops_minor_piece",
    "rook_to_open_or_semi_open",
    "connects_rooks",
    // 67..72: Attack / Defense / Prophylaxis / Book continuity
    "attacks_opp_king_zone",
    "king_zone_attackers_delta",
    "sacrificial_attack",
    "advances_into_enemy_half",
    "lands_on_eco_book",
];

#[derive(Debug, Clone, Default)]
pub struct MoveBehavioralTags {
    pub is_capture: bool,
    pub is_check: bool,
    pub is_checkmate: bool,
    pub is_fork: bool,
    pub is_pin_or_skewer: bool,
    pub is_winning_capture: bool,
    pub escapes_threat: bool,
    pub leaves_hanging: bool,
    pub is_bishop_for_knight_trade: bool,
    pub is_queen_trade: bool,
    pub trade_doubles_own_pawns: bool,
    pub is_king_zone_attack: bool,
    pub is_pawn_break: bool,
    pub is_defensive_relief: bool,
    pub is_quiet_maneuver: bool,
    pub is_castling: bool,
    pub is_kingside_castle: bool,
    pub is_queenside_castle: bool,
    pub see_cp: i32,
}

#[derive(Debug, Clone)]
pub struct ExtractedMove {
    pub mv: Move,
    pub uci: String,
    pub features: [f32; FEATURE_DIM],
    pub tags: MoveBehavioralTags,
}

#[derive(Debug, Clone, Default)]
pub struct PositionContext {
    pub ply: usize,
    pub clock_seconds: Option<f32>,
    pub train_piece_priors: Option<HashMap<Role, f32>>,
}

pub fn role_value_cp(role: Role) -> i32 {
    match role {
        Role::Pawn => 100,
        Role::Knight => 320,
        Role::Bishop => 330,
        Role::Rook => 500,
        Role::Queen => 900,
        Role::King => 20_000,
    }
}

pub fn position_zobrist_u64(pos: &Chess) -> u64 {
    let z: Zobrist64 = pos.zobrist_hash(EnPassantMode::Legal);
    z.0
}

pub fn extract_all_legal_move_features(
    pos: &Chess,
    ctx: &PositionContext,
    eco_book: Option<&EcoBook>,
) -> Vec<ExtractedMove> {
    let legal = pos.legal_moves();
    let stm = pos.turn();
    let opp = !stm;
    let board = pos.board();

    let pos_feats = compute_position_features(pos, board, stm, opp, ctx);
    let opp_king_sq = board.king_of(opp);
    let own_king_sq = board.king_of(stm);
    let pre_king_attackers = opp_king_sq
        .map(|ksq| count_king_zone_attackers(board, stm, ksq))
        .unwrap_or(0);
    let pre_center_ctrl = center_control_score(board, stm);
    let pre_mobility = pseudo_mobility_count(board, stm);
    let (pre_doubled, pre_isolated, pre_passed) = pawn_structure_counts(board, stm);
    let (pre_opp_doubled, _, _) = pawn_structure_counts(board, opp);
    let opp_pawns_bb = board.by_color(opp) & board.by_role(Role::Pawn);

    let pre_hanging_count = count_hanging_friendly_pieces(board, stm);
    let stm_in_check = !pos.checkers().is_empty();

    let mut out = Vec::with_capacity(legal.len());
    for mv in legal {
        let mut feats = [0.0f32; FEATURE_DIM];
        feats[..20].copy_from_slice(&pos_feats);

        let moved_role = mv.role();
        match moved_role {
            Role::Pawn => feats[20] = 1.0,
            Role::Knight => feats[21] = 1.0,
            Role::Bishop => feats[22] = 1.0,
            Role::Rook => feats[23] = 1.0,
            Role::Queen => feats[24] = 1.0,
            Role::King => feats[25] = 1.0,
        }

        let orig = mv.from().unwrap_or(mv.to());
        let dest = mv.to();
        feats[26] = square_centrality(orig);
        feats[27] = square_centrality(dest);
        let dest_rank_stm = stm_rank(dest, stm) as f32;
        let orig_rank_stm = stm_rank(orig, stm) as f32;
        feats[28] = dest_rank_stm / 7.0;
        feats[29] = (dest_rank_stm - orig_rank_stm) / 7.0;
        let cheb = (orig.file() as i32 - dest.file() as i32)
            .abs()
            .max((orig.rank() as i32 - dest.rank() as i32).abs());
        feats[30] = (cheb as f32) / 7.0;

        let is_castle = mv.is_castle();
        let is_promo = mv.promotion().is_some();
        feats[31] = bool_f32(is_castle);
        feats[32] = bool_f32(is_promo);

        let is_capture = mv.is_capture();
        let captured_role = if mv.is_en_passant() {
            Some(Role::Pawn)
        } else {
            board.role_at(dest)
        };
        let cap_val = captured_role.map(role_value_cp).unwrap_or(0);
        let moved_val = role_value_cp(moved_role);

        feats[33] = bool_f32(is_capture);
        feats[34] = (cap_val as f32) / 900.0;
        feats[35] = if is_capture {
            ((cap_val * 10 - moved_val) as f32) / 9000.0
        } else {
            0.0
        };

        // Static Exchange Evaluation on destination square
        let see_val = static_exchange_eval(board, stm, mv);
        feats[36] = (see_val.clamp(-1200, 1200) as f32) / 900.0;
        let is_winning_cap = is_capture && see_val > 40;
        let is_losing_cap = is_capture && see_val < -40;
        feats[37] = bool_f32(is_winning_cap);
        feats[38] = bool_f32(is_losing_cap);

        let was_orig_attacked = is_square_at_risk(board, stm, orig);

        let next_pos = match pos.clone().play(mv) {
            Ok(p) => p,
            Err(_) => continue,
        };
        let next_board = next_pos.board();

        let gives_check = !next_pos.checkers().is_empty();
        let gives_double_check = next_pos.checkers().count() >= 2;
        let gives_checkmate = next_pos.is_checkmate();
        feats[39] = bool_f32(gives_check);
        feats[40] = bool_f32(gives_double_check);
        feats[41] = bool_f32(gives_checkmate);

        let is_fork = detects_fork(next_board, stm, dest, mv.promotion().unwrap_or(moved_role));
        let is_pin_skewer = detects_pin_or_skewer(next_board, stm, dest, mv.promotion().unwrap_or(moved_role));
        let discovers_atk = detects_discovered_attack(board, next_board, stm, orig, own_king_sq);
        let dest_safe = !is_square_at_risk(next_board, stm, dest);
        let escapes_threat = was_orig_attacked && dest_safe && !is_losing_cap;
        let post_hanging = count_hanging_friendly_pieces(next_board, stm);
        let leaves_hanging = post_hanging > pre_hanging_count || (is_capture == false && !dest_safe && see_val < -50);

        feats[42] = bool_f32(is_fork);
        feats[43] = bool_f32(is_pin_skewer);
        feats[44] = bool_f32(discovers_atk);
        feats[45] = bool_f32(escapes_threat);
        feats[46] = bool_f32(leaves_hanging);

        // Exchange features
        let is_equal_trade = is_capture && (see_val.abs() <= 40) && cap_val == moved_val;
        let is_b_for_n = is_capture && moved_role == Role::Bishop && captured_role == Some(Role::Knight);
        let is_n_for_b = is_capture && moved_role == Role::Knight && captured_role == Some(Role::Bishop);
        let is_q_trade = is_capture && moved_role == Role::Queen && captured_role == Some(Role::Queen);
        let own_bishops_before = (board.by_color(stm) & board.by_role(Role::Bishop)).count();
        let gives_up_bpair = own_bishops_before == 2
            && moved_role == Role::Bishop
            && is_capture
            && see_val.abs() <= 50;
        let mat_diff = material_diff_cp(board, stm);
        let (post_doubled, post_isolated, post_passed) = pawn_structure_counts(next_board, stm);
        let (post_opp_doubled, _, _) = pawn_structure_counts(next_board, opp);
        let doubles_own = post_doubled > pre_doubled;
        let doubles_opp = post_opp_doubled > pre_opp_doubled;

        feats[47] = bool_f32(is_equal_trade);
        feats[48] = bool_f32(is_b_for_n);
        feats[49] = bool_f32(is_n_for_b);
        feats[50] = bool_f32(is_q_trade);
        feats[51] = bool_f32(gives_up_bpair);
        feats[52] = bool_f32((is_equal_trade || is_b_for_n || is_n_for_b || is_q_trade) && mat_diff > 90);
        feats[53] = bool_f32((is_equal_trade || is_b_for_n || is_n_for_b || is_q_trade) && mat_diff < -90);
        feats[54] = bool_f32(is_capture && doubles_own);
        feats[55] = bool_f32(is_capture && doubles_opp);

        // Pawn structure & positional
        let is_pawn_break = moved_role == Role::Pawn
            && !is_capture
            && (attacks::pawn_attacks(stm, dest) & opp_pawns_bb).any();
        let lands_outpost = (moved_role == Role::Knight || moved_role == Role::Bishop)
            && dest_rank_stm >= 3.0
            && dest_rank_stm <= 5.0
            && is_outpost_square(board, stm, dest);
        let post_center = center_control_score(next_board, stm);
        let post_mob = pseudo_mobility_count(next_board, stm);
        let develops_minor = (moved_role == Role::Knight || moved_role == Role::Bishop)
            && orig_rank_stm == 0.0
            && dest_rank_stm >= 1.0
            && ctx.ply <= 28;
        let rook_open = moved_role == Role::Rook && is_open_or_semi_open_file(next_board, stm, dest.file());
        let rooks_connected = rooks_are_connected(next_board, stm);

        feats[56] = bool_f32(is_pawn_break);
        feats[57] = (post_doubled as f32 - pre_doubled as f32) / 3.0;
        feats[58] = (post_isolated as f32 - pre_isolated as f32) / 3.0;
        feats[59] = (post_passed as f32 - pre_passed as f32) / 3.0;
        feats[60] = bool_f32(moved_role == Role::Pawn && post_passed >= pre_passed && post_passed > 0 && dest_rank_stm >= 4.0);
        feats[61] = bool_f32(lands_outpost);
        feats[62] = ((post_center - pre_center_ctrl) as f32) / 8.0;
        feats[63] = ((post_mob as i32 - pre_mobility as i32) as f32) / 16.0;
        feats[64] = bool_f32(develops_minor);
        feats[65] = bool_f32(rook_open);
        feats[66] = bool_f32(rooks_connected);

        // Attack / defense / prophylaxis / book
        let post_king_attackers = opp_king_sq
            .map(|ksq| count_king_zone_attackers(next_board, stm, ksq))
            .unwrap_or(0);
        let attacks_kz = opp_king_sq
            .map(|ksq| {
                let kz = attacks::king_attacks(ksq) | Bitboard::from_square(ksq);
                let atk = piece_attacks_from(next_board, stm, mv.promotion().unwrap_or(moved_role), dest);
                (atk & kz).any()
            })
            .unwrap_or(false);
        let sac_attack = see_val < -80 && (gives_check || post_king_attackers > pre_king_attackers);
        let lands_eco = eco_book
            .map(|book| book.lookup_position(&next_pos).is_some())
            .unwrap_or(false);

        feats[67] = bool_f32(attacks_kz);
        feats[68] = ((post_king_attackers as i32 - pre_king_attackers as i32) as f32) / 4.0;
        feats[69] = bool_f32(sac_attack);
        feats[70] = bool_f32(dest_rank_stm >= 4.0);
        feats[71] = bool_f32(lands_eco);

        let is_kingside_castle = matches!(mv, Move::Castle { rook, king } if rook.file() > king.file());
        let is_queenside_castle = matches!(mv, Move::Castle { rook, king } if rook.file() < king.file());
        let is_defensive_relief = stm_in_check || escapes_threat || (!is_capture && post_hanging < pre_hanging_count);
        let is_quiet_maneuver = !is_capture && !gives_check && !is_castle && !is_pawn_break && !attacks_kz;

        let tags = MoveBehavioralTags {
            is_capture,
            is_check: gives_check,
            is_checkmate: gives_checkmate,
            is_fork,
            is_pin_or_skewer: is_pin_skewer,
            is_winning_capture: is_winning_cap,
            escapes_threat,
            leaves_hanging,
            is_bishop_for_knight_trade: is_b_for_n,
            is_queen_trade: is_q_trade,
            trade_doubles_own_pawns: is_capture && doubles_own,
            is_king_zone_attack: attacks_kz || post_king_attackers > pre_king_attackers,
            is_pawn_break,
            is_defensive_relief,
            is_quiet_maneuver,
            is_castling: is_castle,
            is_kingside_castle,
            is_queenside_castle,
            see_cp: see_val,
        };

        out.push(ExtractedMove {
            uci: mv.to_uci(shakmaty::CastlingMode::Standard).to_string(),
            mv,
            features: feats,
            tags,
        });
    }

    out
}

fn compute_position_features(
    pos: &Chess,
    board: &Board,
    stm: Color,
    opp: Color,
    ctx: &PositionContext,
) -> [f32; 20] {
    let mut f = [0.0f32; 20];
    let own_q = (board.by_color(stm) & board.by_role(Role::Queen)).count() as f32;
    let own_r = (board.by_color(stm) & board.by_role(Role::Rook)).count() as f32;
    let own_b = (board.by_color(stm) & board.by_role(Role::Bishop)).count() as f32;
    let own_n = (board.by_color(stm) & board.by_role(Role::Knight)).count() as f32;
    let own_p = (board.by_color(stm) & board.by_role(Role::Pawn)).count() as f32;

    let opp_q = (board.by_color(opp) & board.by_role(Role::Queen)).count() as f32;
    let opp_r = (board.by_color(opp) & board.by_role(Role::Rook)).count() as f32;
    let opp_b = (board.by_color(opp) & board.by_role(Role::Bishop)).count() as f32;
    let opp_n = (board.by_color(opp) & board.by_role(Role::Knight)).count() as f32;
    let opp_p = (board.by_color(opp) & board.by_role(Role::Pawn)).count() as f32;

    let phase_raw = (own_q + opp_q) * 4.0 + (own_r + opp_r) * 2.0 + (own_b + opp_b + own_n + opp_n);
    f[0] = (phase_raw / 24.0).clamp(0.0, 1.0);
    f[1] = ((ctx.ply as f32) / 120.0).clamp(0.0, 1.5);
    f[2] = ((material_diff_cp(board, stm) as f32) / 1500.0).clamp(-2.0, 2.0);
    f[3] = own_q;
    f[4] = own_r;
    f[5] = own_b;
    f[6] = own_n;
    f[7] = own_p;
    f[8] = opp_q;
    f[9] = opp_r;
    f[10] = opp_b;
    f[11] = opp_n;
    f[12] = opp_p;
    f[13] = bool_f32(!pos.checkers().is_empty());
    f[14] = bool_f32(own_b >= 2.0);
    f[15] = bool_f32(opp_b >= 2.0);
    f[16] = bool_f32(king_looks_castled(board, stm));
    f[17] = bool_f32(king_looks_castled(board, opp));
    if let Some(clk) = ctx.clock_seconds {
        f[18] = 1.0;
        f[19] = bool_f32(clk < 30.0);
    }
    f
}

fn material_diff_cp(board: &Board, stm: Color) -> i32 {
    let mut score = 0i32;
    for role in [Role::Pawn, Role::Knight, Role::Bishop, Role::Rook, Role::Queen] {
        let own = (board.by_color(stm) & board.by_role(role)).count() as i32;
        let opp = (board.by_color(!stm) & board.by_role(role)).count() as i32;
        score += (own - opp) * role_value_cp(role);
    }
    score
}

/// Static Exchange Evaluation (SEE) on the destination square of `mv`.
pub fn static_exchange_eval(board: &Board, stm: Color, mv: Move) -> i32 {
    let dest = mv.to();
    let orig = mv.from().unwrap_or(dest);
    let mut gain = [0i32; 32];
    let mut depth = 0usize;

    let captured_val = if mv.is_en_passant() {
        role_value_cp(Role::Pawn)
    } else if let Some(r) = board.role_at(dest) {
        role_value_cp(r)
    } else {
        0
    };

    gain[0] = captured_val;
    let mut attacker_role = mv.promotion().unwrap_or_else(|| mv.role());
    if let Some(promo) = mv.promotion() {
        gain[0] += role_value_cp(promo) - role_value_cp(Role::Pawn);
    }

    let mut occ = board.occupied();
    occ.toggle(orig);
    if mv.is_en_passant() {
        let ep_cap_sq = Square::from_coords(dest.file(), orig.rank());
        occ.discard(ep_cap_sq);
    }

    let mut side = !stm;
    loop {
        depth += 1;
        if depth >= 31 {
            break;
        }
        gain[depth] = role_value_cp(attacker_role) - gain[depth - 1];
        if (-gain[depth - 1]).max(gain[depth]) < 0 {
            break;
        }
        let Some((next_sq, next_role)) = least_valuable_attacker(board, dest, side, occ) else {
            break;
        };
        occ.discard(next_sq);
        attacker_role = next_role;
        side = !side;
    }

    while depth > 1 {
        depth -= 1;
        gain[depth - 1] = -((-gain[depth - 1]).max(gain[depth]));
    }
    gain[0]
}

fn least_valuable_attacker(
    board: &Board,
    target: Square,
    side: Color,
    occ: Bitboard,
) -> Option<(Square, Role)> {
    let attackers = board.attacks_to(target, side, occ) & occ;
    for role in [
        Role::Pawn,
        Role::Knight,
        Role::Bishop,
        Role::Rook,
        Role::Queen,
        Role::King,
    ] {
        let candidates = attackers & board.by_role(role);
        if let Some(sq) = candidates.first() {
            return Some((sq, role));
        }
    }
    None
}

fn is_square_at_risk(board: &Board, owner: Color, sq: Square) -> bool {
    let Some(role) = board.role_at(sq) else { return false };
    if role == Role::King {
        return false;
    }
    let occ = board.occupied();
    let opp = !owner;
    let attackers = board.attacks_to(sq, opp, occ);
    if attackers.is_empty() {
        return false;
    }
    let defenders = board.attacks_to(sq, owner, occ);
    if defenders.is_empty() {
        return true;
    }
    // Check if attacked by a strictly lower-value enemy piece
    let my_val = role_value_cp(role);
    for r in [Role::Pawn, Role::Knight, Role::Bishop, Role::Rook, Role::Queen] {
        if role_value_cp(r) < my_val && (attackers & board.by_role(r)).any() {
            return true;
        }
    }
    false
}

fn count_hanging_friendly_pieces(board: &Board, owner: Color) -> usize {
    let mut cnt = 0usize;
    let own_non_king = board.by_color(owner) & !board.by_role(Role::King);
    for sq in own_non_king {
        if is_square_at_risk(board, owner, sq) {
            cnt += 1;
        }
    }
    cnt
}

fn detects_fork(board: &Board, stm: Color, dest: Square, role: Role) -> bool {
    let opp = !stm;
    let atks = piece_attacks_from(board, stm, role, dest);
    let my_val = role_value_cp(role);
    let occ = board.occupied();
    let mut valuable_targets = 0usize;

    for sq in atks & board.by_color(opp) {
        if let Some(target_role) = board.role_at(sq) {
            let undefended = board.attacks_to(sq, opp, occ).is_empty();
            if target_role == Role::King || role_value_cp(target_role) > my_val || undefended {
                valuable_targets += 1;
            }
        }
    }
    valuable_targets >= 2
}

fn detects_pin_or_skewer(board: &Board, stm: Color, dest: Square, role: Role) -> bool {
    if !matches!(role, Role::Bishop | Role::Rook | Role::Queen) {
        return false;
    }
    let opp = !stm;
    let occ = board.occupied();
    let first_atks = piece_attacks_from(board, stm, role, dest) & board.by_color(opp);
    for front_sq in first_atks {
        let Some(front_role) = board.role_at(front_sq) else { continue };
        let opp_behind_occ = occ ^ Bitboard::from_square(front_sq);
        let second_atks = (piece_attacks_from(board, stm, role, dest)
            ^ piece_attacks_from_occ(role, dest, opp_behind_occ))
            & board.by_color(opp);
        for back_sq in second_atks {
            if let Some(back_role) = board.role_at(back_sq) {
                let front_v = role_value_cp(front_role);
                let back_v = role_value_cp(back_role);
                if back_role == Role::King
                    || back_v > front_v
                    || (front_v > role_value_cp(role) && back_v >= 300)
                {
                    return true;
                }
            }
        }
    }
    false
}

fn detects_discovered_attack(
    pre: &Board,
    post: &Board,
    stm: Color,
    orig: Square,
    _own_king: Option<Square>,
) -> bool {
    let opp = !stm;
    let pre_occ = pre.occupied();
    let post_occ = post.occupied();
    // Friendly sliders behind `orig` before the move
    let sliders = (pre.by_color(stm)
        & (pre.by_role(Role::Bishop) | pre.by_role(Role::Rook) | pre.by_role(Role::Queen)))
        & pre.attacks_to(orig, stm, pre_occ);
    for slider_sq in sliders {
        let Some(slider_role) = post.role_at(slider_sq) else { continue };
        let new_hits = (piece_attacks_from_occ(slider_role, slider_sq, post_occ)
            & !piece_attacks_from_occ(slider_role, slider_sq, pre_occ))
            & post.by_color(opp);
        for target_sq in new_hits {
            if let Some(target_role) = post.role_at(target_sq) {
                if role_value_cp(target_role) > role_value_cp(slider_role)
                    || post.attacks_to(target_sq, opp, post_occ).is_empty()
                {
                    return true;
                }
            }
        }
    }
    false
}

fn piece_attacks_from(board: &Board, color: Color, role: Role, sq: Square) -> Bitboard {
    match role {
        Role::Pawn => attacks::pawn_attacks(color, sq),
        Role::Knight => attacks::knight_attacks(sq),
        Role::King => attacks::king_attacks(sq),
        Role::Bishop => attacks::bishop_attacks(sq, board.occupied()),
        Role::Rook => attacks::rook_attacks(sq, board.occupied()),
        Role::Queen => attacks::queen_attacks(sq, board.occupied()),
    }
}

fn piece_attacks_from_occ(role: Role, sq: Square, occ: Bitboard) -> Bitboard {
    match role {
        Role::Bishop => attacks::bishop_attacks(sq, occ),
        Role::Rook => attacks::rook_attacks(sq, occ),
        Role::Queen => attacks::queen_attacks(sq, occ),
        Role::Knight => attacks::knight_attacks(sq),
        Role::King => attacks::king_attacks(sq),
        Role::Pawn => Bitboard::EMPTY,
    }
}

fn count_king_zone_attackers(board: &Board, attacker: Color, king_sq: Square) -> usize {
    let zone = attacks::king_attacks(king_sq) | Bitboard::from_square(king_sq);
    let occ = board.occupied();
    let mut cnt = 0usize;
    for sq in zone {
        cnt += (board.attacks_to(sq, attacker, occ)).count().min(1);
    }
    cnt
}

fn center_control_score(board: &Board, side: Color) -> i32 {
    let occ = board.occupied();
    let mut score = 0i32;
    for sq in [Square::E4, Square::D4, Square::E5, Square::D5] {
        score += board.attacks_to(sq, side, occ).count() as i32;
    }
    score
}

fn pseudo_mobility_count(board: &Board, side: Color) -> usize {
    let occ = board.occupied();
    let own = board.by_color(side);
    let mut count = 0usize;
    for sq in own & board.by_role(Role::Knight) {
        count += (attacks::knight_attacks(sq) & !own).count();
    }
    for sq in own & board.by_role(Role::Bishop) {
        count += (attacks::bishop_attacks(sq, occ) & !own).count();
    }
    for sq in own & board.by_role(Role::Rook) {
        count += (attacks::rook_attacks(sq, occ) & !own).count();
    }
    for sq in own & board.by_role(Role::Queen) {
        count += (attacks::queen_attacks(sq, occ) & !own).count();
    }
    count
}

fn pawn_structure_counts(board: &Board, side: Color) -> (usize, usize, usize) {
    let own_pawns = board.by_color(side) & board.by_role(Role::Pawn);
    let opp_pawns = board.by_color(!side) & board.by_role(Role::Pawn);
    let mut doubled = 0usize;
    let mut isolated = 0usize;
    let mut passed = 0usize;

    for f_idx in 0..8usize {
        let file = File::new(f_idx as u32);
        let file_bb = Bitboard::from_file(file);
        let on_file = (own_pawns & file_bb).count();
        if on_file > 1 {
            doubled += on_file - 1;
        }
        if on_file > 0 {
            let adj_mask = adjacent_files_bb(f_idx);
            if (own_pawns & adj_mask).is_empty() {
                isolated += on_file;
            }
            for sq in own_pawns & file_bb {
                if is_passed_pawn(sq, side, opp_pawns) {
                    passed += 1;
                }
            }
        }
    }
    (doubled, isolated, passed)
}

fn adjacent_files_bb(f_idx: usize) -> Bitboard {
    let mut mask = Bitboard::EMPTY;
    if f_idx > 0 {
        mask |= Bitboard::from_file(File::new((f_idx - 1) as u32));
    }
    if f_idx + 1 < 8 {
        mask |= Bitboard::from_file(File::new((f_idx + 1) as u32));
    }
    mask
}

fn is_passed_pawn(sq: Square, side: Color, opp_pawns: Bitboard) -> bool {
    let f_idx = sq.file() as usize;
    let span_files = Bitboard::from_file(sq.file()) | adjacent_files_bb(f_idx);
    let my_r = sq.rank() as usize;
    let mut ahead_ranks = Bitboard::EMPTY;
    match side {
        Color::White => {
            for r in (my_r + 1)..8 {
                ahead_ranks |= Bitboard::from_rank(Rank::new(r as u32));
            }
        }
        Color::Black => {
            for r in 0..my_r {
                ahead_ranks |= Bitboard::from_rank(Rank::new(r as u32));
            }
        }
    }
    (opp_pawns & span_files & ahead_ranks).is_empty()
}

fn is_outpost_square(board: &Board, side: Color, sq: Square) -> bool {
    let opp_pawns = board.by_color(!side) & board.by_role(Role::Pawn);
    let own_pawns = board.by_color(side) & board.by_role(Role::Pawn);
    let adj = adjacent_files_bb(sq.file() as usize);
    let my_r = sq.rank() as usize;
    let mut ahead_ranks = Bitboard::EMPTY;
    match side {
        Color::White => {
            for r in (my_r + 1)..8 {
                ahead_ranks |= Bitboard::from_rank(Rank::new(r as u32));
            }
        }
        Color::Black => {
            for r in 0..my_r {
                ahead_ranks |= Bitboard::from_rank(Rank::new(r as u32));
            }
        }
    }
    let no_enemy_pawn_can_attack = (opp_pawns & adj & ahead_ranks).is_empty();
    let defended_by_own_pawn = (attacks::pawn_attacks(!side, sq) & own_pawns).any();
    no_enemy_pawn_can_attack && defended_by_own_pawn
}

fn is_open_or_semi_open_file(board: &Board, side: Color, file: File) -> bool {
    let own_pawns = board.by_color(side) & board.by_role(Role::Pawn);
    (own_pawns & Bitboard::from_file(file)).is_empty()
}

fn rooks_are_connected(board: &Board, side: Color) -> bool {
    let rooks = board.by_color(side) & board.by_role(Role::Rook);
    if rooks.count() < 2 {
        return false;
    }
    let mut it = rooks.into_iter();
    if let (Some(r1), Some(r2)) = (it.next(), it.next()) {
        let same_line = r1.rank() == r2.rank() || r1.file() == r2.file();
        return same_line && (attacks::between(r1, r2) & board.occupied()).is_empty();
    }
    false
}

fn king_looks_castled(board: &Board, side: Color) -> bool {
    let Some(ksq) = board.king_of(side) else { return false };
    let expected_rank = if side == Color::White { Rank::First } else { Rank::Eighth };
    ksq.rank() == expected_rank && (ksq.file() == File::G || ksq.file() == File::H || ksq.file() == File::C || ksq.file() == File::B)
}

fn stm_rank(sq: Square, stm: Color) -> usize {
    match stm {
        Color::White => sq.rank() as usize,
        Color::Black => 7 - (sq.rank() as usize),
    }
}

fn square_centrality(sq: Square) -> f32 {
    let f = sq.file() as i32;
    let r = sq.rank() as i32;
    let df = (f * 2 - 7).abs();
    let dr = (r * 2 - 7).abs();
    1.0 - ((df + dr) as f32) / 14.0
}

fn bool_f32(b: bool) -> f32 {
    if b { 1.0 } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_winning_capture_and_fork() {
        // White knight on d4 can capture undefended black rook or fork king/queen
        let fen: shakmaty::fen::Fen = "4k3/8/8/2q5/4N3/8/8/4K3 w - - 0 1".parse().unwrap();
        let pos: Chess = fen.into_position(shakmaty::CastlingMode::Standard).unwrap();
        let ctx = PositionContext::default();
        let feats = extract_all_legal_move_features(&pos, &ctx, None);

        // Nf6+ forks king e8 and queen c5? No, f6 attacks e8, g8, d7, h7, d5, h5, e4, g4!
        //Wait: Nd6+ forks Ke8 and Qc5? d6 attacks e8, c8, b7, f7, b5, f5, c4, e4 — c5 not attacked;
        // Let's check Nxc5 (winning capture of queen) and Nd6+ (check).
        let nxc5 = feats.iter().find(|m| m.uci == "e4c5").unwrap();
        assert!(nxc5.tags.is_capture);
        assert!(nxc5.tags.is_winning_capture);
        assert!(nxc5.tags.see_cp >= 850);

        // Fork test: Knight on d5 -> Nc7+ forks Ke8 and Rb5
        let fork_fen: shakmaty::fen::Fen = "4k3/8/8/1r1N4/8/8/8/4K3 w - - 0 1".parse().unwrap();
        let fork_pos: Chess = fork_fen.into_position(shakmaty::CastlingMode::Standard).unwrap();
        let fork_feats = extract_all_legal_move_features(&fork_pos, &ctx, None);
        let nc7_fork = fork_feats.iter().find(|m| m.uci == "d5c7").unwrap();
        assert!(nc7_fork.tags.is_check);
        assert!(nc7_fork.tags.is_fork);
    }
}
