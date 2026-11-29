use crate::bitboard::{BitboardState, CORNERS, NOT_A_FILE, NOT_H_FILE};

pub const NUM_FEATURES: usize = 9;
pub const NUM_PHASES: usize = 6;

/// Safe non-corner, non-C edge squares: C1..F1, C8..F8, A3..A6, H3..H6.
pub const SAFE_EDGES: u64 = 0x3C00_8181_8181_003C;

/// Clamped midgame heuristic ceiling so heuristic scores never overlap with
/// exact endgame scores (`disc_diff * 10_000`).
pub const MAX_HEURISTIC_SCORE: i32 = 9_000;

/// Fast leaf evaluator interface plugged into `Searcher<E>`.
pub trait Evaluator {
    fn evaluate(&self, state: &BitboardState, me_moves: u64) -> i32;
}

/// Feature indices in the feature vector.
pub mod feature {
    pub const MOBILITY: usize = 0;
    pub const POTENTIAL_MOBILITY: usize = 1;
    pub const CORNERS: usize = 2;
    pub const X_SQUARES_EMPTY_CORNER: usize = 3;
    pub const C_SQUARES_EMPTY_CORNER: usize = 4;
    pub const SAFE_AND_ANCHORED_EDGES: usize = 5;
    pub const FRONTIER: usize = 6;
    pub const PARITY: usize = 7;
    pub const DISC_DIFF: usize = 8;
}

/// Phase-interpolated integer weights for fast leaf evaluation.
///
/// The 6 phase anchors correspond to `4, 16, 28, 40, 52, 64` discs on the board.
/// Intermediate disc counts linearly interpolate between adjacent anchors to
/// prevent evaluation cliffs at phase boundaries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvalWeights {
    pub phases: [[i32; NUM_FEATURES]; NUM_PHASES],
}

impl EvalWeights {
    /// Hand-tuned Ollehto/Reversi baseline weights for `v1`.
    pub const fn v1_default() -> Self {
        Self {
            phases: [
                // Phase 0: 4 discs (opening)
                //  mob, pot, crn,  x_sq, c_sq, edg, frt, par, disc
                [    45,  20, 350, -160,  -55,  25, -20,   5,  -10],
                // Phase 1: 16 discs (early midgame)
                [    55,  20, 400, -180,  -65,  35, -22,  10,   -8],
                // Phase 2: 28 discs (midgame)
                [    60,  18, 450, -200,  -70,  45, -20,  20,   -4],
                // Phase 3: 40 discs (late midgame)
                [    55,  12, 450, -180,  -60,  50, -15,  40,    4],
                // Phase 4: 52 discs (early endgame)
                [    40,   6, 400, -120,  -35,  45,  -8,  60,   20],
                // Phase 5: 64 discs (endgame)
                [    15,   0, 250,  -30,  -10,  25,   0,  30,   60],
            ],
        }
    }

    /// Texel-tuned weights learned via parallel self-play (40,000 depth-5 exact-endgame games, 4 generations).
    pub const fn v2_texel() -> Self {
        Self {
            phases: [
                // Phase 0: 4 discs (opening)
                [  -29,    40,   539,  -435,  -118,    -2,    27,    72,    17],
                // Phase 1: 16 discs (early midgame)
                [   38,    30,   592,  -462,  -127,     6,    -4,    65,    -1],
                // Phase 2: 28 discs (midgame)
                [   45,     2,   637,  -415,  -100,    58,   -46,    62,   -18],
                // Phase 3: 40 discs (late midgame)
                [   47,     4,   618,  -370,  -124,    37,   -56,    75,     3],
                // Phase 4: 52 discs (early endgame)
                [  136,   -54,   554,  -284,  -101,    40,   -89,    67,    11],
                // Phase 5: 64 discs (endgame)
                [  210,   -61,   470,  -247,   -69,    36,  -159,    66,    60],
            ],
        }
    }
}

impl Default for EvalWeights {
    fn default() -> Self {
        Self::v1_default()
    }
}

