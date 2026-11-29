mod console;

use std::env;

use console::{CliConfig, PlayerSpec};
use reversi_ai::AiKind;
use reversi_core::GameMode;

fn parse_player_spec(value: &str) -> Result<PlayerSpec, String> {
    if value.eq_ignore_ascii_case("human") || value.eq_ignore_ascii_case("h") {
        return Ok(PlayerSpec::Human);
    }
    AiKind::from_id(value)
        .map(PlayerSpec::Ai)
        .ok_or_else(|| {
            let ids: Vec<&str> = AiKind::ALL.iter().map(|k| k.id()).collect();
            format!(
                "Unknown player '{}'. Use 'human' or one of: {}",
                value,
                ids.join(", ")
            )
        })
}

fn parse_mode(value: &str) -> Result<GameMode, String> {
    GameMode::from_id(value)
        .ok_or_else(|| format!("Unknown mode '{}'. Use 'ollehto' or 'reversi'.", value))
}

fn print_usage() {
    println!("Reversi / Ollehto CLI");
    println!();
    println!("Usage: reversi-cli [OPTIONS]");
    println!();
    println!("Options:");
    println!("  -m, --mode <ollehto|reversi>  Game mode (default: ollehto; immutable mid-game)");
    println!("  -b, --black <human|AI_ID>     Controller for Black (default: human; moves first)");
    println!("  -w, --white <human|AI_ID>     Controller for White (default: human)");
    println!("      --list-ais                List available AI modules and exit");
    println!("  -h, --help                    Show this help message and exit");
    println!();
    println!("During gameplay, you can switch AI controllers at any time with:");
    println!("  ai <w|b|both> <human|AI_ID>");
    println!("To switch game mode, start a new game with:");
    println!("  new <ollehto|reversi>");
}

fn print_ais() {
    println!("Available AI modules:");
    for &kind in AiKind::ALL {
        println!("  {:6} {} - {}", kind.id(), kind.name(), kind.description());
    }
}

fn parse_args() -> Result<Option<CliConfig>, String> {
    let mut config = CliConfig::default();
    let mut args = env::args().skip(1);

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                print_usage();
                return Ok(None);
            }
            "--list-ais" => {
                print_ais();
                return Ok(None);
            }
            "-m" | "--mode" => {
                let value = args
                    .next()
                    .ok_or_else(|| format!("Missing value for {}", arg))?;
                config.mode = parse_mode(&value)?;
            }
            "-w" | "--white" => {
                let value = args
                    .next()
                    .ok_or_else(|| format!("Missing value for {}", arg))?;
                config.white = parse_player_spec(&value)?;
            }
            "-b" | "--black" => {
                let value = args
                    .next()
                    .ok_or_else(|| format!("Missing value for {}", arg))?;
                config.black = parse_player_spec(&value)?;
            }
            other => {
                return Err(format!(
                    "Unknown argument '{}'. Use --help for usage.",
                    other
                ));
            }
        }
    }

    Ok(Some(config))
}

fn main() {
    let config = match parse_args() {
        Ok(Some(cfg)) => cfg,
        Ok(None) => return,
        Err(err) => {
            eprintln!("Error: {}", err);
            std::process::exit(2);
        }
    };

    if let Err(err) = console::run_with_config(config) {
        eprintln!("Error: {}", err);
        std::process::exit(1);
    }
}
