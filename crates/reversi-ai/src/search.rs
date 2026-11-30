use alloc::vec;
use alloc::vec::Vec;
#[cfg(feature = "std")]
use std::time::{Duration, Instant};

use reversi_core::GameMode;

use crate::bitboard::{BitIter, BitboardState, CORNERS, C_SQUARES, X_SQUARES};
use crate::eval::{EvalWeights, Evaluator, SAFE_EDGES};
use crate::MoveStats;

const INF: i32 = 10_000_000;
/// Exact endgame score multiplier: `disc_diff * 10_000` sits strictly outside
/// `[-MAX_HEURISTIC_SCORE, +MAX_HEURISTIC_SCORE]` (`±9_000`) for any non-draw.
pub const ENDGAME_SCORE_SCALE: i32 = 10_000;

const NO_MOVE: u8 = 255;

const BOUND_EMPTY: u8 = 0;
const BOUND_EXACT: u8 = 1;
const BOUND_LOWER: u8 = 2;
const BOUND_UPPER: u8 = 3;
const BOUND_MASK: u8 = 0b11;
const FLAG_ENDGAME: u8 = 0b100;

#[derive(Clone, Copy)]
struct TtEntry {
    key: u64,
    score: i32,
    depth: u8,
    flags: u8,
    best_move: u8,
    age: u8,
}

impl Default for TtEntry {
    fn default() -> Self {
        Self {
            key: 0,
            score: 0,
            depth: 0,
            flags: BOUND_EMPTY,
            best_move: NO_MOVE,
            age: 0,
        }
    }
}

struct TranspositionTable {
    entries: Vec<TtEntry>,
    mask: usize,
    age: u8,
}

impl TranspositionTable {
    fn new(bits: u32) -> Self {
        let size = 1usize << bits;
        Self {
            entries: vec![TtEntry::default(); size],
            mask: size - 1,
            age: 0,
        }
    }

    #[inline]
    fn next_generation(&mut self) {
        self.age = self.age.wrapping_add(1);
    }

    #[inline]
    fn probe(&self, key: u64) -> Option<TtEntry> {
        let entry = self.entries[(key as usize) & self.mask];
        if (entry.flags & BOUND_MASK) != BOUND_EMPTY && entry.key == key {
            Some(entry)
        } else {
            None
        }
    }

    #[inline]
    fn store(&mut self, key: u64, depth: u8, score: i32, bound: u8, is_endgame: bool, best_move: u8) {
        let idx = (key as usize) & self.mask;
        let existing = self.entries[idx];
        let existing_empty = (existing.flags & BOUND_MASK) == BOUND_EMPTY;
        let existing_endgame = (existing.flags & FLAG_ENDGAME) != 0;

        // Replace if empty, older generation, same key with >= depth, or deeper/exact-endgame entry.
        let should_replace = existing_empty
            || existing.age != self.age
            || (existing.key == key && (depth >= existing.depth || (is_endgame && !existing_endgame)))
            || (is_endgame && !existing_endgame)
            || depth >= existing.depth;

        if should_replace {
            self.entries[idx] = TtEntry {
                key,
                score,
                depth,
                flags: bound | if is_endgame { FLAG_ENDGAME } else { 0 },
                best_move,
                age: self.age,
            };
        }
    }
}

/// Configuration for the Negamax + Alpha-Beta + Endgame search engine.
#[derive(Debug, Clone, Copy)]
pub struct SearchConfig {
    /// Maximum iterative-deepening midgame depth.
    pub max_depth: u8,
    /// Optional wall-clock budget per move (`None` = fixed-depth search).
    #[cfg(feature = "std")]
    pub time_limit: Option<Duration>,
    /// Optional node budget per move (`None` = unbounded by node count).
    pub max_nodes: Option<u64>,
    /// Number of empty squares at or below which the exact endgame solver activates.
    pub endgame_threshold: u32,
    /// Power-of-two exponent for transposition table size (e.g. 17 => 131,072 entries = 2 MiB).
    pub tt_bits: u32,
}

