use std::fmt::Write as _;
use std::io::{self, BufRead, Write};

use reversi_core::{Board, BoardSquare, Coord, Game, GameOutcome, GameState, Piece};

const CLEAR_SCREEN_AND_HOME: &str = "\x1B[2J\x1B[H";
const RESET: &str = "\x1B[0m";
const FG_GRID: &str = "\x1B[2m";       // Subtle dim grid lines
const FG_WHITE: &str = "\x1B[97m";     // Crisp white hollow disc
const FG_BLACK: &str = "\x1B[36m";     // Subtle cyan filled disc
const FG_LEGAL_MOVE: &str = "\x1B[33m"; // Subtle amber legal-move dot
const FG_LAST_MOVE: &str = "\x1B[33m";  // Subtle amber brackets for last move

const WHITE_DISC: char = '○';
const BLACK_DISC: char = '●';
const LEGAL_MOVE_SYMBOL: char = '·';

const COL_HEADER: &str = "    A   B   C   D   E   F   G   H";
const TOP_BORDER: &str = "┌───┬───┬───┬───┬───┬───┬───┬───┐";
const MID_BORDER: &str = "├───┼───┼───┼───┼───┼───┼───┼───┤";
const BOT_BORDER: &str = "└───┴───┴───┴───┴───┴───┴───┴───┘";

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

pub fn format_coord(coord: Coord) -> String {
    format!("{}{}", (b'A' + coord.col as u8) as char, coord.row + 1)
}

fn piece_symbol(piece: Piece) -> char {
    match piece {
        Piece::Black => BLACK_DISC,
        Piece::White => WHITE_DISC,
    }
}

fn piece_fg(piece: Piece) -> &'static str {
    match piece {
        Piece::Black => FG_BLACK,
        Piece::White => FG_WHITE,
    }
}

fn piece_badge(piece: Piece) -> String {
    format!("{}{}{}", piece_fg(piece), piece_symbol(piece), RESET)
}

fn piece_name(piece: Piece) -> &'static str {
    match piece {
        Piece::Black => "Black",
        Piece::White => "White",
    }
}

fn format_cell(square: BoardSquare, is_legal_move: bool, is_last_move: bool) -> String {
    match square {
        BoardSquare::Played(piece) if is_last_move => format!(
            "{}[{}{}{}]{}",
            FG_LAST_MOVE,
            piece_fg(piece),
            piece_symbol(piece),
            FG_LAST_MOVE,
            RESET
        ),
        BoardSquare::Played(piece) => {
            format!(" {}{}{} ", piece_fg(piece), piece_symbol(piece), RESET)
        }
        BoardSquare::Unplayed if is_legal_move => {
            format!(" {}{}{} ", FG_LEGAL_MOVE, LEGAL_MOVE_SYMBOL, RESET)
        }
        BoardSquare::Unplayed => "   ".to_string(),
        BoardSquare::OutOfBounds => " ? ".to_string(),
    }
}

pub fn format_board(board: &Board, legal_moves: &[Coord], last_move: Option<Coord>) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "{}", COL_HEADER);
    let _ = writeln!(out, "  {}{}{}", FG_GRID, TOP_BORDER, RESET);

    let last_row = board.size().saturating_sub(1);
    for (row_idx, row) in board.rows().enumerate() {
        let _ = write!(out, "{} {}│{}", row_idx + 1, FG_GRID, RESET);
        for (col_idx, square) in row.enumerate() {
            let coord = Coord {
                row: row_idx,
                col: col_idx,
            };
            let is_legal = legal_moves.contains(&coord);
            let is_last = last_move == Some(coord);
            let _ = write!(
                out,
                "{}{}│{}",
                format_cell(square, is_legal, is_last),
                FG_GRID,
                RESET
            );
        }
        let _ = writeln!(out);

        let border = if row_idx == last_row {
            BOT_BORDER
        } else {
            MID_BORDER
        };
        let _ = writeln!(out, "  {}{}{}", FG_GRID, border, RESET);
    }

    out
}

pub fn format_status_line(game: &Game) -> String {
    let white_score = game.score().for_player(Piece::White);
    let black_score = game.score().for_player(Piece::Black);
    let white_badge = piece_badge(Piece::White);
    let black_badge = piece_badge(Piece::Black);

    match game.outcome() {
        Some(GameOutcome::Winner(winner)) => format!(
            "Game Over! {} {} wins! | Score: {} {} - {} {}",
            piece_badge(winner),
            piece_name(winner),
            white_badge,
            white_score,
            black_badge,
            black_score
        ),
        Some(GameOutcome::Tie) => format!(
            "Game Over! It's a tie! | Score: {} {} - {} {}",
            white_badge, white_score, black_badge, black_score
        ),
        None => {
            let player = game.current_turn().player;
            format!(
                "Turn: {} {} | Score: {} {} - {} {}",
                piece_badge(player),
                piece_name(player),
                white_badge,
                white_score,
                black_badge,
                black_score
            )
        }
    }
}

