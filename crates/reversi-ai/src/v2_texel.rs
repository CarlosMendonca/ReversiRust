use reversi_core::{Coord, Game};

use crate::bitboard::{sq_to_coord, BitboardState};
use crate::eval::EvalWeights;
use crate::search::{SearchConfig, Searcher};
use crate::{AiPlayer, MoveStats};

/// v2 AI: Bitboard Negamax + Alpha-Beta + TT + Exact Endgame Solver
/// using Texel-tuned phase-interpolated integer heuristic weights.
pub struct V2TexelAi {
    searcher: Searcher,
    last_stats: Option<MoveStats>,
}

impl V2TexelAi {
    pub fn new() -> Self {
        Self::with_config(SearchConfig::default())
    }

    pub fn with_config(config: SearchConfig) -> Self {
        Self {
            searcher: Searcher::new(EvalWeights::v2_texel(), config),
            last_stats: None,
        }
    }
}

impl Default for V2TexelAi {
    fn default() -> Self {
        Self::new()
    }
}

impl AiPlayer for V2TexelAi {
    fn id(&self) -> &'static str {
        "v2"
    }

    fn name(&self) -> &'static str {
        "v2 (Texel-Tuned Negamax)"
    }

    fn description(&self) -> &'static str {
        "Bitboard Negamax + Alpha-Beta + TT + exact endgame solver (Texel-tuned weights)"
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
    fn v2_completes_full_game_legally_and_reports_stats() {
        let cfg = SearchConfig {
            max_depth: 3,
            #[cfg(feature = "std")]
            time_limit: Some(Duration::from_millis(200)),
            max_nodes: None,
            endgame_threshold: 8,
            tt_bits: 13,
        };
        let mut white = V2TexelAi::with_config(cfg);
        let mut black = V2TexelAi::with_config(cfg);
        let mut game = Game::new();

        while !game.is_game_over() {
            let mv = match game.current_turn().player {
                Piece::White => white.choose_move(&game),
                Piece::Black => black.choose_move(&game),
            }
            .expect("v2 must produce a legal move");
            game.try_play(mv).expect("v2 move must be legal");
        }

        assert!(game.outcome().is_some());
        assert!(white.last_move_stats().is_some() || black.last_move_stats().is_some());
    }
}