impl SearchConfig {
    /// Tuned defaults for constrained targets like the Panic Playdate
    /// (168 MHz Cortex-M7, 16 MB RAM).
    pub fn playdate_default() -> Self {
        Self {
            max_depth: 5,
            #[cfg(feature = "std")]
            time_limit: None,
            max_nodes: Some(60_000),
            endgame_threshold: 10,
            tt_bits: 13,
        }
    }
}

impl Default for SearchConfig {
    fn default() -> Self {
        Self {
            max_depth: 8,
            #[cfg(feature = "std")]
            time_limit: Some(Duration::from_millis(75)),
            max_nodes: None,
            endgame_threshold: 12,
            tt_bits: 17,
        }
    }
}

/// Result and telemetry returned from a single search call.
#[derive(Debug, Clone, Copy)]
pub struct SearchResult {
    pub best_move: Option<u8>,
    pub score: i32,
    pub depth: u8,
    pub nodes: u64,
    pub is_exact: bool,
}

impl SearchResult {
    pub fn move_stats(&self) -> MoveStats {
        MoveStats {
            depth: self.depth,
            nodes: self.nodes,
            is_exact: self.is_exact,
        }
    }
}

pub struct Searcher<E: Evaluator = EvalWeights> {
    tt: TranspositionTable,
    evaluator: E,
    config: SearchConfig,
    nodes: u64,
    #[cfg(feature = "std")]
    deadline: Option<Instant>,
    node_limit: Option<u64>,
    aborted: bool,
}

impl<E: Evaluator> Searcher<E> {
    pub fn new(evaluator: E, config: SearchConfig) -> Self {
        Self {
            tt: TranspositionTable::new(config.tt_bits),
            evaluator,
            config,
            nodes: 0,
            #[cfg(feature = "std")]
            deadline: None,
            node_limit: None,
            aborted: false,
        }
    }

    pub fn set_evaluator(&mut self, evaluator: E) {
        self.evaluator = evaluator;
    }

    #[inline(always)]
    fn check_timeout(&mut self, should_stop: &mut dyn FnMut() -> bool) -> bool {
        if self.aborted {
            return true;
        }
        if (self.nodes & 2047) == 0 {
            if let Some(limit) = self.node_limit {
                if self.nodes >= limit {
                    self.aborted = true;
                    return true;
                }
            }
            #[cfg(feature = "std")]
            if let Some(deadline) = self.deadline {
                if Instant::now() >= deadline {
                    self.aborted = true;
                    return true;
                }
            }
            if should_stop() {
                self.aborted = true;
                return true;
            }
        }
        false
    }

    /// Run an exact endgame solve (returning the true final disc differential * ENDGAME_SCORE_SCALE),
    /// even when only a single legal move exists. Useful for verification and training data labeling.
    pub fn solve_endgame(&mut self, state: BitboardState) -> SearchResult {
        let mut never_stop = || false;
        let legal = state.legal_moves();
        if legal == 0 {
            let score = if state.is_terminal() {
                state.disc_diff() * ENDGAME_SCORE_SCALE
            } else {
                self.tt.next_generation();
                self.nodes = 0;
                self.aborted = false;
                #[cfg(feature = "std")]
                {
                    self.deadline = None;
                }
                self.node_limit = None;
                -self.negamax_endgame(state.pass(), -INF, INF, true, &mut never_stop)
            };
            return SearchResult {
                best_move: None,
                score,
                depth: state.empty_count() as u8,
                nodes: self.nodes,
                is_exact: true,
            };
        }

        self.tt.next_generation();
        self.nodes = 0;
        self.aborted = false;
        #[cfg(feature = "std")]
        {
            self.deadline = None;
        }
        self.node_limit = None;

        let (best_move, score) = self
            .search_root_endgame(state, legal, NO_MOVE, &mut never_stop)
            .expect("unbounded endgame solve cannot abort");
        SearchResult {
            best_move: Some(best_move),
            score,
            depth: state.empty_count() as u8,
            nodes: self.nodes,
            is_exact: true,
        }
    }

