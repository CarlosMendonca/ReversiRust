use std::fmt::Write as _;
use std::io::{self, BufRead, Write};

use reversi_ai::{AiKind, AiPlayer};
use reversi_core::{Board, BoardSquare, Coord, Game, GameMode, GameOutcome, GamePhase, Piece, TurnType};

const CLEAR_SCREEN_AND_HOME: &str = "\x1B[2J\x1B[H";
const RESET: &str = "\x1B[0m";
const FG_GRID: &str = "\x1B[2m";        // Subtle dim grid lines
const FG_WHITE: &str = "\x1B[97m";      // Crisp white hollow disc
const FG_BLACK: &str = "\x1B[36m";      // Subtle cyan filled disc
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerSpec {
    Human,
    Ai(AiKind),
}

impl Default for PlayerSpec {
    fn default() -> Self {
        PlayerSpec::Human
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CliConfig {
    pub mode: GameMode,
    pub white: PlayerSpec,
    pub black: PlayerSpec,
}

enum PlayerController {
    Human,
    Ai(Box<dyn AiPlayer>),
}

impl PlayerController {
    fn from_spec(spec: PlayerSpec) -> Self {
        match spec {
            PlayerSpec::Human => PlayerController::Human,
            PlayerSpec::Ai(kind) => PlayerController::Ai(kind.build()),
        }
    }

    fn is_ai(&self) -> bool {
        matches!(self, PlayerController::Ai(_))
    }

    fn label(&self) -> &str {
        match self {
            PlayerController::Human => "Human",
            PlayerController::Ai(ai) => ai.name(),
        }
    }
}

struct Controllers {
    white: PlayerController,
    black: PlayerController,
}

impl Controllers {
    fn from_config(config: CliConfig) -> Self {
        Self {
            white: PlayerController::from_spec(config.white),
            black: PlayerController::from_spec(config.black),
        }
    }

    fn get(&self, piece: Piece) -> &PlayerController {
        match piece {
            Piece::White => &self.white,
            Piece::Black => &self.black,
        }
    }

    fn get_mut(&mut self, piece: Piece) -> &mut PlayerController {
        match piece {
            Piece::White => &mut self.white,
            Piece::Black => &mut self.black,
        }
    }

    fn set(&mut self, piece: Piece, controller: PlayerController) {
        match piece {
            Piece::White => self.white = controller,
            Piece::Black => self.black = controller,
        }
    }

    fn both_ai(&self) -> bool {
        self.white.is_ai() && self.black.is_ai()
    }
}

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
    let black_score = game.score().for_player(Piece::Black);
    let white_score = game.score().for_player(Piece::White);
    let black_badge = piece_badge(Piece::Black);
    let white_badge = piece_badge(Piece::White);

    match game.phase() {
        GamePhase::GameOver(GameOutcome::Winner(winner)) => format!(
            "Game Over! {} {} wins! | Score: {} {} - {} {}",
            piece_badge(winner),
            piece_name(winner),
            black_badge,
            black_score,
            white_badge,
            white_score
        ),
        GamePhase::GameOver(GameOutcome::Tie) => format!(
            "Game Over! It's a tie! | Score: {} {} - {} {}",
            black_badge, black_score, white_badge, white_score
        ),
        GamePhase::OpeningSetup { placed } => {
            let player = game.current_turn().player;
            format!(
                "Setup ({}/4): {} {} | Score: {} {} - {} {}",
                placed + 1,
                piece_badge(player),
                piece_name(player),
                black_badge,
                black_score,
                white_badge,
                white_score
            )
        }
        GamePhase::Playing(_) => {
            let player = game.current_turn().player;
            format!(
                "Turn: {} {} | Score: {} {} - {} {}",
                piece_badge(player),
                piece_name(player),
                black_badge,
                black_score,
                white_badge,
                white_score
            )
        }
    }
}

fn format_info_line(mode: GameMode, controllers: &Controllers) -> String {
    format!(
        "Mode: {} | Players: B={} | W={}",
        mode.name(),
        controllers.black.label(),
        controllers.white.label()
    )
}

fn available_ai_ids() -> String {
    AiKind::ALL
        .iter()
        .map(|k| k.id())
        .collect::<Vec<_>>()
        .join("|")
}

fn format_ai_catalog() -> String {
    let mut out = String::from("Available AIs:");
    for &kind in AiKind::ALL {
        let _ = write!(
            out,
            "\n  {} - {}: {}",
            kind.id(),
            kind.name(),
            kind.description()
        );
    }
    let _ = write!(
        out,
        "\nUsage: ai <w|b|both> <human|{}>",
        available_ai_ids()
    );
    out
}

fn format_help_message() -> String {
    format!(
        "Commands: <A1-H8> play move | ai (list AIs) | ai <w|b|both> <human|{}> | hint [ai] | new [ollehto|reversi] | q (quit)",
        available_ai_ids()
    )
}

fn render<W: Write>(
    out: &mut W,
    game: &Game,
    controllers: &Controllers,
    last_move: Option<Coord>,
    status_message: Option<&str>,
) -> io::Result<()> {
    let legal_moves: Vec<Coord> = if game.is_game_over() {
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
        "{}{}{}{}\n{}\n",
        CLEAR_SCREEN_AND_HOME,
        format_board(game.board(), &legal_moves, last_move),
        format_status_line(game),
        last_move_suffix,
        format_info_line(game.mode(), controllers),
    )?;

    if game.is_game_over() {
        if let Some(msg) = status_message {
            writeln!(out, "{}", msg)?;
        }
    } else {
        match status_message {
            Some(msg) => writeln!(out, "{}", msg)?,
            None => writeln!(out)?,
        }

        if controllers.both_ai() {
            let active = game.current_turn().player;
            let ai_label = controllers.get(active).label();
            write!(
                out,
                "AI turn ({} - {}). Enter to step, 'run' to finish, 'ai ...' to change, or 'q' to quit: ",
                piece_name(active),
                ai_label
            )?;
        } else {
            let hint_example = match game.phase() {
                GamePhase::OpeningSetup { .. } => "D4",
                _ => "C4",
            };
            write!(
                out,
                "Enter move (e.g. {}), 'ai', 'hint', 'new [ollehto|reversi]', or 'q' to quit: ",
                hint_example
            )?;
        }
    }

    out.flush()
}

fn play_single_ai_turn(
    game: &mut Game,
    controllers: &mut Controllers,
    last_move: &mut Option<Coord>,
) -> Option<String> {
    if game.is_game_over() {
        return None;
    }

    let player = game.current_turn().player;
    let (ai_id, chosen) = match controllers.get_mut(player) {
        PlayerController::Ai(ai) => (ai.id(), ai.choose_move(game)?),
        PlayerController::Human => return None,
    };

    if game.try_play(chosen).is_err() {
        return Some(format!(
            "{} ({}) produced an invalid move ({}).",
            piece_name(player),
            ai_id,
            format_coord(chosen)
        ));
    }

    *last_move = Some(chosen);
    let coord_str = format_coord(chosen);
    if game.phase() == GamePhase::Playing(TurnType::AfterPass) {
        Some(format!(
            "{} ({}) played {} ({} passed).",
            piece_name(player),
            ai_id,
            coord_str,
            piece_name(player.opponent())
        ))
    } else {
        Some(format!(
            "{} ({}) played {}.",
            piece_name(player),
            ai_id,
            coord_str
        ))
    }
}

fn parse_target_spec(arg: &str) -> Result<PlayerSpec, String> {
    if arg.eq_ignore_ascii_case("human")
        || arg.eq_ignore_ascii_case("h")
        || arg.eq_ignore_ascii_case("off")
        || arg.eq_ignore_ascii_case("none")
    {
        return Ok(PlayerSpec::Human);
    }

    AiKind::from_id(arg).map(PlayerSpec::Ai).ok_or_else(|| {
        format!(
            "Unknown AI '{}'. Use 'human' or one of: {}",
            arg,
            available_ai_ids()
        )
    })
}

fn handle_ai_command(args: &[&str], controllers: &mut Controllers) -> String {
    if args.is_empty() {
        return format_ai_catalog();
    }

    if args.len() != 2 {
        return format!(
            "Usage: ai <w|b|both> <human|{}> (or 'ai' to list available AIs)",
            available_ai_ids()
        );
    }

    let side_arg = args[0];
    let target_spec = match parse_target_spec(args[1]) {
        Ok(spec) => spec,
        Err(err) => return err,
    };

    let target_label = match target_spec {
        PlayerSpec::Human => "Human".to_string(),
        PlayerSpec::Ai(kind) => kind.name().to_string(),
    };

    if side_arg.eq_ignore_ascii_case("w") || side_arg.eq_ignore_ascii_case("white") {
        controllers.set(Piece::White, PlayerController::from_spec(target_spec));
        format!("White is now controlled by {}.", target_label)
    } else if side_arg.eq_ignore_ascii_case("b") || side_arg.eq_ignore_ascii_case("black") {
        controllers.set(Piece::Black, PlayerController::from_spec(target_spec));
        format!("Black is now controlled by {}.", target_label)
    } else if side_arg.eq_ignore_ascii_case("both") || side_arg.eq_ignore_ascii_case("all") {
        controllers.set(Piece::White, PlayerController::from_spec(target_spec));
        controllers.set(Piece::Black, PlayerController::from_spec(target_spec));
        format!("Both players are now controlled by {}.", target_label)
    } else {
        format!(
            "Unknown side '{}'. Use 'w', 'b', or 'both'. Usage: ai <w|b|both> <human|{}>",
            side_arg,
            available_ai_ids()
        )
    }
}

fn handle_hint_command(args: &[&str], game: &Game) -> String {
    let kind = match args {
        [] => *AiKind::ALL.last().expect("at least one AI registered"),
        [id] => match AiKind::from_id(id) {
            Some(k) => k,
            None => {
                return format!(
                    "Unknown AI '{}'. Available AIs: {}",
                    id,
                    available_ai_ids()
                )
            }
        },
        _ => return format!("Usage: hint [{}]", available_ai_ids()),
    };

    let mut ai = kind.build();
    match ai.choose_move(game) {
        Some(coord) => format!("Hint ({}): try {}.", ai.id(), format_coord(coord)),
        None => "No valid moves available.".to_string(),
    }
}

#[allow(dead_code)]
pub fn run() -> io::Result<()> {
    run_with_config(CliConfig::default())
}

pub fn run_with_config(config: CliConfig) -> io::Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    run_with_config_and_io(config, stdin.lock(), stdout.lock())
}

