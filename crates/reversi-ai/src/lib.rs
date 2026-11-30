#![cfg_attr(not(feature = "std"), no_std)]

extern crate alloc;

pub mod bitboard;
pub mod eval;
pub mod patterns;
pub mod random;
mod rng;
pub mod search;
pub mod v0_heuristic;
pub mod v1_negamax;
pub mod v2_texel;
pub mod v3_patterns;

use alloc::boxed::Box;
use reversi_core::{Coord, Game};

pub use bitboard::BitboardState;
pub use eval::{EvalWeights, Evaluator};
pub use patterns::PatternEvaluator;
pub use random::RandomAi;
pub use search::{SearchConfig, SearchResult, Searcher};
pub use v0_heuristic::V0HeuristicAi;
pub use v1_negamax::V1NegamaxAi;
pub use v2_texel::V2TexelAi;
pub use v3_patterns::V3PatternsAi;

/// Optional per-move search telemetry reported by search-based AIs.
#[derive(Debug, Clone, Copy, Default)]
pub struct MoveStats {
    pub depth: u8,
    pub nodes: u64,
    pub is_exact: bool,
}

/// Common interface implemented by all pluggable Reversi AI modules.
pub trait AiPlayer {
    /// Short stable identifier used to select this AI (e.g. `"v0"`).
    fn id(&self) -> &'static str;

    /// Human-readable display name (e.g. `"v0 (Pothelo Heuristic)"`).
    fn name(&self) -> &'static str;

    /// Short description of the AI's strategy.
    fn description(&self) -> &'static str;

    /// Choose a legal move for the current turn's player, or `None` if no legal moves exist.
    fn choose_move(&mut self, game: &Game) -> Option<Coord>;

    /// Choose a legal move with a platform-agnostic stop predicate (e.g., Playdate's hardware
    /// millisecond timer). Defaults to calling `choose_move`.
    fn choose_move_with_stop(
        &mut self,
        game: &Game,
        _should_stop: &mut dyn FnMut() -> bool,
    ) -> Option<Coord> {
        self.choose_move(game)
    }

    /// Optional telemetry from the most recent `choose_move` call.
    fn last_move_stats(&self) -> Option<MoveStats> {
        None
    }
}

/// Registry of available AI implementations that can be selected before or during a game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiKind {
    Random,
    V0Heuristic,
    V1Negamax,
    V2Texel,
    V3Patterns,
}

impl AiKind {
    /// All registered AI modules, ordered from baseline to strongest.
    pub const ALL: &'static [AiKind] = &[
        AiKind::Random,
        AiKind::V0Heuristic,
        AiKind::V1Negamax,
        AiKind::V2Texel,
        AiKind::V3Patterns,
    ];

    pub fn id(self) -> &'static str {
        match self {
            AiKind::Random => "random",
            AiKind::V0Heuristic => "v0",
            AiKind::V1Negamax => "v1",
            AiKind::V2Texel => "v2",
            AiKind::V3Patterns => "v3",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            AiKind::Random => "Random",
            AiKind::V0Heuristic => "v0 (Pothelo Heuristic)",
            AiKind::V1Negamax => "v1 (Bitboard Negamax)",
            AiKind::V2Texel => "v2 (Texel-Tuned Negamax)",
            AiKind::V3Patterns => "v3 (Pattern-Table Negamax)",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            AiKind::Random => "Uniformly random legal move baseline",
            AiKind::V0Heuristic => {
                "1-ply positional weights + opponent opportunity minimization (bug-fixed 2002 C heuristic)"
            }
            AiKind::V1Negamax => {
                "Bitboard Negamax + Alpha-Beta + TT + exact endgame solver (hand-tuned tapered eval)"
            }
            AiKind::V2Texel => {
                "Bitboard Negamax + Alpha-Beta + TT + exact endgame solver (Texel-tuned weights)"
            }
            AiKind::V3Patterns => {
                "Bitboard Negamax + Alpha-Beta + TT + exact endgame solver (Logistello/Edax pattern tables)"
            }
        }
    }

    pub fn from_id(id: &str) -> Option<AiKind> {
        let trimmed = id.trim();
        Self::ALL
            .iter()
            .copied()
            .find(|kind| kind.id().eq_ignore_ascii_case(trimmed))
    }

    pub fn build(self) -> Box<dyn AiPlayer> {
        match self {
            AiKind::Random => Box::new(RandomAi::new()),
            AiKind::V0Heuristic => Box::new(V0HeuristicAi::new()),
            AiKind::V1Negamax => Box::new(V1NegamaxAi::new()),
            AiKind::V2Texel => Box::new(V2TexelAi::new()),
            AiKind::V3Patterns => Box::new(V3PatternsAi::new()),
        }
    }

    pub fn build_with_seed(self, seed: u64) -> Box<dyn AiPlayer> {
        match self {
            AiKind::Random => Box::new(RandomAi::with_seed(seed)),
            AiKind::V0Heuristic => Box::new(V0HeuristicAi::with_seed(seed)),
            AiKind::V1Negamax => Box::new(V1NegamaxAi::new()),
            AiKind::V2Texel => Box::new(V2TexelAi::new()),
            AiKind::V3Patterns => Box::new(V3PatternsAi::new()),
        }
    }

    pub fn build_with_search_config(self, seed: u64, config: SearchConfig) -> Box<dyn AiPlayer> {
        match self {
            AiKind::Random => Box::new(RandomAi::with_seed(seed)),
            AiKind::V0Heuristic => Box::new(V0HeuristicAi::with_seed(seed)),
            AiKind::V1Negamax => Box::new(V1NegamaxAi::with_config(config)),
            AiKind::V2Texel => Box::new(V2TexelAi::with_config(config)),
            AiKind::V3Patterns => Box::new(V3PatternsAi::with_config(config)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_ai_kind_case_insensitively() {
        assert_eq!(AiKind::from_id("v0"), Some(AiKind::V0Heuristic));
        assert_eq!(AiKind::from_id("V0"), Some(AiKind::V0Heuristic));
        assert_eq!(AiKind::from_id(" v0 "), Some(AiKind::V0Heuristic));
        assert_eq!(AiKind::from_id("unknown"), None);
    }

    #[test]
    fn built_ai_matches_registry_metadata() {
        for &kind in AiKind::ALL {
            let ai = kind.build();
            assert_eq!(ai.id(), kind.id());
            assert_eq!(ai.name(), kind.name());
            assert_eq!(ai.description(), kind.description());
        }
    }

    #[test]
    fn all_registered_ais_play_complete_games_in_both_ollehto_and_reversi() {
        use reversi_core::{Game, GameMode, Piece};

        let fast_cfg = SearchConfig {
            max_depth: 2,
            #[cfg(feature = "std")]
            time_limit: None,
            max_nodes: None,
            endgame_threshold: 6,
            tt_bits: 12,
        };

        for &mode in &[GameMode::Ollehto, GameMode::Reversi] {
            for &kind in AiKind::ALL {
                let mut game = Game::with_mode(mode);
                let mut black = kind.build_with_search_config(1, fast_cfg);
                let mut white = kind.build_with_search_config(2, fast_cfg);

                while !game.is_game_over() {
                    let mv = match game.current_turn().player {
                        Piece::Black => black.choose_move(&game),
                        Piece::White => white.choose_move(&game),
                    }
                    .expect("AI must produce a move");
                    game.try_play(mv)
                        .expect("AI move must be legal in both Ollehto and Reversi");
                }
                assert!(game.outcome().is_some());
            }
        }
    }
}