    /// Find the best legal move for `state` under the given `GameMode`.
    /// During the first 4 plies of `GameMode::Reversi` (`disc_count < 4`), searches
    /// seamlessly through the center 2x2 placements into the capturing midgame.
    pub fn search_for_mode(&mut self, state: BitboardState, mode: GameMode) -> SearchResult {
        let mut never_stop = || false;
        self.search_for_mode_with_stop(state, mode, &mut never_stop)
    }

    /// Like `search_for_mode`, but accepts a platform-agnostic stop predicate polled every
    /// 2048 nodes (useful on `no_std` targets such as the Panic Playdate).
    pub fn search_for_mode_with_stop(
        &mut self,
        state: BitboardState,
        mode: GameMode,
        should_stop: &mut dyn FnMut() -> bool,
    ) -> SearchResult {
        if mode == GameMode::Reversi && state.disc_count() < 4 {
            return self.search_reversi_opening_with_stop(state, should_stop);
        }
        self.search_with_stop(state, should_stop)
    }

    fn search_reversi_opening_with_stop(
        &mut self,
        state: BitboardState,
        should_stop: &mut dyn FnMut() -> bool,
    ) -> SearchResult {
        let legal = state.legal_moves_for_mode(GameMode::Reversi);
        if legal == 0 {
            return SearchResult {
                best_move: None,
                score: 0,
                depth: 0,
                nodes: 0,
                is_exact: false,
            };
        }

        if legal.count_ones() == 1 {
            return SearchResult {
                best_move: Some(legal.trailing_zeros() as u8),
                score: 0,
                depth: 1,
                nodes: 1,
                is_exact: false,
            };
        }

        self.tt.next_generation();
        self.nodes = 0;
        self.aborted = false;
        #[cfg(feature = "std")]
        {
            self.deadline = self.config.time_limit.map(|d| Instant::now() + d);
        }
        self.node_limit = self.config.max_nodes;

        let max_d = self.config.max_depth.max(4);
        let mut best_move = legal.trailing_zeros() as u8;
        let mut best_score = 0;
        let mut completed_depth = 0u8;

        for depth in 1..=max_d {
            #[cfg(feature = "std")]
            let saved_deadline = if depth == 1 { self.deadline.take() } else { None };
            let saved_node_limit = if depth == 1 { self.node_limit.take() } else { None };
            let mut never_stop = || false;
            let stop_cb: &mut dyn FnMut() -> bool = if depth == 1 {
                &mut never_stop
            } else {
                should_stop
            };

            let mut alpha = -INF;
            let beta = INF;
            let mut iter_move = best_move;
            let mut iter_score = -INF;

            for sq in BitIter(legal) {
                let next = state.apply_move_for_mode(sq, GameMode::Reversi);
                let score = -self.negamax_reversi_opening(next, depth - 1, -beta, -alpha, stop_cb);
                if self.aborted {
                    break;
                }
                if score > iter_score {
                    iter_score = score;
                    iter_move = sq;
                    if score > alpha {
                        alpha = score;
                    }
                }
            }

            if depth == 1 {
                #[cfg(feature = "std")]
                {
                    self.deadline = saved_deadline;
                }
                self.node_limit = saved_node_limit;
            }
            if self.aborted {
                break;
            }
            best_move = iter_move;
            best_score = iter_score;
            completed_depth = depth;
        }

        SearchResult {
            best_move: Some(best_move),
            score: best_score,
            depth: completed_depth,
            nodes: self.nodes,
            is_exact: false,
        }
    }

