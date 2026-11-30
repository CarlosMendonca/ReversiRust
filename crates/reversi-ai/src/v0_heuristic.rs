use alloc::vec::Vec;

use reversi_core::{Board, Coord, Game, GamePhase, PositionalOutcome, TurnType};

use crate::rng::Rng;
use crate::AiPlayer;

/// Static positional weight table extracted from the original 2002 C implementation ("Pothelo"):
/// - Corners: +50
/// - Edges (away from corners): +2, +5
/// - Interior squares: +1
/// - C-squares (orthogonally adjacent to corners): -1
/// - X-squares (diagonally adjacent to corners): -10
pub const WEIGHTS: [[i32; Board::BOARD_SIZE]; Board::BOARD_SIZE] = [
    [ 50,  -1,  2,  5,  5,  2,  -1,  50],
    [ -1, -10,  1,  1,  1,  1, -10,  -1],
    [  2,   1,  1,  1,  1,  1,   1,   2],
    [  5,   1,  1,  1,  1,  1,   1,   5],
    [  5,   1,  1,  1,  1,  1,   1,   5],
    [  2,   1,  1,  1,  1,  1,   1,   2],
    [ -1, -10,  1,  1,  1,  1, -10,  -1],
    [ 50,  -1,  2,  5,  5,  2,  -1,  50],
];

/// v0 AI: Faithful extraction of the original 2002 C ("Pothelo") heuristic, with bugs fixed.
///
/// Strategy:
/// - Evaluates each legal move by summing the positional weight of the placed square (once)
///   and all flipped squares: `move_value`.
/// - Simulates the move and sums the positive opportunity values left to the opponent on the
///   next ply: `opponent_opportunity`.
/// - Scores each candidate move as `2 * move_value - opponent_opportunity` and breaks ties
///   uniformly at random.
///
/// Bugs fixed compared to the original C implementation:
/// 1. Move legality is decoupled from heuristic score (a legal move with `move_value == 0`,
///    e.g. a C-square capturing a single interior piece, is never rejected as illegal).
/// 2. The placed square's weight is added once, rather than once per capturing direction.
/// 3. Negative opponent replies are clamped at 0 so optional bad moves for the opponent
///    never act as a bonus or outscore forcing an opponent pass.
/// 4. No hardcoded `-1000` sentinel or fixed 30-element tie buffer.
/// 5. Properly seeded PRNG with unbiased indexing (no `RAND_MAX + 1` signed overflow).
#[derive(Debug, Clone)]
pub struct V0HeuristicAi {
    rng: Rng,
}

impl V0HeuristicAi {
    pub fn new() -> Self {
        Self {
            rng: Rng::from_entropy(),
        }
    }

    pub fn with_seed(seed: u64) -> Self {
        Self {
            rng: Rng::with_seed(seed),
        }
    }

    pub fn square_weight(coord: Coord) -> i32 {
        WEIGHTS[coord.row][coord.col]
    }

    /// Positional value gained by playing `outcome` (placed square counted once + flipped squares).
    pub fn move_value(outcome: &PositionalOutcome) -> i32 {
        let placed = Self::square_weight(*outcome.coord());
        let flipped: i32 = outcome
            .changed_coords()
            .iter()
            .map(|&c| Self::square_weight(c))
            .sum();
        placed + flipped
    }

    /// Total positive opportunity value left to the opponent after playing `candidate`.
    /// Returns 0 if the opponent has no legal moves (pass or game over).
    pub fn opponent_opportunity(game: &Game, candidate: Coord) -> i32 {
        let mut simulated = game.clone();
        if simulated.try_play(candidate).is_err() {
            return 0;
        }

        // Only evaluate opponent replies when control actually switched to the opponent.
        // If `AfterPass` or `GameOver`, the opponent has 0 legal moves.
        if !matches!(
            simulated.phase(),
            GamePhase::OpeningSetup { .. }
                | GamePhase::Playing(TurnType::Initial)
                | GamePhase::Playing(TurnType::Regular)
        ) {
            return 0;
        }

        simulated
            .current_turn()
            .valid_moves
            .iter()
            .map(|opp_move| Self::move_value(opp_move).max(0))
            .sum()
    }

