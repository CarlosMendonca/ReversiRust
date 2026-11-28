use std::cmp::Ordering;
use std::error::Error;
use std::fmt;

use crate::board::Board;
use crate::coord::{Coord, Vector};
use crate::piece::*;
use crate::move_result::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    pub player: Piece,
    pub valid_moves: Vec<PositionalOutcome>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameState {
    New,
    Played,
    PlayedAndPassed,
    GameOver,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameOutcome {
    Winner(Piece),
    Tie,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Score {
    black: usize,
    white: usize,
}

impl Score {
    pub fn new(black: usize, white: usize) -> Score {
        Score { black, white }
    }

    pub fn for_player(&self, piece: Piece) -> usize {
        match piece {
            Piece::Black => self.black,
            Piece::White => self.white,
        }
    }

    fn add(&mut self, piece: Piece, points: usize) {
        match piece {
            Piece::Black => self.black += points,
            Piece::White => self.white += points,
        }
    }

    fn subtract(&mut self, piece: Piece, points: usize) {
        match piece {
            Piece::Black => self.black -= points,
            Piece::White => self.white -= points,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Game {
    board: Board,
    current_turn: Turn,
    state: GameState,
    score: Score,
}

impl Game {
    pub fn new() -> Game {
        // Initialize game
        let mut game = Game {
            board: Board::new(),
            current_turn: Turn { player: Piece::White, valid_moves: Vec::new() },
            state: GameState::New,
            score: Score::new(2, 2),
        };
        
        // Advance to next turn knows how to handle a new game
        game.advance_to_next_turn();
        game
    }

    pub fn from_board(board: Board, next_player: Piece) -> Game {
        let mut black = 0;
        let mut white = 0;
        for row in board.rows() {
            for square in row {
                match square {
                    BoardSquare::Played(Piece::Black) => black += 1,
                    BoardSquare::Played(Piece::White) => white += 1,
                    BoardSquare::Unplayed | BoardSquare::OutOfBounds => {}
                }
            }
        }

        let mut game = Game {
            board,
            current_turn: Turn {
                player: next_player,
                valid_moves: Vec::new(),
            },
            state: GameState::New,
            score: Score::new(black, white),
        };

        game.advance_to_next_turn();
        if game.current_turn_has_valid_moves() {
            return game;
        }

        game.state = GameState::PlayedAndPassed;
        game.advance_to_next_turn();
        if game.current_turn_has_valid_moves() {
            return game;
        }

        game.state = GameState::GameOver;
        game
    }

    pub fn board(&self) -> &Board {
        &self.board
    }

    pub fn current_turn(&self) -> &Turn {
        &self.current_turn
    }

    pub fn score(&self) -> &Score {
        &self.score
    }

    pub fn state(&self) -> GameState {
        self.state
    }

    pub fn outcome(&self) -> Option<GameOutcome> {
        if self.state != GameState::GameOver {
            return None;
        }

        let white = self.score.for_player(Piece::White);
        let black = self.score.for_player(Piece::Black);

        Some(match white.cmp(&black) {
            Ordering::Greater => GameOutcome::Winner(Piece::White),
            Ordering::Less => GameOutcome::Winner(Piece::Black),
            Ordering::Equal => GameOutcome::Tie,
        })
    }

    fn check_move_for(&self, player: Piece, at_coord: Coord) -> MoveResult {
        let (_, square) = self.board.get_coord_square_at(at_coord);
        match square {
            BoardSquare::Played(_) => MoveResult::Invalid,
            BoardSquare::OutOfBounds => MoveResult::OutOfBounds,
            BoardSquare::Unplayed => {
                let mut captured_coords: Vec<Coord> = Vec::new();

                let vectors = Game::get_direction_vectors();
                for vector in vectors {
                    let x = self.get_captured_coords_for(player, at_coord, vector);
                    captured_coords.extend(x);
                }

                match captured_coords.len() {
                    0 => MoveResult::Invalid,
                    _ => MoveResult::Valid(PositionalOutcome::new(
                        at_coord,
                        captured_coords,
                    )),
                }
            }
        }
    }

    pub fn try_play(&mut self, move_coord: Coord) -> Result<(), PlayError> {
        if self.state == GameState::GameOver { return Err(PlayError::GameOver); }

        if !self.board.is_in_bounds(&move_coord) { return Err(PlayError::OutOfBounds); }

        let confirmed_valid_move = self.current_turn.valid_moves
            .iter()
            .find(|mv| *mv.coord() == move_coord)
            .ok_or(PlayError::InvalidMove)?;

        // Place the new piece and flip captured pieces
        let mut coords_to_flip = confirmed_valid_move.changed_coords().clone(); // get pre-calculated coords to flip from valid play
        coords_to_flip.push(*confirmed_valid_move.coord()); // add the play itself; maybe this should already be inside the coords to flip
        self.board.set_squares(&coords_to_flip, self.current_turn.player);

        // TODO: determine if this is the best way of keeping track of the score (as you go versus counting)
        let captured_count = confirmed_valid_move.changed_coords().len();
        self.score.add(self.current_turn.player, captured_count + 1); // Number of opponent pieces captured + the piece placed
        self.score.subtract(self.current_turn.player.opponent(), captured_count); // Number of pieces captued by player

        self.state = GameState::Played;
        self.advance_to_next_turn();

        if self.current_turn_has_valid_moves() { return Ok(()); }

        // Else, process another turn
        self.state = GameState::PlayedAndPassed;
        self.advance_to_next_turn();
        
        if self.current_turn_has_valid_moves() { return Ok(()); }

        // Else return GameOver
        self.state = GameState::GameOver;
        Ok(())
    }

    fn advance_to_next_turn(&mut self) {
        debug_assert_ne!(self.state, GameState::GameOver, "advance_to_next_turn called in GameOver state");

        let next_turn_player = match self.state {
            GameState::New => self.current_turn.player,
            GameState::Played | GameState::PlayedAndPassed => self.current_turn.player.opponent(),
            GameState::GameOver => unreachable!(),
        };

        self.current_turn = Turn {
            player: next_turn_player,
            valid_moves: self.calculate_valid_moves_for(next_turn_player),
        };
    }

    fn current_turn_has_valid_moves(&self) -> bool {
        !self.current_turn.valid_moves.is_empty()
    }

    fn calculate_valid_moves_for(&self, player: Piece) -> Vec<PositionalOutcome> {
        let mut valid_moves = Vec::new();

        // for every square in the board, check if playing that move as the current player is possible and cache it in a list of valid moves
        for row in 1..=Board::BOARD_SIZE {
            for column in 1..=Board::BOARD_SIZE {
                match self.check_move_for(player, (row - 1, column - 1).into()) {
                    MoveResult::Valid(_move) => valid_moves.push(_move),
                    _ => (), // don't add the invalid plays
                }
            }
        }

        valid_moves        
    }

    fn get_direction_vectors() -> [Vector; 8] {
        [
            ( 0,  1).into(),
            ( 1,  0).into(),
            ( 1,  1).into(),
            ( 0, -1).into(),
            (-1,  0).into(),
            (-1, -1).into(),
            ( 1, -1).into(),
            (-1,  1).into(),
        ]
    }

    fn get_captured_coords_for(&self, player: Piece, at_coord: Coord, for_vector: Vector) -> Vec<Coord> {
        let mut hops: usize = 1;
        let mut switchable_coords: Vec<Coord> = Vec::new();

        loop {
            let (current_coord, current_square) = self.board.get_coord_square_towards(at_coord, for_vector, hops);

            match current_square {
                BoardSquare::Played(piece) if piece == player.opponent() => {
                    hops += 1;
                    switchable_coords.push(current_coord);
                }
                BoardSquare::Played(_) => return switchable_coords,
                _ => return Vec::new(),
            }
        }
    }
}

impl Default for Game {
    fn default() -> Self {
        Game::new()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayError {
    InvalidMove,
    OutOfBounds,
    GameOver,
}

impl fmt::Display for PlayError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            PlayError::InvalidMove => write!(f, "Invalid move"),
            PlayError::OutOfBounds => write!(f, "Out of bounds"),
            PlayError::GameOver => write!(f, "Game is over"),
        }
    }
}

impl Error for PlayError {}

#[cfg(test)]
mod tests {
    use super::{BoardSquare, Game, GameOutcome, MoveResult, Piece, PositionalOutcome, Score, Turn};
    use crate::{coord::Coord, game::GameState};

    #[test]
    fn can_initialize_game() {
        let game = Game::new();

        // Assert first player, which is White
        assert_eq!(game.current_turn.player, Piece::White);
        assert_eq!(game.state, GameState::New);

        assert_eq!(game.score.for_player(Piece::White), 2);
        assert_eq!(game.score.for_player(Piece::Black), 2);
    }

    #[test]
    fn checking_invalid_play_sets_status_correctly() {
        let game = Game::new();

        let move_1 = game.check_move_for(game.current_turn.player, (0, 0).into());
        let move_2 = game.check_move_for(game.current_turn.player, (9, 9).into()); 

        // Asserting an invalid play (first row, first column on a starting board)
        assert_eq!(move_1, MoveResult::Invalid);
        assert_eq!(move_2, MoveResult::OutOfBounds);
    }

    #[test]
    fn checking_valid_play_sets_state_correctly() {
        let game = Game::new();
        let mut play: MoveResult;

        play = game.check_move_for(game.current_turn.player,(3, 2).into());
        assert_eq!(
            play,
            MoveResult::Valid(PositionalOutcome::new(
                (3, 2).into(),
                vec![(3, 3).into()],
            ))
        );

        play = game.check_move_for(game.current_turn.player,(2, 3).into());
        assert_eq!(
            play,
            MoveResult::Valid(PositionalOutcome::new((2, 3).into(), vec![(3, 3).into()]))
        );

        play = game.check_move_for(game.current_turn.player,(4, 5).into());
        assert_eq!(
            play,
            MoveResult::Valid(PositionalOutcome::new((4, 5).into(), vec![(4, 4).into()]))
        );

        play = game.check_move_for(game.current_turn.player,(5, 4).into());
        assert_eq!(
            play,
            MoveResult::Valid(PositionalOutcome::new((5, 4).into(), vec![(4, 4).into()]))
        );
    }

    #[test]
    fn playing_invalid_play_returns_error() {
        let mut game = Game::new();

        assert!(game.try_play((0, 0).into()).is_err());
    }

    #[test]
    fn playing_valid_play_advances_game() {
        let mut game = Game::new();

        assert!(game.try_play((3, 2).into()).is_ok());

        assert_eq!(game.current_turn.player, Piece::Black);


        assert_eq!(
            game.board.get_coord_square_at((3, 3).into()),
            (Coord::from((3, 3)), BoardSquare::Played(Piece::White))
        );
        assert_eq!(
            game.board.get_coord_square_at((3, 2).into()),
            (Coord::from((3, 2)), BoardSquare::Played(Piece::White))
        );
    }

    #[test]
    fn initialized_game_checks_available_positions_correctly() {
        let game = Game::new();

        assert_eq!(game.current_turn.valid_moves.len(), 4);

        assert_eq!(*game.current_turn.valid_moves[0].coord(), Coord::from((2, 3)));
        assert_eq!(*game.current_turn.valid_moves[1].coord(), Coord::from((3, 2)));
        assert_eq!(*game.current_turn.valid_moves[2].coord(), Coord::from((4, 5)));
        assert_eq!(*game.current_turn.valid_moves[3].coord(), Coord::from((5, 4)));
    }

    #[test]
    fn game_checks_limits_of_the_board_correctly() {
        // This test catches the off-by-one bug where the loop uses
        // `1..Board::BOARD_SIZE` instead of `1..=Board::BOARD_SIZE`,
        // which would skip checking row 7 and column 7 (0-indexed).
        let mut game: Game = Game::new();

        // Minimal setup: White at (5,5), Black at (6,6)
        // White playing at (7,7) captures the Black piece via the diagonal
        game.board.set_squares(&vec![(5, 5).into()], Piece::White);
        game.board.set_squares(&vec![(6, 6).into()], Piece::Black);

        let next_turn_player = Piece::White;
        game.current_turn = Turn {
            player: next_turn_player,
            valid_moves: game.calculate_valid_moves_for(next_turn_player),
        };

        let corner_move = game
            .current_turn.valid_moves
            .iter()
            .find(|play| *play.coord() == Coord::from((7, 7)));

        assert_eq!(
            corner_move,
            Some(&PositionalOutcome::new(
                (7, 7).into(),        // coord
                vec![(6, 6).into()],  // captured piece
            ))
        );
    }

    #[test]
    fn played_game_rechecks_available_positions_correctly() {
        let mut game = Game::new();

        assert_eq!(game.current_turn.player, Piece::White);

        let result = game.try_play((2, 3).into());
        assert!(result.is_ok());

        assert_eq!(game.current_turn.valid_moves.len(), 3);
        assert_eq!(game.current_turn.player, Piece::Black);


        assert_eq!(*game.current_turn.valid_moves[0].coord(), Coord::from((2, 2)));
        assert_eq!(*game.current_turn.valid_moves[1].coord(), Coord::from((2, 4)));
        assert_eq!(*game.current_turn.valid_moves[2].coord(), Coord::from((4, 2)));
    }

    /// Creates a Game where all squares are White except for the given
    /// black and empty positions. Current player is set to White with
    /// available positions already calculated.
    fn generate_endgame(
        black: &[Coord],
        empty: &[Coord],
    ) -> Game {
        let mut game = Game::new();

        let white: Vec<Coord> = (0..8)
            .flat_map(|r| (0..8).map(move |c| (r, c).into()))
            .filter(|pos| !black.contains(pos) && !empty.contains(pos))
            .collect();

        game.board.set_squares(&white, Piece::White);
        game.board.set_squares(&black.to_vec(), Piece::Black);

        let next_turn_player = Piece::White;
        game.current_turn = Turn {
            player: next_turn_player,
            valid_moves: game.calculate_valid_moves_for(next_turn_player),
        };

        game
    }

    #[test]
    fn turn_passes_when_opponent_has_no_moves() {
        // Nearly-full board:
        //      0  1  2  3  4  5  6  7
        //  0:  W  .  W  W  W  W  W  W
        //  1:  W  B  W  W  W  W  W  W
        //  2:  W  W  W  W  W  W  W  W
        //  3:  W  W  W  W  W  W  W  W
        //  4:  W  W  W  W  W  W  W  W
        //  5:  W  W  W  W  W  W  W  W
        //  6:  W  W  W  W  W  W  W  W
        //  7:  W  W  W  W  W  B  .  W
        //
        // White plays (7,6), capturing (7,5).
        // After: Black only at (1,1), empty only at (0,1).
        // Black cannot play (0,1) -- no direction has White leading to Black.
        // White CAN play (0,1) -- direction (1,0): (1,1)=B --> (2,1)=W.
        // So Black's turn is passed and White plays again.
        let mut game = generate_endgame(
            &[(1, 1).into(), (7, 5).into()],
            &[(0, 1).into(), (7, 6).into()],
        );

        assert_eq!(game.current_turn.player, Piece::White); // before playing, player is White
        let result = game.try_play((7, 6).into());
        assert!(result.is_ok());

        assert_eq!(game.current_turn.player, Piece::White); // after playing, player is still White

        assert_eq!(game.state, GameState::PlayedAndPassed);
    }

    #[test]
    fn game_over_when_neither_player_has_moves() {
        // Nearly-full board (same as pass test but (0,0)=B instead of (1,1)=B):
        //      0  1  2  3  4  5  6  7
        //  0:  B  .  W  W  W  W  W  W
        //  1:  W  W  W  W  W  W  W  W
        //  2:  W  W  W  W  W  W  W  W
        //  3:  W  W  W  W  W  W  W  W
        //  4:  W  W  W  W  W  W  W  W
        //  5:  W  W  W  W  W  W  W  W
        //  6:  W  W  W  W  W  W  W  W
        //  7:  W  W  W  W  W  B  .  W
        //
        // White plays (7,6), capturing (7,5).
        // After: Black only at (0,0), empty only at (0,1).
        // Black cannot play (0,1) -- no direction has White leading to Black.
        // White cannot play (0,1) either -- (0,0) is in the corner, uncapturable.
        // Neither player can move --> game over.
        let mut game = generate_endgame(
            &[(0, 0).into(), (7, 5).into()],
            &[(0, 1).into(), (7, 6).into()],
        );

        assert_eq!(game.current_turn.player, Piece::White); // initial condition from the Board factory
        let result = game.try_play((7, 6).into());
        assert!(result.is_ok());


        assert_eq!(game.state, GameState::GameOver);
    }

    #[test]
    fn score_tracks_correctly_after_plays() {
        let mut game = Game::new();

        // Initial scores: 2 each
        assert_eq!(game.score.for_player(Piece::White), 2);
        assert_eq!(game.score.for_player(Piece::Black), 2);

        // White plays (3,2), captures 1 black piece at (3,3)
        // White: 2 + 1 (placed) + 1 (captured) = 4
        // Black: 2 - 1 (lost) = 1
        game.try_play((3, 2).into()).unwrap();

        assert_eq!(game.score.for_player(Piece::White), 4);
        assert_eq!(game.score.for_player(Piece::Black), 1);
    }

    #[test]
    fn outcome_reports_none_while_playing_and_winner_on_game_over() {
        let mut game = generate_endgame(
            &[(0, 0).into(), (7, 5).into()],
            &[(0, 1).into(), (7, 6).into()],
        );
        // Set scores to match the endgame board: 60 White, 2 Black
        game.score = Score::new(2, 60);

        assert_eq!(game.outcome(), None);

        game.try_play((7, 6).into()).unwrap();

        assert_eq!(game.state(), GameState::GameOver);
        assert_eq!(game.outcome(), Some(GameOutcome::Winner(Piece::White)));
    }

    #[test]
    fn from_board_calculates_scores_passes_and_game_over() {
        use crate::board::Board;

        // Board where (0,0)=W and (0,1)=B:
        // - White can play (0,2), capturing (0,1).
        // - Black has NO legal move because White sits in corner (0,0).
        let mut grid = [[None; 8]; 8];
        grid[0][0] = Some(Piece::White);
        grid[0][1] = Some(Piece::Black);
        let board = Board::from_pieces(grid);

        // Starting with White: White has a valid move at (0,2)
        let game = Game::from_board(board.clone(), Piece::White);
        assert_eq!(game.state(), GameState::New);
        assert_eq!(game.current_turn().player, Piece::White);
        assert_eq!(game.score().for_player(Piece::Black), 1);
        assert_eq!(game.score().for_player(Piece::White), 1);
        assert_eq!(game.current_turn().valid_moves.len(), 1);
        assert_eq!(*game.current_turn().valid_moves[0].coord(), Coord::from((0, 2)));

        // Starting with Black: Black has no move, so turn passes to White
        let passed = Game::from_board(board, Piece::Black);
        assert_eq!(passed.state(), GameState::PlayedAndPassed);
        assert_eq!(passed.current_turn().player, Piece::White);

        // Board where neither player has a move -> GameOver
        let mut over_grid = [[None; 8]; 8];
        over_grid[0][0] = Some(Piece::White);
        let over = Game::from_board(Board::from_pieces(over_grid), Piece::White);
        assert_eq!(over.state(), GameState::GameOver);
        assert_eq!(over.outcome(), Some(GameOutcome::Winner(Piece::White)));
    }
}