    fn negamax_reversi_opening(
        &mut self,
        state: BitboardState,
        depth: u8,
        mut alpha: i32,
        beta: i32,
        should_stop: &mut dyn FnMut() -> bool,
    ) -> i32 {
        if state.disc_count() >= 4 {
            return self.negamax_midgame(state, depth, alpha, beta, false, should_stop);
        }

        self.nodes += 1;
        if self.check_timeout(should_stop) {
            return 0;
        }
        if depth == 0 {
            return 0;
        }

        let legal = state.legal_moves_for_mode(GameMode::Reversi);
        let mut best_score = -INF;
        for sq in BitIter(legal) {
            let next = state.apply_move_for_mode(sq, GameMode::Reversi);
            let score = -self.negamax_reversi_opening(next, depth - 1, -beta, -alpha, should_stop);
            if self.aborted {
                return 0;
            }
            if score > best_score {
                best_score = score;
                if score > alpha {
                    alpha = score;
                    if alpha >= beta {
                        break;
                    }
                }
            }
        }
        best_score
    }

    /// Find the best legal move for `state`.
    pub fn search(&mut self, state: BitboardState) -> SearchResult {
        let mut never_stop = || false;
        self.search_with_stop(state, &mut never_stop)
    }

    /// Find the best legal move for `state`, polling `should_stop` every 2048 nodes.
    pub fn search_with_stop(
        &mut self,
        state: BitboardState,
        should_stop: &mut dyn FnMut() -> bool,
    ) -> SearchResult {
        let legal = state.legal_moves();
        if legal == 0 {
            return SearchResult {
                best_move: None,
                score: 0,
                depth: 0,
                nodes: 0,
                is_exact: state.is_terminal(),
            };
        }

        // Fast path: only one legal move.
        if legal.count_ones() == 1 {
            return SearchResult {
                best_move: Some(legal.trailing_zeros() as u8),
                score: 0,
                depth: 1,
                nodes: 1,
                is_exact: false,
            };
        }

        self.tt.next_generation();
        self.nodes = 0;
        self.aborted = false;
        #[cfg(feature = "std")]
        {
            self.deadline = self.config.time_limit.map(|d| Instant::now() + d);
        }
        self.node_limit = self.config.max_nodes;

        let empty = state.empty_count();

        // Exact endgame solver when remaining empty squares <= threshold.
        if empty <= self.config.endgame_threshold {
            // First do a quick depth-1 fallback without aborting so even an immediate timeout has a legal move.
            #[cfg(feature = "std")]
            let saved_deadline = self.deadline.take();
            let saved_node_limit = self.node_limit.take();
            let mut never_stop = || false;
            let (fallback_move, fallback_score) =
                self.search_root_midgame(state, legal, 1, NO_MOVE, &mut never_stop);
            #[cfg(feature = "std")]
            {
                self.deadline = saved_deadline;
            }
            self.node_limit = saved_node_limit;

            let mut best_move = fallback_move;
            let mut best_score = fallback_score;
            let mut completed_depth = 1u8;
            let mut is_exact = false;

            if !self.aborted {
                if let Some((eg_move, eg_score)) =
                    self.search_root_endgame(state, legal, best_move, should_stop)
                {
                    best_move = eg_move;
                    best_score = eg_score;
                    completed_depth = empty as u8;
                    is_exact = true;
                }
            }

            return SearchResult {
                best_move: Some(best_move),
                score: best_score,
                depth: completed_depth,
                nodes: self.nodes,
                is_exact,
            };
        }

        // Iterative deepening midgame search.
        let max_d = self.config.max_depth.max(1).min(empty as u8);
        let mut best_move = legal.trailing_zeros() as u8;
        let mut best_score = 0;
        let mut completed_depth = 0u8;

        for depth in 1..=max_d {
            // Always complete depth 1 without timeout abort so we always have a solid move.
            #[cfg(feature = "std")]
            let saved_deadline = if depth == 1 { self.deadline.take() } else { None };
            let saved_node_limit = if depth == 1 { self.node_limit.take() } else { None };
            let mut never_stop = || false;
            let stop_cb: &mut dyn FnMut() -> bool = if depth == 1 {
                &mut never_stop
            } else {
                should_stop
            };

            let (iter_move, iter_score) =
                self.search_root_midgame(state, legal, depth, best_move, stop_cb);
            if depth == 1 {
                #[cfg(feature = "std")]
                {
                    self.deadline = saved_deadline;
                }
                self.node_limit = saved_node_limit;
            }

            if self.aborted {
                break;
            }

            best_move = iter_move;
            best_score = iter_score;
            completed_depth = depth;

            // Stop early if we found a proven terminal win/loss.
            if best_score.abs() >= ENDGAME_SCORE_SCALE {
                break;
            }
        }

        SearchResult {
            best_move: Some(best_move),
            score: best_score,
            depth: completed_depth,
            nodes: self.nodes,
            is_exact: best_score.abs() >= ENDGAME_SCORE_SCALE,
        }
    }

