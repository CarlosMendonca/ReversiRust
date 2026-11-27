use std::fmt;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Coord {
    pub row: usize,
    pub col: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParseCoordError;

impl fmt::Display for ParseCoordError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Invalid coordinate format (expected e.g. C4)")
    }
}

impl FromStr for Coord {
    type Err = ParseCoordError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let trimmed = s.trim();
        let mut chars = trimmed.chars();

        let col_char = chars.next().ok_or(ParseCoordError)?;
        if !col_char.is_ascii_alphabetic() {
            return Err(ParseCoordError);
        }
        let col = (col_char.to_ascii_uppercase() as u8 - b'A') as usize;

        let row_str = chars.as_str().trim();
        let row_num: usize = row_str.parse().map_err(|_| ParseCoordError)?;
        if row_num == 0 {
            return Err(ParseCoordError);
        }

        Ok(Coord {
            row: row_num - 1,
            col,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vector {
    pub row: isize,
    pub col: isize,
}

impl From<(usize, usize)> for Coord {
    fn from(tuple: (usize, usize)) -> Self {
        Coord { row: tuple.0, col: tuple.1 }
    }
}

impl From<(isize, isize)> for Vector {
    fn from(tuple: (isize, isize)) -> Self {
        Vector { row: tuple.0, col: tuple.1 }
    }
}

impl Coord {
    pub fn towards(&self, vector: &Vector, hops: usize) -> Option<Coord> {
        let row = self.row as isize + vector.row * hops as isize;
        let col = self.col as isize + vector.col * hops as isize;
        if row < 0 || col < 0 {
            None
        } else {
            Some(Coord {
                row: row as usize,
                col: col as usize,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Coord, ParseCoordError};

    #[test]
    fn parses_valid_algebraic_coords() {
        assert_eq!("A1".parse::<Coord>(), Ok(Coord::from((0, 0))));
        assert_eq!("c4".parse::<Coord>(), Ok(Coord::from((3, 2))));
        assert_eq!("  H8 \n".parse::<Coord>(), Ok(Coord::from((7, 7))));
        assert_eq!("D 3".parse::<Coord>(), Ok(Coord::from((2, 3))));
    }

    #[test]
    fn parses_out_of_bounds_algebraic_coords_for_game_validation() {
        assert_eq!("I1".parse::<Coord>(), Ok(Coord::from((0, 8))));
        assert_eq!("A9".parse::<Coord>(), Ok(Coord::from((8, 0))));
    }

    #[test]
    fn rejects_invalid_coord_strings() {
        assert_eq!("".parse::<Coord>(), Err(ParseCoordError));
        assert_eq!("A0".parse::<Coord>(), Err(ParseCoordError));
        assert_eq!("4C".parse::<Coord>(), Err(ParseCoordError));
        assert_eq!("hello".parse::<Coord>(), Err(ParseCoordError));
        assert_eq!("é4".parse::<Coord>(), Err(ParseCoordError));
    }
}
