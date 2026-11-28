use std::fmt::Write as _;
use std::io::{self, BufRead, Write};

use reversi_rust::{Board, BoardSquare, Coord, Game, GameOutcome, GameState, Piece};

const CLEAR_SCREEN_AND_HOME: &str = "\x1B[2J\x1B[H";
const HEADER: &str = "   | A | B | C | D | E | F | G | H |";
const ROW_DIVIDER: &str = "---+---+---+---+---+---+---+---+---+";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseCoordError;

pub fn parse_coord(s: &str) -> Result<Coord, ParseCoordError> {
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

fn piece_symbol(piece: Piece) -> char {
    match piece {
        Piece::Black => 'B',
        Piece::White => 'W',
    }
}

fn piece_name(piece: Piece) -> &'static str {
    match piece {
        Piece::Black => "Black",
        Piece::White => "White",
    }
}

fn square_symbol(square: BoardSquare) -> char {
    match square {
        BoardSquare::Played(piece) => piece_symbol(piece),
        BoardSquare::Unplayed => ' ',
        BoardSquare::OutOfBounds => '?',
    }
}

pub fn format_board(board: &Board) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "{}", HEADER);
    let _ = writeln!(out, "{}", ROW_DIVIDER);

    for (i, row) in board.rows().enumerate() {
        let _ = write!(out, " {} |", i + 1);
        for square in row {
            let _ = write!(out, " {} |", square_symbol(square));
        }
        let _ = writeln!(out);
        let _ = writeln!(out, "{}", ROW_DIVIDER);
    }

    out
}

pub fn format_status_line(game: &Game) -> String {
    let white_score = game.score().for_player(Piece::White);
    let black_score = game.score().for_player(Piece::Black);

    match game.outcome() {
        Some(GameOutcome::Winner(winner)) => format!(
            "Game Over! {} ({}) wins! | Score: W {} - B {}",
            piece_name(winner),
            piece_symbol(winner),
            white_score,
            black_score
        ),
        Some(GameOutcome::Tie) => format!(
            "Game Over! It's a tie! | Score: W {} - B {}",
            white_score, black_score
        ),
        None => {
            let player = game.current_turn().player;
            format!(
                "Turn: {} ({}) | Score: W {} - B {}",
                piece_name(player),
                piece_symbol(player),
                white_score,
                black_score
            )
        }
    }
}

fn render<W: Write>(out: &mut W, game: &Game, status_message: Option<&str>) -> io::Result<()> {
    write!(
        out,
        "{}{}{}\n",
        CLEAR_SCREEN_AND_HOME,
        format_board(game.board()),
        format_status_line(game)
    )?;

    if game.state() != GameState::GameOver {
        match status_message {
            Some(msg) => writeln!(out, "{}", msg)?,
            None => writeln!(out)?,
        }
        write!(out, "Enter move (e.g. C4) or 'q' to quit: ")?;
    }

    out.flush()
}

pub fn run() -> io::Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    run_with_io(stdin.lock(), stdout.lock())
}

pub fn run_with_io<R: BufRead, W: Write>(mut input: R, mut output: W) -> io::Result<()> {
    let mut game = Game::new();
    let mut status_message: Option<String> = None;
    let mut line = String::new();

    loop {
        render(&mut output, &game, status_message.as_deref())?;

        if game.state() == GameState::GameOver {
            break;
        }

        line.clear();
        if input.read_line(&mut line)? == 0 {
            break; // EOF
        }

        let trimmed = line.trim();
        if trimmed.eq_ignore_ascii_case("q") || trimmed.eq_ignore_ascii_case("quit") {
            break;
        }

        match parse_coord(trimmed) {
            Ok(coord) => match game.try_play(coord) {
                Ok(()) => {
                    if game.state() == GameState::PlayedAndPassed {
                        let active = game.current_turn().player;
                        status_message = Some(format!(
                            "{} has no valid moves — {} plays again!",
                            piece_name(active.opponent()),
                            piece_name(active)
                        ));
                    } else {
                        status_message = None;
                    }
                }
                Err(err) => {
                    status_message = Some(format!(
                        "{} ({}). Please try again.",
                        err,
                        trimmed.to_ascii_uppercase()
                    ));
                }
            },
            Err(_) => {
                status_message = Some(format!(
                    "Invalid input '{}'. Enter a square like C4 (A1-H8), or 'q' to quit.",
                    trimmed
                ));
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    #[test]
    fn parses_valid_algebraic_coords() {
        assert_eq!(parse_coord("A1"), Ok(Coord::from((0, 0))));
        assert_eq!(parse_coord("c4"), Ok(Coord::from((3, 2))));
        assert_eq!(parse_coord("  H8 \n"), Ok(Coord::from((7, 7))));
        assert_eq!(parse_coord("D 3"), Ok(Coord::from((2, 3))));
    }

    #[test]
    fn parses_out_of_bounds_algebraic_coords_for_game_validation() {
        assert_eq!(parse_coord("I1"), Ok(Coord::from((0, 8))));
        assert_eq!(parse_coord("A9"), Ok(Coord::from((8, 0))));
    }

    #[test]
    fn rejects_invalid_coord_strings() {
        assert_eq!(parse_coord(""), Err(ParseCoordError));
        assert_eq!(parse_coord("A0"), Err(ParseCoordError));
        assert_eq!(parse_coord("4C"), Err(ParseCoordError));
        assert_eq!(parse_coord("hello"), Err(ParseCoordError));
        assert_eq!(parse_coord("é4"), Err(ParseCoordError));
    }

    #[test]
    fn formats_status_line_for_turns_and_scores() {
        let mut game = Game::new();
        assert_eq!(format_status_line(&game), "Turn: White (W) | Score: W 2 - B 2");

        game.try_play((3, 2).into()).unwrap();
        assert_eq!(format_status_line(&game), "Turn: Black (B) | Score: W 4 - B 1");
    }

    #[test]
    fn play_loop_redraws_in_place_handles_invalid_moves_and_alternates_turns() {
        let input = Cursor::new("A1\nC4\nC5\nq\n");
        let mut output = Vec::new();

        run_with_io(input, &mut output).unwrap();

        let rendered = String::from_utf8(output).unwrap();
        let frames: Vec<&str> = rendered.split(CLEAR_SCREEN_AND_HOME).skip(1).collect();

        assert_eq!(frames.len(), 4);
        assert!(frames[0].contains("Turn: White (W) | Score: W 2 - B 2"));
        assert!(frames[1].contains("Invalid move (A1). Please try again."));
        assert!(frames[1].contains("Turn: White (W) | Score: W 2 - B 2"));
        assert!(frames[2].contains("Turn: Black (B) | Score: W 4 - B 1"));
        assert!(frames[3].contains("Turn: White (W) | Score: W 3 - B 3"));
    }
}