    fn search_root_midgame(
        &mut self,
        state: BitboardState,
        legal: u64,
        depth: u8,
        prev_best: u8,
        should_stop: &mut dyn FnMut() -> bool,
    ) -> (u8, i32) {
        let mut moves = [0u8; 34];
        let count = order_moves_midgame(state, legal, prev_best, &mut moves);

        let mut alpha = -INF;
        let beta = INF;
        let mut best_move = moves[0];
        let mut best_score = -INF;

        for &sq in &moves[..count] {
            let next = state.apply_move(sq);
            let score = -self.negamax_midgame(next, depth - 1, -beta, -alpha, false, should_stop);
            if self.aborted {
                return (best_move, best_score);
            }
            if score > best_score {
                best_score = score;
                best_move = sq;
                if score > alpha {
                    alpha = score;
                }
            }
        }

        self.tt
            .store(state.hash(), depth, best_score, BOUND_EXACT, false, best_move);
        (best_move, best_score)
    }

    fn negamax_midgame(
        &mut self,
        state: BitboardState,
        depth: u8,
        mut alpha: i32,
        mut beta: i32,
        prev_passed: bool,
        should_stop: &mut dyn FnMut() -> bool,
    ) -> i32 {
        self.nodes += 1;
        if self.check_timeout(should_stop) {
            return 0;
        }

        let orig_alpha = alpha;
        let key = state.hash();
        let mut tt_move = NO_MOVE;

        if let Some(entry) = self.tt.probe(key) {
            tt_move = entry.best_move;
            let entry_endgame = (entry.flags & FLAG_ENDGAME) != 0;
            if entry_endgame || entry.depth >= depth {
                match entry.flags & BOUND_MASK {
                    BOUND_EXACT => return entry.score,
                    BOUND_LOWER => {
                        if entry.score > alpha {
                            alpha = entry.score;
                        }
                    }
                    BOUND_UPPER => {
                        if entry.score < beta {
                            beta = entry.score;
                        }
                    }
                    _ => {}
                }
                if alpha >= beta {
                    return entry.score;
                }
            }
        }

        let legal = state.legal_moves();
        if legal == 0 {
            if prev_passed {
                return state.disc_diff() * ENDGAME_SCORE_SCALE;
            }
            let passed = state.pass();
            if passed.legal_moves() == 0 {
                return state.disc_diff() * ENDGAME_SCORE_SCALE;
            }
            return -self.negamax_midgame(passed, depth, -beta, -alpha, true, should_stop);
        }

        if depth == 0 {
            return self.evaluator.evaluate(&state, legal);
        }

        let mut moves = [0u8; 34];
        let count = order_moves_midgame(state, legal, tt_move, &mut moves);

        let mut best_score = -INF;
        let mut best_move = moves[0];

        for &sq in &moves[..count] {
            let next = state.apply_move(sq);
            let score = -self.negamax_midgame(next, depth - 1, -beta, -alpha, false, should_stop);
            if self.aborted {
                return 0;
            }
            if score > best_score {
                best_score = score;
                best_move = sq;
                if score > alpha {
                    alpha = score;
                    if alpha >= beta {
                        break;
                    }
                }
            }
        }

        let bound = if best_score <= orig_alpha {
            BOUND_UPPER
        } else if best_score >= beta {
            BOUND_LOWER
        } else {
            BOUND_EXACT
        };
        self.tt
            .store(key, depth, best_score, bound, false, best_move);
        best_score
    }

