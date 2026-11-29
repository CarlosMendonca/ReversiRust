use array2d::Array2D;

use crate::coord::{Coord, Vector};
use crate::piece::{BoardSquare, Piece};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Board {
    squares: Array2D<BoardSquare>,
}

impl Board {
    pub const BOARD_SIZE: usize = 8; // keep this low to avoid problems with isize <-> conversions

    /// Creates a standard Ollehto starting board:
    /// D4 (3,3) = White, E5 (4,4) = White, E4 (3,4) = Black, D5 (4,3) = Black.
    pub fn new() -> Board {
        let mut board = Board::empty();

        board.squares[(3, 3)] = BoardSquare::Played(Piece::White);
        board.squares[(4, 4)] = BoardSquare::Played(Piece::White);
        board.squares[(3, 4)] = BoardSquare::Played(Piece::Black);
        board.squares[(4, 3)] = BoardSquare::Played(Piece::Black);

        board
    }

    /// Creates an empty 8x8 board (used for the opening phase of classic Reversi).
    pub fn empty() -> Board {
        Board {
            squares: Array2D::filled_with(BoardSquare::Unplayed, Board::BOARD_SIZE, Board::BOARD_SIZE),
        }
    }

    pub fn from_pieces(pieces: [[Option<Piece>; Board::BOARD_SIZE]; Board::BOARD_SIZE]) -> Board {
        let mut board = Board {
            squares: Array2D::filled_with(BoardSquare::Unplayed, Board::BOARD_SIZE, Board::BOARD_SIZE),
        };

        for (row_idx, row) in pieces.iter().enumerate() {
            for (col_idx, cell) in row.iter().enumerate() {
                if let Some(piece) = cell {
                    board.squares[(row_idx, col_idx)] = BoardSquare::Played(*piece);
                }
            }
        }

        board
    }

    pub fn size(&self) -> usize {
        Board::BOARD_SIZE
    }

    pub fn is_in_bounds(&self, coord: &Coord) -> bool {
        coord.row < self.squares.num_rows() && coord.col < self.squares.num_columns()
    }

    pub fn square_at(&self, coord: Coord) -> BoardSquare {
        self.get_coord_square_at(coord).1
    }

    pub fn rows(&self) -> impl Iterator<Item = impl Iterator<Item = BoardSquare> + '_> + '_ {
        self.squares.rows_iter().map(|row| row.copied())
    }

    pub fn get_coord_square_at(&self, coord: Coord) -> (Coord, BoardSquare) {
        self.get_coord_square_towards(coord, (0, 0).into(), 0)
    }

    // This method will fail catastrophically for big board sizes (isize::MAX+1)!
    pub fn get_coord_square_towards(&self, coord: Coord, vector: Vector, hops: usize) -> (Coord, BoardSquare) {
        match coord.towards(&vector, hops) {
            Some(dest) if dest.row < self.squares.num_rows() && dest.col < self.squares.num_columns() => {
                (dest, self.squares[(dest.row, dest.col)])
            }
            _ => (coord, BoardSquare::OutOfBounds),
        }
    }

    // This is a naive method that could put the board in an invalid state,
    // which is okay because it optimizes the code by avoiding roundtrips and
    // makes it so that the Board doesn't know the rules of the game
    pub(crate) fn set_squares(&mut self, coords: &Vec<Coord>, player: Piece) {
        for coord in coords {
            self.squares[(coord.row, coord.col)] = BoardSquare::Played(player);
        }
    }
}

impl Default for Board {
    fn default() -> Self {
        Board::new()
    }
}

#[cfg(test)]
mod tests {
    use super::{Board, BoardSquare, Piece};
    use crate::coord::Coord;

    #[test]
    fn can_initialize_board() {
        let board = Board::new();

        // Asserting standard Ollehto initial positions
        assert_eq!(board.squares[(3, 3)], BoardSquare::Played(Piece::White));
        assert_eq!(board.squares[(4, 4)], BoardSquare::Played(Piece::White));
        assert_eq!(board.squares[(3, 4)], BoardSquare::Played(Piece::Black));
        assert_eq!(board.squares[(4, 3)], BoardSquare::Played(Piece::Black));

        // Asserting board size, which must be 8 to avoid problems with isize <-> conversions
        assert_eq!(board.squares.num_columns(), 8);
        assert_eq!(board.squares.num_rows(), 8);

        let empty = Board::empty();
        assert_eq!(empty.square_at((3, 3).into()), BoardSquare::Unplayed);
        assert_eq!(empty.square_at((4, 4).into()), BoardSquare::Unplayed);
    }

    #[test]
    fn capture_pieces_correctly() {
        let mut board = Board::new();
        let coords: &mut Vec<Coord> = &mut Vec::new();
        coords.push((3, 2).into());
        coords.push((3, 3).into());

        board.set_squares(coords, Piece::Black);

        assert_eq!(board.squares[(3, 2)], BoardSquare::Played(Piece::Black));
        assert_eq!(board.squares[(3, 3)], BoardSquare::Played(Piece::Black));
    }

    #[test]
    fn is_in_bounds_checks_correctly() {
        let board = Board::new();

        // Valid coordinates
        assert!(board.is_in_bounds(&(0, 0).into()));  // top-left corner
        assert!(board.is_in_bounds(&(7, 7).into()));  // bottom-right corner
        assert!(board.is_in_bounds(&(3, 4).into()));  // center

        // Out of bounds
        assert!(!board.is_in_bounds(&(8, 0).into())); // one past last row
        assert!(!board.is_in_bounds(&(0, 8).into())); // one past last column
        assert!(!board.is_in_bounds(&(9, 9).into())); // well beyond
    }

    #[test]
    fn exposes_squares_and_rows_for_frontends() {
        let board = Board::new();

        assert_eq!(board.size(), 8);
        assert_eq!(board.square_at((3, 3).into()), BoardSquare::Played(Piece::White));
        assert_eq!(board.square_at((3, 4).into()), BoardSquare::Played(Piece::Black));
        assert_eq!(board.square_at((0, 0).into()), BoardSquare::Unplayed);
        assert_eq!(board.square_at((8, 8).into()), BoardSquare::OutOfBounds);

        let rows: Vec<Vec<BoardSquare>> = board.rows().map(|r| r.collect()).collect();
        assert_eq!(rows.len(), 8);
        assert!(rows.iter().all(|row| row.len() == 8));
        assert_eq!(rows[3][3], BoardSquare::Played(Piece::White));
        assert_eq!(rows[4][3], BoardSquare::Played(Piece::Black));
    }
}
