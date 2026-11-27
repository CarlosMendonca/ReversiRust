pub mod reversi;

use std::io::{self, Write};

use reversi::coord::Coord;
use reversi::game::{Game, GameState};

const CLEAR_SCREEN_AND_HOME: &str = "\x1B[2J\x1B[H";

fn render(game: &Game, status_message: Option<&str>) {
    print!("{}{}", CLEAR_SCREEN_AND_HOME, game);

    if game.state() != GameState::GameOver {
        match status_message {
            Some(msg) => println!("{}", msg),
            None => println!(),
        }
        print!("Enter move (e.g. C4) or 'q' to quit: ");
    }

    let _ = io::stdout().flush();
}

fn main() {
    let mut game = Game::new();
    let mut status_message: Option<String> = None;
    let stdin = io::stdin();
    let mut input = String::new();

    loop {
        render(&game, status_message.as_deref());

        if game.state() == GameState::GameOver {
            break;
        }

        input.clear();
        match stdin.read_line(&mut input) {
            Ok(0) => break, // EOF
            Ok(_) => {}
            Err(err) => {
                eprintln!("\nError reading input: {}", err);
                break;
            }
        }

        let trimmed = input.trim();
        if trimmed.eq_ignore_ascii_case("q") || trimmed.eq_ignore_ascii_case("quit") {
            break;
        }

        match trimmed.parse::<Coord>() {
            Ok(coord) => match game.try_play(coord) {
                Ok(()) => {
                    if game.state() == GameState::PlayedAndPassed {
                        let active = game.current_turn().player;
                        status_message = Some(format!(
                            "{} has no valid moves — {} plays again!",
                            active.opponent().name(),
                            active.name()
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
}
