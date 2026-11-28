#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Piece {
    Black,
    White,
}

impl Piece {
    pub fn opponent(&self) -> Piece {
        match self {
            Piece::Black => Piece::White,
            Piece::White => Piece::Black,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BoardSquare {
    Played(Piece),
    Unplayed,
    OutOfBounds,
}

#[cfg(test)]
mod tests {
    use crate::piece::Piece;

    #[test]
    fn can_determine_opponent() {
        assert_eq!(Piece::White.opponent(), Piece::Black);
        assert_eq!(Piece::Black.opponent(), Piece::White);
    }
}
