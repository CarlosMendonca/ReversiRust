use reversi_core::{Coord, Game, GameState};

use crate::bitboard::{sq_to_coord, BitboardState};
use crate::patterns::PatternEvaluator;
use crate::search::{SearchConfig, Searcher};
use crate::{AiPlayer, MoveStats};

/// v3 AI: Bitboard Negamax + Alpha-Beta + TT + Exact Endgame Solver
/// using Logistello/Edax-style base-3 pattern lookup tables trained via parallel Texel tuning.
pub struct V3PatternsAi {
    searcher: Searcher<&'static PatternEvaluator>,
    last_stats: Option<MoveStats>,
}

impl V3PatternsAi {
    pub fn new() -> Self {
        Self::with_config(SearchConfig::default())
    }

    pub fn with_config(config: SearchConfig) -> Self {
        Self {
            searcher: Searcher::new(PatternEvaluator::v3_static(), config),
            last_stats: None,
        }
    }
}

impl Default for V3PatternsAi {
    fn default() -> Self {
        Self::new()
    }
}

impl AiPlayer for V3PatternsAi {
    fn id(&self) -> &'static str {
        "v3"
    }

    fn name(&self) -> &'static str {
        "v3 (Pattern-Table Negamax)"
    }

    fn description(&self) -> &'static str {
        "Bitboard Negamax + Alpha-Beta + TT + exact endgame solver (Logistello/Edax pattern tables)"
    }

    fn choose_move(&mut self, game: &Game) -> Option<Coord> {
        if game.state() == GameState::GameOver {
            self.last_stats = None;
            return None;
        }

        let state = BitboardState::from_game(game);
        let result = self.searcher.search(state);
        self.last_stats = Some(result.move_stats());
        result.best_move.map(sq_to_coord)
    }

    fn last_move_stats(&self) -> Option<MoveStats> {
        self.last_stats
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use reversi_core::{Game, GameState, Piece};

    use super::*;

    #[test]
    fn v3_loads_embedded_patterns_and_completes_full_game_legally() {
        let cfg = SearchConfig {
            max_depth: 3,
            time_limit: Some(Duration::from_millis(200)),
            endgame_threshold: 8,
            tt_bits: 13,
        };
        let mut white = V3PatternsAi::with_config(cfg);
        let mut black = V3PatternsAi::with_config(cfg);
        let mut game = Game::new();

        while game.state() != GameState::GameOver {
            let mv = match game.current_turn().player {
                Piece::White => white.choose_move(&game),
                Piece::Black => black.choose_move(&game),
            }
            .expect("v3 must produce a legal move");
            game.try_play(mv).expect("v3 move must be legal");
        }

        assert!(game.outcome().is_some());
        assert!(white.last_move_stats().is_some() || black.last_move_stats().is_some());
    }
}