fn render<W: Write>(
    out: &mut W,
    game: &Game,
    last_move: Option<Coord>,
    status_message: Option<&str>,
) -> io::Result<()> {
    let legal_moves: Vec<Coord> = if game.state() == GameState::GameOver {
        Vec::new()
    } else {
        game.current_turn()
            .valid_moves
            .iter()
            .map(|mv| *mv.coord())
            .collect()
    };

    let last_move_suffix = match last_move {
        Some(coord) => format!(" | Last: {}", format_coord(coord)),
        None => String::new(),
    };

    write!(
        out,
        "{}{}{}{}\n",
        CLEAR_SCREEN_AND_HOME,
        format_board(game.board(), &legal_moves, last_move),
        format_status_line(game),
        last_move_suffix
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
    let mut last_move: Option<Coord> = None;
    let mut status_message: Option<String> = None;
    let mut line = String::new();

    loop {
        render(&mut output, &game, last_move, status_message.as_deref())?;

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
                    last_move = Some(coord);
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
    fn formats_coords_back_to_algebraic() {
        assert_eq!(format_coord(Coord::from((0, 0))), "A1");
        assert_eq!(format_coord(Coord::from((3, 2))), "C4");
        assert_eq!(format_coord(Coord::from((7, 7))), "H8");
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
    fn formats_board_with_hollow_and_filled_discs_legal_moves_and_last_move_brackets() {
        let mut game = Game::new();
        let initial_moves: Vec<Coord> = game
            .current_turn()
            .valid_moves
            .iter()
            .map(|mv| *mv.coord())
            .collect();

        let board_initial = format_board(game.board(), &initial_moves, None);
        assert_eq!(board_initial.matches(WHITE_DISC).count(), 2);
        assert_eq!(board_initial.matches(BLACK_DISC).count(), 2);
        assert_eq!(board_initial.matches(LEGAL_MOVE_SYMBOL).count(), 4);
        assert!(!board_initial.contains(']'));

        // Play C4 (3, 2) as White and verify bracket highlight + 3 legal moves for Black.
        game.try_play((3, 2).into()).unwrap();
        let next_moves: Vec<Coord> = game
            .current_turn()
            .valid_moves
            .iter()
            .map(|mv| *mv.coord())
            .collect();
        let board_after = format_board(game.board(), &next_moves, Some((3, 2).into()));

        assert_eq!(board_after.matches(WHITE_DISC).count(), 4);
        assert_eq!(board_after.matches(BLACK_DISC).count(), 1);
        assert_eq!(board_after.matches(LEGAL_MOVE_SYMBOL).count(), 3);
        assert_eq!(
            board_after
                .matches(&format!(
                    "{}[{}{}{}]{}",
                    FG_LAST_MOVE, FG_WHITE, WHITE_DISC, FG_LAST_MOVE, RESET
                ))
                .count(),
            1
        );
    }

    #[test]
    fn formats_status_line_for_turns_and_scores() {
        let mut game = Game::new();
        let wb = piece_badge(Piece::White);
        let bb = piece_badge(Piece::Black);

        assert_eq!(
            format_status_line(&game),
            format!("Turn: {} White | Score: {} 2 - {} 2", wb, wb, bb)
        );

        game.try_play((3, 2).into()).unwrap();
        assert_eq!(
            format_status_line(&game),
            format!("Turn: {} Black | Score: {} 4 - {} 1", bb, wb, bb)
        );
    }

    #[test]
    fn play_loop_redraws_in_place_handles_invalid_moves_and_alternates_turns() {
        let input = Cursor::new("A1\nC4\nC5\nq\n");
        let mut output = Vec::new();

        run_with_io(input, &mut output).unwrap();

        let rendered = String::from_utf8(output).unwrap();
        let frames: Vec<&str> = rendered.split(CLEAR_SCREEN_AND_HOME).skip(1).collect();
        let wb = piece_badge(Piece::White);
        let bb = piece_badge(Piece::Black);

        assert_eq!(frames.len(), 4);
        assert!(frames[0].contains(&format!("Turn: {} White | Score: {} 2 - {} 2", wb, wb, bb)));
        assert_eq!(frames[0].matches(LEGAL_MOVE_SYMBOL).count(), 4);
        assert!(!frames[0].contains(']'));

        assert!(frames[1].contains("Invalid move (A1). Please try again."));
        assert!(frames[1].contains(&format!("Turn: {} White | Score: {} 2 - {} 2", wb, wb, bb)));
        assert!(!frames[1].contains(']'));

        assert!(frames[2].contains(&format!(
            "Turn: {} Black | Score: {} 4 - {} 1 | Last: C4",
            bb, wb, bb
        )));
        assert!(frames[2].contains(']'));
        assert_eq!(frames[2].matches(LEGAL_MOVE_SYMBOL).count(), 3);

        assert!(frames[3].contains(&format!(
            "Turn: {} White | Score: {} 3 - {} 3 | Last: C5",
            wb, wb, bb
        )));
        assert!(frames[3].contains(']'));
    }
}