    fn search_root_endgame(
        &mut self,
        state: BitboardState,
        legal: u64,
        hint_move: u8,
        should_stop: &mut dyn FnMut() -> bool,
    ) -> Option<(u8, i32)> {
        let mut moves = [0u8; 34];
        let count = order_moves_endgame(state, legal, hint_move, &mut moves);

        let mut alpha = -INF;
        let beta = INF;
        let mut best_move = moves[0];
        let mut best_score = -INF;

        for &sq in &moves[..count] {
            let next = state.apply_move(sq);
            let score = -self.negamax_endgame(next, -beta, -alpha, false, should_stop);
            if self.aborted {
                return None;
            }
            if score > best_score {
                best_score = score;
                best_move = sq;
                if score > alpha {
                    alpha = score;
                }
            }
        }

        self.tt.store(
            state.hash(),
            state.empty_count() as u8,
            best_score,
            BOUND_EXACT,
            true,
            best_move,
        );
        Some((best_move, best_score))
    }

    fn negamax_endgame(
        &mut self,
        state: BitboardState,
        mut alpha: i32,
        mut beta: i32,
        prev_passed: bool,
        should_stop: &mut dyn FnMut() -> bool,
    ) -> i32 {
        self.nodes += 1;
        if self.check_timeout(should_stop) {
            return 0;
        }

        let empty = state.empty_count();
        if empty == 0 {
            return state.disc_diff() * ENDGAME_SCORE_SCALE;
        }

        let orig_alpha = alpha;
        let key = state.hash();
        let mut tt_move = NO_MOVE;

        // Only use TT entries from exact endgame solves (prevents midgame TT pollution).
        if empty >= 4 {
            if let Some(entry) = self.tt.probe(key) {
                tt_move = entry.best_move;
                if (entry.flags & FLAG_ENDGAME) != 0 {
                    match entry.flags & BOUND_MASK {
                        BOUND_EXACT => return entry.score,
                        BOUND_LOWER => {
                            if entry.score > alpha {
                                alpha = entry.score;
                            }
                        }
                        BOUND_UPPER => {
                            if entry.score < beta {
                                beta = entry.score;
                            }
                        }
                        _ => {}
                    }
                    if alpha >= beta {
                        return entry.score;
                    }
                }
            }
        }

        let legal = state.legal_moves();
        if legal == 0 {
            if prev_passed {
                return state.disc_diff() * ENDGAME_SCORE_SCALE;
            }
            let passed = state.pass();
            if passed.legal_moves() == 0 {
                return state.disc_diff() * ENDGAME_SCORE_SCALE;
            }
            return -self.negamax_endgame(passed, -beta, -alpha, true, should_stop);
        }

        let mut best_score = -INF;
        let mut best_move = legal.trailing_zeros() as u8;

        if empty <= 5 {
            // Very shallow endgame: avoid move-ordering overhead, iterate bits directly.
            for sq in BitIter(legal) {
                let next = state.apply_move(sq);
                let score = -self.negamax_endgame(next, -beta, -alpha, false, should_stop);
                if self.aborted {
                    return 0;
                }
                if score > best_score {
                    best_score = score;
                    best_move = sq;
                    if score > alpha {
                        alpha = score;
                        if alpha >= beta {
                            break;
                        }
                    }
                }
            }
        } else {
            // Fastest-first ordering (fewest opponent moves first) gives huge alpha-beta cutoffs.
            let mut moves = [0u8; 34];
            let count = order_moves_endgame(state, legal, tt_move, &mut moves);

            for &sq in &moves[..count] {
                let next = state.apply_move(sq);
                let score = -self.negamax_endgame(next, -beta, -alpha, false, should_stop);
                if self.aborted {
                    return 0;
                }
                if score > best_score {
                    best_score = score;
                    best_move = sq;
                    if score > alpha {
                        alpha = score;
                        if alpha >= beta {
                            break;
                        }
                    }
                }
            }
        }

        if empty >= 4 {
            let bound = if best_score <= orig_alpha {
                BOUND_UPPER
            } else if best_score >= beta {
                BOUND_LOWER
            } else {
                BOUND_EXACT
            };
            self.tt
                .store(key, empty as u8, best_score, bound, true, best_move);
        }

        best_score
    }
}