/// All 8-connected neighbor squares of `bb` (branchless, no wrap-around).
#[inline(always)]
fn neighbors(bb: u64) -> u64 {
    let e = (bb & NOT_H_FILE) << 1;
    let w = (bb & NOT_A_FILE) >> 1;
    let horiz = bb | e | w;
    let n = horiz >> 8;
    let s = horiz << 8;
    e | w | n | s
}

/// Mask of C-squares adjacent to the given corner bitmask.
#[inline(always)]
fn adjacent_c_squares(corners: u64) -> u64 {
    ((corners & (1u64 << 0)) << 1)
        | ((corners & (1u64 << 0)) << 8)
        | ((corners & (1u64 << 7)) >> 1)
        | ((corners & (1u64 << 7)) << 8)
        | ((corners & (1u64 << 56)) << 1)
        | ((corners & (1u64 << 56)) >> 8)
        | ((corners & (1u64 << 63)) >> 1)
        | ((corners & (1u64 << 63)) >> 8)
}

/// Mask of X-squares diagonally adjacent to the given corner bitmask.
#[inline(always)]
fn adjacent_x_squares(corners: u64) -> u64 {
    ((corners & (1u64 << 0)) << 9)
        | ((corners & (1u64 << 7)) << 7)
        | ((corners & (1u64 << 56)) >> 7)
        | ((corners & (1u64 << 63)) >> 9)
}

/// Compute phase interpolation indices and integer blend weights `(p0, p1, w0, w1)`
/// where `w0 + w1 == 12`.
#[inline(always)]
pub fn phase_blend(disc_count: u32) -> (usize, usize, i32, i32) {
    let clamped = disc_count.clamp(4, 64) - 4; // 0..=60
    let p0 = ((clamped / 12) as usize).min(NUM_PHASES - 2);
    let p1 = p0 + 1;
    let w1 = (clamped as i32) - (p0 as i32) * 12; // 0..=12
    let w0 = 12 - w1;
    (p0, p1, w0, w1)
}

/// Extract the antisymmetric feature vector from `state.me`'s perspective.
/// Accepts precomputed `me_moves` to avoid redundant move generation in search.
#[inline]
pub fn extract_features_with_moves(state: &BitboardState, me_moves: u64) -> [i32; NUM_FEATURES] {
    let opp_moves = state.pass().legal_moves();
    let empty = state.empty();

    // 0: Mobility
    let mobility = me_moves.count_ones() as i32 - opp_moves.count_ones() as i32;

    // 1: Potential mobility (empty squares adjacent to opponent minus empty squares adjacent to me)
    let pot_me = (neighbors(state.opp) & empty).count_ones() as i32;
    let pot_opp = (neighbors(state.me) & empty).count_ones() as i32;
    let potential_mobility = pot_me - pot_opp;

    // 2: Corners
    let me_corners = state.me & CORNERS;
    let opp_corners = state.opp & CORNERS;
    let corners = me_corners.count_ones() as i32 - opp_corners.count_ones() as i32;

    // 3 & 4: X-squares and C-squares next to currently EMPTY corners
    let empty_corners = empty & CORNERS;
    let active_x = adjacent_x_squares(empty_corners);
    let x_sq = (state.me & active_x).count_ones() as i32
        - (state.opp & active_x).count_ones() as i32;

    let active_c = adjacent_c_squares(empty_corners);
    let c_sq = (state.me & active_c).count_ones() as i32
        - (state.opp & active_c).count_ones() as i32;

    // 5: Safe edges + C-squares anchored to own corners
    let me_edges = SAFE_EDGES | adjacent_c_squares(me_corners);
    let opp_edges = SAFE_EDGES | adjacent_c_squares(opp_corners);
    let edges = (state.me & me_edges).count_ones() as i32
        - (state.opp & opp_edges).count_ones() as i32;

    // 6: Frontier discs (discs adjacent to at least one empty square)
    let empty_adj = neighbors(empty);
    let frontier = (state.me & empty_adj).count_ones() as i32
        - (state.opp & empty_adj).count_ones() as i32;

    // 7: Parity (+1 if remaining empty squares is odd, -1 if even)
    let parity = if (empty.count_ones() & 1) == 1 { 1 } else { -1 };

    // 8: Disc count difference
    let disc_diff = state.disc_diff();

    [
        mobility,
        potential_mobility,
        corners,
        x_sq,
        c_sq,
        edges,
        frontier,
        parity,
        disc_diff,
    ]
}

