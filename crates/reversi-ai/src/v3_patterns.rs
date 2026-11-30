use reversi_core::{Coord, Game};

use crate::bitboard::{sq_to_coord, BitboardState};
use crate::patterns::PatternEvaluator;
use crate::search::{SearchConfig, Searcher};
use crate::{AiPlayer, MoveStats};

/// v3 AI: Bitboard Negamax + Alpha-Beta + TT + Exact Endgame Solver
/// using Logistello/Edax-style base-3 pattern lookup tables trained via parallel Texel tuning.
pub struct V3PatternsAi {
    #[cfg(feature = "std")]
    searcher: Searcher<&'static PatternEvaluator>,
    #[cfg(not(feature = "std"))]
    searcher: Searcher<PatternEvaluator>,
    last_stats: Option<MoveStats>,
}

impl V3PatternsAi {
    pub fn new() -> Self {
        Self::with_config(SearchConfig::default())
    }

    pub fn with_config(config: SearchConfig) -> Self {
        Self {
            #[cfg(feature = "std")]
            searcher: Searcher::new(PatternEvaluator::v3_static(), config),
            #[cfg(not(feature = "std"))]
            searcher: Searcher::new(PatternEvaluator::v3_owned(), config),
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
        let mut never_stop = || false;
        self.choose_move_with_stop(game, &mut never_stop)
    }

    fn choose_move_with_stop(
        &mut self,
        game: &Game,
        should_stop: &mut dyn FnMut() -> bool,
    ) -> Option<Coord> {
        if game.is_game_over() {
            self.last_stats = None;
            return None;
        }

        let state = BitboardState::from_game(game);
        let result = self
            .searcher
            .search_for_mode_with_stop(state, game.mode(), should_stop);
        self.last_stats = Some(result.move_stats());
        result.best_move.map(sq_to_coord)
    }

    fn last_move_stats(&self) -> Option<MoveStats> {
        self.last_stats
    }
}

#[cfg(test)]
mod tests {
    #[cfg(feature = "std")]
    use std::time::Duration;

    use reversi_core::{Game, Piece};

    use super::*;

    #[test]
    fn v3_loads_embedded_patterns_and_completes_full_game_legally() {
        let cfg = SearchConfig {
            max_depth: 3,
            #[cfg(feature = "std")]
            time_limit: Some(Duration::from_millis(200)),
            max_nodes: None,
            endgame_threshold: 8,
            tt_bits: 13,
        };
        let mut white = V3PatternsAi::with_config(cfg);
        let mut black = V3PatternsAi::with_config(cfg);
        let mut game = Game::new();

        while !game.is_game_over() {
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