/// Midgame move ordering: TT move -> corners -> safe edges -> interior -> C/X squares near empty corners.
#[inline]
fn order_moves_midgame(
    state: BitboardState,
    legal: u64,
    tt_move: u8,
    out: &mut [u8; 34],
) -> usize {
    let mut scores = [0i32; 34];
    let mut count = 0usize;
    let empty_corners = state.empty() & CORNERS;

    for sq in BitIter(legal) {
        let bit = 1u64 << sq;
        let priority = if sq == tt_move {
            100_000
        } else if (bit & CORNERS) != 0 {
            10_000
        } else if (bit & SAFE_EDGES) != 0 {
            500
        } else if (bit & X_SQUARES) != 0 && is_adjacent_to_mask(sq, empty_corners) {
            -2_000
        } else if (bit & C_SQUARES) != 0 && is_adjacent_to_mask(sq, empty_corners) {
            -500
        } else {
            0
        };

        // Insertion sort descending by priority (fast for typical branching factor 5..14).
        let mut idx = count;
        while idx > 0 && scores[idx - 1] < priority {
            scores[idx] = scores[idx - 1];
            out[idx] = out[idx - 1];
            idx -= 1;
        }
        scores[idx] = priority;
        out[idx] = sq;
        count += 1;
    }

    count
}

/// Fastest-first endgame move ordering: TT move first, then fewest opponent legal moves.
#[inline]
fn order_moves_endgame(
    state: BitboardState,
    legal: u64,
    tt_move: u8,
    out: &mut [u8; 34],
) -> usize {
    let mut costs = [0i32; 34];
    let mut count = 0usize;

    for sq in BitIter(legal) {
        let cost = if sq == tt_move {
            -100
        } else {
            let next = state.apply_move(sq);
            let opp_mob = next.legal_moves().count_ones() as i32;
            let corner_bonus = if ((1u64 << sq) & CORNERS) != 0 { -2 } else { 0 };
            opp_mob + corner_bonus
        };

        // Insertion sort ascending by cost (smallest opponent mobility first).
        let mut idx = count;
        while idx > 0 && costs[idx - 1] > cost {
            costs[idx] = costs[idx - 1];
            out[idx] = out[idx - 1];
            idx -= 1;
        }
        costs[idx] = cost;
        out[idx] = sq;
        count += 1;
    }

    count
}

#[inline(always)]
fn is_adjacent_to_mask(sq: u8, mask: u64) -> bool {
    if mask == 0 {
        return false;
    }
    let corner_bit = match sq {
        1 | 8 | 9 => 1u64 << 0,
        6 | 14 | 15 => 1u64 << 7,
        48 | 49 | 57 => 1u64 << 56,
        54 | 55 | 62 => 1u64 << 63,
        _ => 0,
    };
    (mask & corner_bit) != 0
}

#[cfg(test)]
mod tests {
    use crate::bitboard::coord_to_sq;

    use super::*;