/// Extract features computing legal moves from `state`.
#[inline]
pub fn extract_features(state: &BitboardState) -> [i32; NUM_FEATURES] {
    extract_features_with_moves(state, state.legal_moves())
}

/// Evaluate `state` from `state.me`'s perspective using phase-interpolated integer weights.
#[inline]
pub fn evaluate_with_moves(state: &BitboardState, me_moves: u64, weights: &EvalWeights) -> i32 {
    let features = extract_features_with_moves(state, me_moves);
    let (p0, p1, w0, w1) = phase_blend(state.disc_count());
    let wp0 = &weights.phases[p0];
    let wp1 = &weights.phases[p1];

    let mut s0 = 0i32;
    let mut s1 = 0i32;
    for i in 0..NUM_FEATURES {
        s0 += features[i] * wp0[i];
        s1 += features[i] * wp1[i];
    }

    let score = (w0 * s0 + w1 * s1) / 12;
    score.clamp(-MAX_HEURISTIC_SCORE, MAX_HEURISTIC_SCORE)
}

#[inline]
pub fn evaluate(state: &BitboardState, weights: &EvalWeights) -> i32 {
    evaluate_with_moves(state, state.legal_moves(), weights)
}

impl Evaluator for EvalWeights {
    #[inline]
    fn evaluate(&self, state: &BitboardState, me_moves: u64) -> i32 {
        evaluate_with_moves(state, me_moves, self)
    }
}

#[cfg(test)]
mod tests {
    use crate::bitboard::coord_to_sq;

    use super::*;

    #[test]
    fn safe_edges_mask_has_exact_16_non_c_edge_squares() {
        assert_eq!(SAFE_EDGES.count_ones(), 16);
        assert_eq!(SAFE_EDGES & CORNERS, 0);
        assert_eq!(SAFE_EDGES & crate::bitboard::C_SQUARES, 0);
    }

    #[test]
    fn phase_blend_is_smooth_across_entire_game() {
        assert_eq!(phase_blend(4), (0, 1, 12, 0));
        assert_eq!(phase_blend(10), (0, 1, 6, 6));
        assert_eq!(phase_blend(16), (1, 2, 12, 0));
        assert_eq!(phase_blend(58), (4, 5, 6, 6));
        assert_eq!(phase_blend(64), (4, 5, 0, 12));
    }

    #[test]
    fn x_square_penalty_disappears_once_corner_is_occupied() {
        let weights = EvalWeights::v1_default();

        // `me` has B2 (X-square) while A1 (corner) is EMPTY -> negative X-square feature
        let empty_corner = BitboardState::new(1u64 << coord_to_sq((1, 1).into()), 1u64 << coord_to_sq((3, 3).into()));
        let f_empty = extract_features(&empty_corner);
        assert_eq!(f_empty[feature::X_SQUARES_EMPTY_CORNER], 1);

        // Once A1 is occupied (by either player), B2 is no longer counted as an empty-corner X-square
        let filled_corner = BitboardState::new(
            (1u64 << coord_to_sq((0, 0).into())) | (1u64 << coord_to_sq((1, 1).into())),
            1u64 << coord_to_sq((3, 3).into()),
        );
        let f_filled = extract_features(&filled_corner);
        assert_eq!(f_filled[feature::X_SQUARES_EMPTY_CORNER], 0);
        assert!(evaluate(&filled_corner, &weights) > evaluate(&empty_corner, &weights));
    }

    #[test]
    fn corner_advantage_scores_strongly_positive() {
        let weights = EvalWeights::v1_default();
        let me_corner = BitboardState::new(
            (1u64 << coord_to_sq((0, 0).into())) | (1u64 << coord_to_sq((3, 4).into())),
            (1u64 << coord_to_sq((3, 3).into())) | (1u64 << coord_to_sq((4, 4).into())),
        );
        assert!(evaluate(&me_corner, &weights) > 200);
    }
}
