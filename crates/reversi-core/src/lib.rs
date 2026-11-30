#![cfg_attr(not(feature = "std"), no_std)]

extern crate alloc;

pub mod board;
pub mod coord;
pub mod game;
pub mod move_result;
pub mod piece;

pub use board::Board;
pub use coord::{Coord, Vector};
pub use game::{Game, GameMode, GameOutcome, GamePhase, PlayError, Score, Turn, TurnType};
pub use move_result::{MoveResult, PositionalOutcome};
pub use piece::{BoardSquare, Piece};