    /// Brute-force minimax reference solver for small endgames (no TT, no pruning)
    /// to verify that our alpha-beta + TT endgame solver returns exact scores.
    fn brute_force_endgame(state: BitboardState, prev_passed: bool) -> i32 {
        if state.empty_count() == 0 {
            return state.disc_diff() * ENDGAME_SCORE_SCALE;
        }
        let legal = state.legal_moves();
        if legal == 0 {
            if prev_passed || state.pass().legal_moves() == 0 {
                return state.disc_diff() * ENDGAME_SCORE_SCALE;
            }
            return -brute_force_endgame(state.pass(), true);
        }
        let mut best = -INF;
        for sq in BitIter(legal) {
            let score = -brute_force_endgame(state.apply_move(sq), false);
            if score > best {
                best = score;
            }
        }
        best
    }

    #[test]
    fn exact_endgame_solver_matches_brute_force_on_pass_and_terminal_positions() {
        // Construct a 6-empty endgame from a random playout and compare against brute force.
        let mut rng = crate::rng::Rng::with_seed(0xE4D6_A3E1);
        let mut tested = 0;

        for _ in 0..40 {
            let mut state = BitboardState::standard_start();
            while state.empty_count() > 7 && !state.is_terminal() {
                let legal = state.legal_moves();
                if legal == 0 {
                    state = state.pass();
                    continue;
                }
                let moves: Vec<u8> = BitIter(legal).collect();
                let sq = moves[rng.next_usize(moves.len())];
                state = state.apply_move(sq);
            }

            if state.is_terminal() || state.legal_moves() == 0 {
                continue;
            }

            let expected = brute_force_endgame(state, false);
            let mut searcher = Searcher::new(
                EvalWeights::v1_default(),
                SearchConfig {
                    max_depth: 8,
                    #[cfg(feature = "std")]
                    time_limit: None,
                    max_nodes: None,
                    endgame_threshold: 10,
                    tt_bits: 14,
                },
            );
            let res = searcher.solve_endgame(state);
            assert!(res.is_exact, "should run exact endgame solve");
            assert_eq!(res.score, expected, "exact endgame score must match brute force");
            let chosen = res.best_move.expect("must pick a legal move");
            assert_ne!(state.legal_moves() & (1u64 << chosen), 0);

            if state.legal_moves().count_ones() > 1 {
                let search_res = searcher.search(state);
                assert!(search_res.is_exact, "search() should run exact solve below threshold");
                assert_eq!(search_res.score, expected);
            }
            tested += 1;
        }

        assert!(tested >= 10, "expected to verify at least 10 endgame positions");
    }

    #[test]
    fn midgame_search_takes_available_corner() {
        let mut searcher = Searcher::new(
            EvalWeights::v1_default(),
            SearchConfig {
                max_depth: 4,
                #[cfg(feature = "std")]
                time_limit: None,
                max_nodes: None,
                endgame_threshold: 10,
                tt_bits: 14,
            },
        );
        // White (`me`) can take corner A1 (0) via (0,1)=opp, (0,2)=me
        // or interior (3,2) via (3,3)=opp, (3,4)=me.
        let me = (1u64 << coord_to_sq((0, 2).into())) | (1u64 << coord_to_sq((3, 4).into()));
        let opp = (1u64 << coord_to_sq((0, 1).into())) | (1u64 << coord_to_sq((3, 3).into()));
        let state = BitboardState::new(me, opp);

        let res = searcher.search(state);
        assert_eq!(res.best_move, Some(0));
        assert!(res.nodes > 0);
        assert_eq!(res.depth, 4);
    }

    #[test]
    fn handles_single_legal_move_and_terminal_gracefully() {
        let mut searcher = Searcher::new(EvalWeights::v1_default(), SearchConfig::default());

        let single = BitboardState::new(1u64 << 0, 1u64 << 1);
        let res = searcher.search(single);
        assert_eq!(res.best_move, Some(2));

        let terminal = BitboardState::new(0b111, 0);
        let res_term = searcher.search(terminal);
        assert_eq!(res_term.best_move, None);
    }
}