    /// Full v0 heuristic score: `2 * move_value - opponent_opportunity`.
    pub fn evaluate_move(game: &Game, outcome: &PositionalOutcome) -> i32 {
        let gain = Self::move_value(outcome);
        let opp_penalty = Self::opponent_opportunity(game, *outcome.coord());
        2 * gain - opp_penalty
    }
}

impl Default for V0HeuristicAi {
    fn default() -> Self {
        Self::new()
    }
}

impl AiPlayer for V0HeuristicAi {
    fn id(&self) -> &'static str {
        "v0"
    }

    fn name(&self) -> &'static str {
        "v0 (Pothelo Heuristic)"
    }

    fn description(&self) -> &'static str {
        "1-ply positional weights + opponent opportunity minimization (bug-fixed 2002 C heuristic)"
    }

    fn choose_move(&mut self, game: &Game) -> Option<Coord> {
        if game.is_game_over() {
            return None;
        }

        let valid_moves = &game.current_turn().valid_moves;
        if valid_moves.is_empty() {
            return None;
        }

        let mut best_score: Option<i32> = None;
        let mut best_moves: Vec<Coord> = Vec::new();

        for mv in valid_moves {
            let score = Self::evaluate_move(game, mv);
            match best_score {
                None => {
                    best_score = Some(score);
                    best_moves.push(*mv.coord());
                }
                Some(current_best) if score > current_best => {
                    best_score = Some(score);
                    best_moves.clear();
                    best_moves.push(*mv.coord());
                }
                Some(current_best) if score == current_best => {
                    best_moves.push(*mv.coord());
                }
                Some(_) => {}
            }
        }

        let idx = self.rng.next_usize(best_moves.len());
        Some(best_moves[idx])
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use reversi_core::{Board, Coord, Game, Piece, PositionalOutcome};

    use super::*;

    fn empty_grid() -> [[Option<Piece>; 8]; 8] {
        [[None; 8]; 8]
    }

    #[test]
    fn opening_moves_tie_and_are_broken_randomly() {
        let game = Game::new();
        let valid: HashSet<Coord> = game
            .current_turn()
            .valid_moves
            .iter()
            .map(|m| *m.coord())
            .collect();

        // All 4 opening moves gain +2 and leave opponent 3 replies of +2 each => 2*2 - 6 = -2.
        for mv in &game.current_turn().valid_moves {
            assert_eq!(V0HeuristicAi::evaluate_move(&game, mv), -2);
        }

        let mut chosen = HashSet::new();
        for seed in 0..32 {
            let mut ai = V0HeuristicAi::with_seed(seed);
            let mv = ai.choose_move(&game).expect("should choose a move");
            assert!(valid.contains(&mv));
            chosen.insert(mv);
        }
        assert!(
            chosen.len() > 1,
            "random tie-breaking should vary across seeds"
        );
    }

    #[test]
    fn completes_full_reversi_mode_game_legally() {
        let mut game = Game::with_mode(reversi_core::GameMode::Reversi);
        let mut white_ai = V0HeuristicAi::with_seed(111);
        let mut black_ai = V0HeuristicAi::with_seed(222);

        let mut moves_played = 0;
        while !game.is_game_over() {
            let chosen = match game.current_turn().player {
                Piece::White => white_ai.choose_move(&game),
                Piece::Black => black_ai.choose_move(&game),
            }
            .expect("active player must have a move before GameOver");

            game.try_play(chosen).expect("AI must always choose a legal move");
            moves_played += 1;
            assert!(moves_played <= 64, "Reversi has at most 64 moves");
        }

        assert!(game.outcome().is_some());
        assert!(moves_played >= 4);
    }

    #[test]
    fn prefers_corner_over_interior_move() {
        let mut grid = empty_grid();
        // White can take corner (0,0) via (0,1)=B, (0,2)=W
        // or interior (3,2) via (3,3)=B, (3,4)=W
        grid[0][1] = Some(Piece::Black);
        grid[0][2] = Some(Piece::White);
        grid[3][3] = Some(Piece::Black);
        grid[3][4] = Some(Piece::White);

        let game = Game::from_board(Board::from_pieces(grid), Piece::White);
        let mut ai = V0HeuristicAi::with_seed(1);

        assert_eq!(ai.choose_move(&game), Some(Coord::from((0, 0))));
    }

    #[test]
    fn legal_c_square_move_with_zero_heuristic_value_is_still_played() {
        // Regression test for original C bug:
        // Playing B1 (0,1) [weight -1] capturing C2 (1,2) [weight +1] has move_value == 0.
        // In the C code, score == 0 caused the legal move to be rejected as illegal!
        let mut grid = empty_grid();
        grid[1][2] = Some(Piece::Black);
        grid[2][3] = Some(Piece::White);

        let game = Game::from_board(Board::from_pieces(grid), Piece::White);
        let mv = game
            .current_turn()
            .valid_moves
            .iter()
            .find(|m| *m.coord() == Coord::from((0, 1)))
            .expect("B1 must be a legal move");

        assert_eq!(V0HeuristicAi::move_value(mv), 0);

        let mut ai = V0HeuristicAi::with_seed(42);
        assert_eq!(ai.choose_move(&game), Some(Coord::from((0, 1))));
    }

    #[test]
    fn multi_directional_capture_counts_placed_square_weight_only_once() {
        // Playing corner (0,0) [weight 50] capturing (0,1) [-1] and (1,0) [-1] across two directions.
        // Correct value: 50 + (-1) + (-1) = 48 (NOT 50 + (-1) + 50 + (-1) = 98 as in C!).
        let outcome = PositionalOutcome::new(
            (0, 0).into(),
            vec![(0, 1).into(), (1, 0).into()],
        );
        assert_eq!(V0HeuristicAi::move_value(&outcome), 48);
    }

    #[test]
    fn negative_opponent_reply_does_not_create_fake_bonus() {
        // Set up a board where White plays (2,2), leaving Black with ONLY an X-square reply (1,1)
        // capturing (2,2) [move_value = -10 + 1 = -9].
        // Opponent opportunity must be clamped at 0, not -9!
        let mut grid = empty_grid();
        grid[2][3] = Some(Piece::Black);
        grid[2][4] = Some(Piece::White);
        grid[3][3] = Some(Piece::Black);

        let game = Game::from_board(Board::from_pieces(grid), Piece::White);
        let opp = V0HeuristicAi::opponent_opportunity(&game, (2, 2).into());
        assert!(opp >= 0, "opponent opportunity must never be negative");
    }

    #[test]
    fn avoids_x_square_when_safe_move_exists() {
        let mut grid = empty_grid();
        // Option 1: X-square (1,1) capturing (2,2)=B bracketed by (3,3)=W
        // Option 2: Interior (4,2) capturing (4,3)=B bracketed by (4,4)=W
        grid[2][2] = Some(Piece::Black);
        grid[3][3] = Some(Piece::White);
        grid[4][3] = Some(Piece::Black);
        grid[4][4] = Some(Piece::White);

        let game = Game::from_board(Board::from_pieces(grid), Piece::White);
        let mut ai = V0HeuristicAi::with_seed(7);

        let chosen = ai.choose_move(&game).unwrap();
        assert_ne!(chosen, Coord::from((1, 1)));
    }

    #[test]
    fn returns_none_when_game_is_over() {
        let mut grid = empty_grid();
        grid[0][0] = Some(Piece::White);
        let game = Game::from_board(Board::from_pieces(grid), Piece::White);
        assert!(game.is_game_over());

        let mut ai = V0HeuristicAi::with_seed(1);
        assert_eq!(ai.choose_move(&game), None);
    }

    #[test]
    fn completes_full_ai_vs_ai_game_legally() {
        let mut game = Game::new();
        let mut white_ai = V0HeuristicAi::with_seed(100);
        let mut black_ai = V0HeuristicAi::with_seed(200);

        let mut moves_played = 0;
        while !game.is_game_over() {
            let chosen = match game.current_turn().player {
                Piece::White => white_ai.choose_move(&game),
                Piece::Black => black_ai.choose_move(&game),
            }
            .expect("active player must have a move before GameOver");

            game.try_play(chosen).expect("AI must always choose a legal move");
            moves_played += 1;
            assert!(moves_played <= 60, "Reversi has at most 60 moves");
        }

        assert!(game.outcome().is_some());
        assert!(moves_played > 0);
    }
}