#[allow(dead_code)]
pub fn run_with_io<R: BufRead, W: Write>(input: R, output: W) -> io::Result<()> {
    run_with_config_and_io(CliConfig::default(), input, output)
}

pub fn run_with_config_and_io<R: BufRead, W: Write>(
    config: CliConfig,
    mut input: R,
    mut output: W,
) -> io::Result<()> {
    let mut game = Game::with_mode(config.mode);
    let mut controllers = Controllers::from_config(config);
    let mut last_move: Option<Coord> = None;
    let mut status_message: Option<String> = None;
    let mut auto_run_ai_vs_ai = false;
    let mut line = String::new();

    loop {
        if !game.is_game_over() {
            let should_auto_play = controllers.get(game.current_turn().player).is_ai()
                && (!controllers.both_ai() || auto_run_ai_vs_ai);

            if should_auto_play {
                let mut notes: Vec<String> = Vec::new();
                while !game.is_game_over()
                    && controllers.get(game.current_turn().player).is_ai()
                    && (!controllers.both_ai() || auto_run_ai_vs_ai)
                {
                    if let Some(note) =
                        play_single_ai_turn(&mut game, &mut controllers, &mut last_move)
                    {
                        notes.push(note);
                    } else {
                        break;
                    }
                }
                if !notes.is_empty() {
                    status_message = Some(notes.join(" "));
                }
            }
        }

        render(
            &mut output,
            &game,
            &controllers,
            last_move,
            status_message.as_deref(),
        )?;

        if game.is_game_over() {
            break;
        }

        line.clear();
        if input.read_line(&mut line)? == 0 {
            break; // EOF
        }

        let trimmed = line.trim();

        if controllers.both_ai() && trimmed.is_empty() {
            status_message = play_single_ai_turn(&mut game, &mut controllers, &mut last_move);
            continue;
        }

        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        if let Some((&cmd, args)) = parts.split_first() {
            if cmd.eq_ignore_ascii_case("q") || cmd.eq_ignore_ascii_case("quit") {
                break;
            }
            if controllers.both_ai() && cmd.eq_ignore_ascii_case("run") && args.is_empty() {
                auto_run_ai_vs_ai = true;
                continue;
            }
            if cmd.eq_ignore_ascii_case("mode") {
                status_message = Some(
                    "Game mode cannot be changed mid-game. Start a new game with 'new ollehto' or 'new reversi'."
                        .to_string(),
                );
                continue;
            }
            if cmd.eq_ignore_ascii_case("new") || cmd.eq_ignore_ascii_case("restart") {
                match args {
                    [] => {
                        let mode = game.mode();
                        game = Game::with_mode(mode);
                        last_move = None;
                        auto_run_ai_vs_ai = false;
                        status_message = Some(format!("Started a new {} game.", mode.name()));
                    }
                    [mode_str] => match GameMode::from_id(mode_str) {
                        Some(mode) => {
                            game = Game::with_mode(mode);
                            last_move = None;
                            auto_run_ai_vs_ai = false;
                            status_message = Some(format!("Started a new {} game.", mode.name()));
                        }
                        None => {
                            status_message = Some(format!(
                                "Unknown mode '{}'. Use 'new ollehto' or 'new reversi'.",
                                mode_str
                            ));
                        }
                    },
                    _ => {
                        status_message =
                            Some("Usage: new [ollehto|reversi]".to_string());
                    }
                }
                continue;
            }
            if (cmd.eq_ignore_ascii_case("help") || cmd == "?") && args.is_empty() {
                status_message = Some(format_help_message());
                continue;
            }
            if cmd.eq_ignore_ascii_case("ai") {
                let msg = handle_ai_command(args, &mut controllers);
                if !controllers.both_ai() {
                    auto_run_ai_vs_ai = false;
                }
                status_message = Some(msg);
                continue;
            }
            if cmd.eq_ignore_ascii_case("hint") {
                status_message = Some(handle_hint_command(args, &game));
                continue;
            }
        }

        if controllers.both_ai() {
            status_message = Some(format!(
                "Invalid command '{}'. Press Enter to step, 'run' to finish, 'ai <w|b|both> <human|{}>', or 'q' to quit.",
                trimmed,
                available_ai_ids()
            ));
            continue;
        }

        match parse_coord(trimmed) {
            Ok(coord) => match game.try_play(coord) {
                Ok(()) => {
                    last_move = Some(coord);
                    if game.phase() == GamePhase::Playing(TurnType::AfterPass) {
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
                    "Invalid input '{}'. Enter a square like C4 (A1-H8), 'ai', 'help', or 'q' to quit.",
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

        // Play C4 (3, 2) as Black and verify bracket highlight + 3 legal moves for White.
        game.try_play((3, 2).into()).unwrap();
        let next_moves: Vec<Coord> = game
            .current_turn()
            .valid_moves
            .iter()
            .map(|mv| *mv.coord())
            .collect();
        let board_after = format_board(game.board(), &next_moves, Some((3, 2).into()));

        assert_eq!(board_after.matches(BLACK_DISC).count(), 4);
        assert_eq!(board_after.matches(WHITE_DISC).count(), 1);
        assert_eq!(board_after.matches(LEGAL_MOVE_SYMBOL).count(), 3);
        assert_eq!(
            board_after
                .matches(&format!(
                    "{}[{}{}{}]{}",
                    FG_LAST_MOVE, FG_BLACK, BLACK_DISC, FG_LAST_MOVE, RESET
                ))
                .count(),
            1
        );
    }

    #[test]
    fn formats_status_line_for_turns_and_scores() {
        let mut game = Game::new();
        let bb = piece_badge(Piece::Black);
        let wb = piece_badge(Piece::White);

        assert_eq!(
            format_status_line(&game),
            format!("Turn: {} Black | Score: {} 2 - {} 2", bb, bb, wb)
        );

        game.try_play((3, 2).into()).unwrap();
        assert_eq!(
            format_status_line(&game),
            format!("Turn: {} White | Score: {} 4 - {} 1", wb, bb, wb)
        );
    }

    #[test]
    fn play_loop_redraws_in_place_handles_invalid_moves_and_alternates_turns() {
        let input = Cursor::new("A1\nC4\nC5\nq\n");
        let mut output = Vec::new();

        run_with_io(input, &mut output).unwrap();

        let rendered = String::from_utf8(output).unwrap();
        let frames: Vec<&str> = rendered.split(CLEAR_SCREEN_AND_HOME).skip(1).collect();
        let bb = piece_badge(Piece::Black);
        let wb = piece_badge(Piece::White);

        assert_eq!(frames.len(), 4);
        assert!(frames[0].contains(&format!("Turn: {} Black | Score: {} 2 - {} 2", bb, bb, wb)));
        assert!(frames[0].contains("Mode: Ollehto | Players: B=Human | W=Human"));
        assert_eq!(frames[0].matches(LEGAL_MOVE_SYMBOL).count(), 4);
        assert!(!frames[0].contains("Last:"));

        assert!(frames[1].contains("Invalid move (A1). Please try again."));
        assert!(frames[1].contains(&format!("Turn: {} Black | Score: {} 2 - {} 2", bb, bb, wb)));
        assert!(!frames[1].contains("Last:"));

        assert!(frames[2].contains(&format!(
            "Turn: {} White | Score: {} 4 - {} 1 | Last: C4",
            wb, bb, wb
        )));
        assert!(frames[2].contains(&format!("{}[{}{}{}]", FG_LAST_MOVE, FG_BLACK, BLACK_DISC, FG_LAST_MOVE)));
        assert_eq!(frames[2].matches(LEGAL_MOVE_SYMBOL).count(), 3);

        assert!(frames[3].contains(&format!(
            "Turn: {} Black | Score: {} 3 - {} 3 | Last: C5",
            bb, bb, wb
        )));
        assert!(frames[3].contains(&format!("{}[{}{}{}]", FG_LAST_MOVE, FG_WHITE, WHITE_DISC, FG_LAST_MOVE)));
    }

    #[test]
    fn can_enable_and_disable_ai_mid_game() {
        // Start hot-seat Ollehto (Black moves first).
        // Switch White to v0, Black plays C4, White (v0) replies, switch White back to human.
        let input = Cursor::new("ai w v0\nC4\nai w human\nq\n");
        let mut output = Vec::new();

        run_with_io(input, &mut output).unwrap();

        let rendered = String::from_utf8(output).unwrap();
        let frames: Vec<&str> = rendered.split(CLEAR_SCREEN_AND_HOME).skip(1).collect();
        let bb = piece_badge(Piece::Black);
        let wb = piece_badge(Piece::White);

        assert_eq!(frames.len(), 4);
        assert!(frames[0].contains("Players: B=Human | W=Human"));
        assert!(frames[1].contains("Players: B=Human | W=v0 (Pothelo Heuristic)"));
        assert!(frames[1].contains(&format!("Turn: {} Black", bb)));
        assert!(frames[2].contains("White (v0) played"));
        assert!(frames[2].contains(&format!(
            "Turn: {} Black | Score: {} 3 - {} 3 | Last: ",
            bb, bb, wb
        )));
        assert!(frames[2].contains(']'));
        assert!(frames[3].contains("Players: B=Human | W=Human"));
    }

    #[test]
    fn assigning_ai_to_active_player_immediately_plays_its_turn() {
        let input = Cursor::new("ai b v0\nq\n");
        let mut output = Vec::new();

        run_with_io(input, &mut output).unwrap();

        let rendered = String::from_utf8(output).unwrap();
        let frames: Vec<&str> = rendered.split(CLEAR_SCREEN_AND_HOME).skip(1).collect();
        let bb = piece_badge(Piece::Black);
        let wb = piece_badge(Piece::White);

        assert_eq!(frames.len(), 2);
        assert!(frames[0].contains(&format!("Turn: {} Black | Score: {} 2 - {} 2", bb, bb, wb)));
        assert!(frames[1].contains("Players: B=v0 (Pothelo Heuristic) | W=Human"));
        assert!(frames[1].contains("Black (v0) played"));
        assert!(frames[1].contains(&format!(
            "Turn: {} White | Score: {} 4 - {} 1 | Last: ",
            wb, bb, wb
        )));
        assert!(frames[1].contains(']'));
    }

    #[test]
    fn ai_vs_ai_can_step_and_run_to_game_over() {
        let config = CliConfig {
            mode: GameMode::Ollehto,
            white: PlayerSpec::Ai(AiKind::V0Heuristic),
            black: PlayerSpec::Ai(AiKind::V0Heuristic),
        };
        let input = Cursor::new("\nrun\n");
        let mut output = Vec::new();

        run_with_config_and_io(config, input, &mut output).unwrap();

        let rendered = String::from_utf8(output).unwrap();
        let frames: Vec<&str> = rendered.split(CLEAR_SCREEN_AND_HOME).skip(1).collect();
        let bb = piece_badge(Piece::Black);
        let wb = piece_badge(Piece::White);

        assert_eq!(frames.len(), 3);
        assert!(frames[0].contains(&format!("Turn: {} Black | Score: {} 2 - {} 2", bb, bb, wb)));
        assert!(frames[1].contains("Black (v0) played"));
        assert!(frames[1].contains(&format!(
            "Turn: {} White | Score: {} 4 - {} 1 | Last: ",
            wb, bb, wb
        )));
        assert!(frames[2].contains("Game Over!"));
    }

    #[test]
    fn lists_ais_and_provides_hint() {
        let input = Cursor::new("ai\nhint\nai b random\nq\n");
        let mut output = Vec::new();

        run_with_io(input, &mut output).unwrap();

        let rendered = String::from_utf8(output).unwrap();
        let frames: Vec<&str> = rendered.split(CLEAR_SCREEN_AND_HOME).skip(1).collect();

        assert_eq!(frames.len(), 4);
        assert!(frames[1].contains("Available AIs:"));
        assert!(frames[1].contains("random - Random"));
        assert!(frames[1].contains("v0 - v0 (Pothelo Heuristic)"));
        assert!(frames[2].contains("Hint (v3): try "));
        assert!(frames[3].contains("Players: B=Random | W=Human"));
    }

    #[test]
    fn game_mode_cannot_be_changed_mid_game_and_reversi_mode_works() {
        // 1. In Ollehto, try 'mode reversi' -> rejected without resetting game.
        // 2. Start a fresh Reversi game via 'new reversi' -> empty board, 0-0 score.
        // 3. Play parallel opening D4, E4, D5, E5, then capture at F4!
        let input = Cursor::new("C4\nmode reversi\nnew reversi\nD4\nE4\nD5\nE5\nF4\nq\n");
        let mut output = Vec::new();

        run_with_io(input, &mut output).unwrap();

        let rendered = String::from_utf8(output).unwrap();
        let frames: Vec<&str> = rendered.split(CLEAR_SCREEN_AND_HOME).skip(1).collect();
        let bb = piece_badge(Piece::Black);
        let wb = piece_badge(Piece::White);

        // Frame 2: after 'mode reversi' -> rejected, still Ollehto at 4-1!
        assert!(frames[2].contains("Game mode cannot be changed mid-game."));
        assert!(frames[2].contains("Mode: Ollehto"));
        assert!(frames[2].contains(&format!("Score: {} 4 - {} 1", bb, wb)));

        // Frame 3: after 'new reversi' -> Mode: Reversi, Setup (1/4), 0-0 score!
        assert!(frames[3].contains("Mode: Reversi"));
        assert!(frames[3].contains(&format!("Setup (1/4): {} Black | Score: {} 0 - {} 0", bb, bb, wb)));

        // Frame 8: after parallel D4, E4, D5, E5 and Black's capture F4 -> 4-1!
        assert!(frames[8].contains("Mode: Reversi"));
        assert!(frames[8].contains(&format!(
            "Turn: {} White | Score: {} 4 - {} 1 | Last: F4",
            wb, bb, wb
        )));
    }
}
