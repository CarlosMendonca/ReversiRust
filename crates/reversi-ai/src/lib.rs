pub mod bitboard;
pub mod random;
mod rng;
pub mod v0_heuristic;

use reversi_core::{Coord, Game};

pub use bitboard::BitboardState;
pub use random::RandomAi;
pub use v0_heuristic::V0HeuristicAi;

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
}

/// Registry of available AI implementations that can be selected before or during a game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiKind {
    V0Heuristic,
}

impl AiKind {
    /// All registered AI modules, in version order.
    pub const ALL: &'static [AiKind] = &[AiKind::V0Heuristic];

    pub fn id(self) -> &'static str {
        match self {
            AiKind::V0Heuristic => "v0",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            AiKind::V0Heuristic => "v0 (Pothelo Heuristic)",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            AiKind::V0Heuristic => {
                "1-ply positional weights + opponent opportunity minimization (bug-fixed 2002 C heuristic)"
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
            AiKind::V0Heuristic => Box::new(V0HeuristicAi::new()),
        }
    }

    pub fn build_with_seed(self, seed: u64) -> Box<dyn AiPlayer> {
        match self {
            AiKind::V0Heuristic => Box::new(V0HeuristicAi::with_seed(seed)),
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
}
