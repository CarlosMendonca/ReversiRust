use reversi_core::{Coord, Game, GameState};

use crate::rng::Rng;
use crate::AiPlayer;

/// Uniformly random legal mover, useful as an arena baseline.
#[derive(Debug, Clone)]
pub struct RandomAi {
    rng: Rng,
}

impl RandomAi {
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
}

impl Default for RandomAi {
    fn default() -> Self {
        Self::new()
    }
}

impl AiPlayer for RandomAi {
    fn id(&self) -> &'static str {
        "random"
    }

    fn name(&self) -> &'static str {
        "Random"
    }

    fn description(&self) -> &'static str {
        "Uniformly random legal move baseline"
    }

    fn choose_move(&mut self, game: &Game) -> Option<Coord> {
        if game.state() == GameState::GameOver {
            return None;
        }
        let valid = &game.current_turn().valid_moves;
        if valid.is_empty() {
            return None;
        }
        let idx = self.rng.next_usize(valid.len());
        Some(*valid[idx].coord())
    }
}
