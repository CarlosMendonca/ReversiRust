use std::env;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use reversi_ai::{AiKind, AiPlayer, SearchConfig};
use reversi_core::{Game, GameMode, GameOutcome, Piece};

fn parse_agent(s: &str) -> Result<AiKind, String> {
    AiKind::from_id(s).ok_or_else(|| {
        let ids: Vec<&str> = AiKind::ALL.iter().map(|k| k.id()).collect();
        format!("Unknown agent '{}'. Available: {}", s, ids.join(", "))
    })
}

struct ArenaConfig {
    mode: GameMode,
    p1: AiKind,
    p2: AiKind,
    round_robin: bool,
    games: usize,
    opening_plies: usize,
    seed: u64,
    threads: usize,
    search: SearchConfig,
}

impl Default for ArenaConfig {
    fn default() -> Self {
        let threads = thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1);
        Self {
            mode: GameMode::Ollehto,
            p1: AiKind::V0Heuristic,
            p2: AiKind::Random,
            round_robin: false,
            games: 200,
            opening_plies: 4,
            seed: 42,
            threads,
            search: SearchConfig {
                max_depth: 6,
                time_limit: None,
                max_nodes: None,
                endgame_threshold: 12,
                tt_bits: 16,
            },
        }
    }
}

#[derive(Default)]
struct PlayerTelemetry {
    moves: u64,
    depth_sum: u64,
    nodes_sum: u64,
    exact_moves: u64,
    stat_moves: u64,
    think_secs: f64,
}

impl PlayerTelemetry {
    fn merge(&mut self, other: PlayerTelemetry) {
        self.moves += other.moves;
        self.depth_sum += other.depth_sum;
        self.nodes_sum += other.nodes_sum;
        self.exact_moves += other.exact_moves;
        self.stat_moves += other.stat_moves;
        self.think_secs += other.think_secs;
    }

    fn format_summary(&self, label: &str) -> Option<String> {
        if self.stat_moves == 0 {
            return None;
        }
        let avg_depth = self.depth_sum as f64 / self.stat_moves as f64;
        let nps = self.nodes_sum as f64 / self.think_secs.max(1e-9);
        let exact_pct = 100.0 * self.exact_moves as f64 / self.stat_moves as f64;
        Some(format!(
            "  {}: avg depth {:.2}, {:.0} NPS (per-thread), exact solves {:.1}% ({} nodes in {:.2}s CPU)",
            label, avg_depth, nps, exact_pct, self.nodes_sum, self.think_secs
        ))
    }
}

#[derive(Default)]
struct ArenaStats {
    p1_wins: usize,
    p2_wins: usize,
    draws: usize,
    p1_disc_diff_sum: i64,
    total_moves: u64,
    p1_as_white_wins: usize,
    p1_as_black_wins: usize,
    p1_tel: PlayerTelemetry,
    p2_tel: PlayerTelemetry,
}

impl ArenaStats {
    fn merge(&mut self, other: ArenaStats) {
        self.p1_wins += other.p1_wins;
        self.p2_wins += other.p2_wins;
        self.draws += other.draws;
        self.p1_disc_diff_sum += other.p1_disc_diff_sum;
        self.total_moves += other.total_moves;
        self.p1_as_white_wins += other.p1_as_white_wins;
        self.p1_as_black_wins += other.p1_as_black_wins;
        self.p1_tel.merge(other.p1_tel);
        self.p2_tel.merge(other.p2_tel);
    }
}

struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn next_usize(&mut self, upper: usize) -> usize {
        let bound = upper as u64;
        let threshold = (u64::MAX - bound + 1) % bound;
        loop {
            let v = self.next_u64();
            if v >= threshold {
                return (v % bound) as usize;
            }
        }
    }
}

fn generate_opening(mode: GameMode, opening_plies: usize, seed: u64) -> Game {
    let mut game = Game::with_mode(mode);
    let mut rng = SplitMix64(seed);
    for _ in 0..opening_plies {
        if game.is_game_over() {
            break;
        }
        let valid = &game.current_turn().valid_moves;
        if valid.is_empty() {
            break;
        }
        let coord = *valid[rng.next_usize(valid.len())].coord();
        game.try_play(coord).expect("opening move must be legal");
    }
    game
}

fn play_single_game(
    mut game: Game,
    mut white: Box<dyn AiPlayer>,
    mut black: Box<dyn AiPlayer>,
    white_tel: &mut PlayerTelemetry,
    black_tel: &mut PlayerTelemetry,
) -> (GameOutcome, i32, u64) {
    let mut moves = 0u64;
    while !game.is_game_over() {
        let t0 = Instant::now();
        let (coord, stats, tel) = match game.current_turn().player {
            Piece::White => {
                let mv = white
                    .choose_move(&game)
                    .expect("White must produce a move before GameOver");
                (mv, white.last_move_stats(), &mut *white_tel)
            }
            Piece::Black => {
                let mv = black
                    .choose_move(&game)
                    .expect("Black must produce a move before GameOver");
                (mv, black.last_move_stats(), &mut *black_tel)
            }
        };
        let dt = t0.elapsed().as_secs_f64();

        tel.moves += 1;
        tel.think_secs += dt;
        if let Some(st) = stats {
            tel.stat_moves += 1;
            tel.depth_sum += st.depth as u64;
            tel.nodes_sum += st.nodes;
            if st.is_exact {
                tel.exact_moves += 1;
            }
        }

        game.try_play(coord)
            .expect("AI must always produce a legal move");
        moves += 1;
    }

    let outcome = game.outcome().expect("GameOver must have an outcome");
    let white_diff = game.score().for_player(Piece::White) as i32
        - game.score().for_player(Piece::Black) as i32;
    (outcome, white_diff, moves)
}

fn record_result(
    stats: &mut ArenaStats,
    p1_piece: Piece,
    outcome: GameOutcome,
    white_diff: i32,
    moves: u64,
) {
    stats.total_moves += moves;
    let p1_diff = match p1_piece {
        Piece::White => white_diff,
        Piece::Black => -white_diff,
    };
    stats.p1_disc_diff_sum += p1_diff as i64;

    match outcome {
        GameOutcome::Tie => stats.draws += 1,
        GameOutcome::Winner(w) if w == p1_piece => {
            stats.p1_wins += 1;
            match p1_piece {
                Piece::White => stats.p1_as_white_wins += 1,
                Piece::Black => stats.p1_as_black_wins += 1,
            }
        }
        GameOutcome::Winner(_) => stats.p2_wins += 1,
    }
}

fn estimate_elo(score_rate: f64) -> String {
    if score_rate <= 0.0001 {
        return "-inf".to_string();
    }
    if score_rate >= 0.9999 {
        return "+inf".to_string();
    }
    let elo = -400.0 * (1.0 / score_rate - 1.0).log10();
    format!("{:+.1}", elo)
}

fn print_usage() {
    println!("Reversi Arena Match Runner");
    println!();
    println!("Usage: arena [OPTIONS]");
    println!();
    println!("Options:");
    println!("  --mode <ollehto|reversi>  Game mode (default: ollehto)");
    println!("  --p1 <AGENT>              Player 1 agent (default: v0)");
    println!("  --p2 <AGENT>              Player 2 agent (default: random)");
    println!("  --round-robin             Play all registered AIs against each other and print a 2D table");
    println!("  --games <N>            Total games per matchup (default: 200; rounded up to even pairs)");
    println!("  --opening-plies <K>    Random opening plies per pair (default: 4)");
    println!("  --depth <D>            Max search depth for search-based AIs (default: 6)");
    println!("  --time-ms <MS>         Optional per-move time limit in ms (default: none/fixed depth)");
    println!("  --endgame <E>          Exact endgame solve empty-square threshold (default: 12)");
    println!("  --seed <SEED>          RNG seed (default: 42)");
    println!("  --threads <T>          Worker threads (default: available CPU parallelism)");
    println!("  -h, --help             Show this help message");
}

fn parse_args() -> Result<Option<ArenaConfig>, String> {
    let mut cfg = ArenaConfig::default();
    let mut args = env::args().skip(1);

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                print_usage();
                return Ok(None);
            }
            "--mode" => {
                let val = args.next().ok_or("Missing value for --mode")?;
                cfg.mode = GameMode::from_id(&val)
                    .ok_or_else(|| format!("Unknown --mode '{}'. Use 'ollehto' or 'reversi'.", val))?;
            }
            "--p1" => {
                let val = args.next().ok_or("Missing value for --p1")?;
                cfg.p1 = parse_agent(&val)?;
            }
            "--p2" => {
                let val = args.next().ok_or("Missing value for --p2")?;
                cfg.p2 = parse_agent(&val)?;
            }
            "--round-robin" => {
                cfg.round_robin = true;
            }
            "--games" => {
                let val = args.next().ok_or("Missing value for --games")?;
                cfg.games = val
                    .parse()
                    .map_err(|_| format!("Invalid --games '{}'", val))?;
                if cfg.games == 0 {
                    return Err("--games must be >= 1".to_string());
                }
            }
            "--opening-plies" => {
                let val = args.next().ok_or("Missing value for --opening-plies")?;
                cfg.opening_plies = val
                    .parse()
                    .map_err(|_| format!("Invalid --opening-plies '{}'", val))?;
            }
            "--depth" => {
                let val = args.next().ok_or("Missing value for --depth")?;
                cfg.search.max_depth = val
                    .parse()
                    .map_err(|_| format!("Invalid --depth '{}'", val))?;
            }
            "--time-ms" => {
                let val = args.next().ok_or("Missing value for --time-ms")?;
                let ms: u64 = val
                    .parse()
                    .map_err(|_| format!("Invalid --time-ms '{}'", val))?;
                cfg.search.time_limit = Some(Duration::from_millis(ms));
            }
            "--endgame" => {
                let val = args.next().ok_or("Missing value for --endgame")?;
                cfg.search.endgame_threshold = val
                    .parse()
                    .map_err(|_| format!("Invalid --endgame '{}'", val))?;
            }
            "--seed" => {
                let val = args.next().ok_or("Missing value for --seed")?;
                cfg.seed = val
                    .parse()
                    .map_err(|_| format!("Invalid --seed '{}'", val))?;
            }
            "--threads" => {
                let val = args.next().ok_or("Missing value for --threads")?;
                cfg.threads = val
                    .parse()
                    .map_err(|_| format!("Invalid --threads '{}'", val))?;
                if cfg.threads == 0 {
                    return Err("--threads must be >= 1".to_string());
                }
            }
            other => {
                return Err(format!(
                    "Unknown argument '{}'. Use --help for usage.",
                    other
                ))
            }
        }
    }

    Ok(Some(cfg))
}

fn run_match(cfg: &ArenaConfig, p1: AiKind, p2: AiKind, match_seed: u64) -> (ArenaStats, usize, f64) {
    let pairs = (cfg.games + 1) / 2;
    let total_games = pairs * 2;
    let next_pair = AtomicUsize::new(0);
    let worker_count = cfg.threads.min(pairs).max(1);

    let start = Instant::now();

    let combined = thread::scope(|scope| {
        let mut handles = Vec::with_capacity(worker_count);
        for _ in 0..worker_count {
            let next_pair_ref = &next_pair;
            handles.push(scope.spawn(move || {
                let mut local = ArenaStats::default();
                loop {
                    let pair_idx = next_pair_ref.fetch_add(1, Ordering::Relaxed);
                    if pair_idx >= pairs {
                        break;
                    }

                    let pair_seed = match_seed
                        .wrapping_add((pair_idx as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
                    let opening = generate_opening(cfg.mode, cfg.opening_plies, pair_seed);

                    // Game A: P1 = White, P2 = Black
                    let (out_a, diff_a, moves_a) = play_single_game(
                        opening.clone(),
                        p1.build_with_search_config(pair_seed ^ 0xA11C_E001, cfg.search),
                        p2.build_with_search_config(pair_seed ^ 0xB0B0_E002, cfg.search),
                        &mut local.p1_tel,
                        &mut local.p2_tel,
                    );
                    record_result(&mut local, Piece::White, out_a, diff_a, moves_a);

                    // Game B: P1 = Black, P2 = White (swapped colors)
                    let (out_b, diff_b, moves_b) = play_single_game(
                        opening,
                        p2.build_with_search_config(pair_seed ^ 0xB0B0_E003, cfg.search),
                        p1.build_with_search_config(pair_seed ^ 0xA11C_E004, cfg.search),
                        &mut local.p2_tel,
                        &mut local.p1_tel,
                    );
                    record_result(&mut local, Piece::Black, out_b, diff_b, moves_b);
                }
                local
            }));
        }

        let mut total = ArenaStats::default();
        for handle in handles {
            total.merge(handle.join().expect("arena worker panicked"));
        }
        total
    });

    (combined, total_games, start.elapsed().as_secs_f64())
}

fn run_round_robin(cfg: &ArenaConfig) {
    let ais = AiKind::ALL;
    let n = ais.len();
    let pairs = (cfg.games + 1) / 2;
    let games_per_match = pairs * 2;
    let total_start = Instant::now();

    // matrix[i][j] = (wins_for_i, draws, losses_for_i, avg_disc_margin_for_i)
    let mut matrix: Vec<Vec<Option<(usize, usize, usize, f64)>>> = vec![vec![None; n]; n];

    let mut match_idx = 0u64;
    for i in 0..n {
        for j in (i + 1)..n {
            let match_seed = cfg
                .seed
                .wrapping_add(match_idx.wrapping_mul(0xD1B5_4A32_D192_ED03));
            match_idx += 1;

            let (stats, total_games, elapsed) = run_match(cfg, ais[i], ais[j], match_seed);
            let margin_i = stats.p1_disc_diff_sum as f64 / total_games as f64;
            matrix[i][j] = Some((stats.p1_wins, stats.draws, stats.p2_wins, margin_i));
            matrix[j][i] = Some((stats.p2_wins, stats.draws, stats.p1_wins, -margin_i));

            eprintln!(
                "Completed {:6} vs {:6}: {:4}W - {:3}D - {:4}L ({:.2}s)",
                ais[i].id(),
                ais[j].id(),
                stats.p1_wins,
                stats.draws,
                stats.p2_wins,
                elapsed
            );
        }
    }

    println!(
        "\nRound-Robin Crosstable [{}] ({} games/pair, {} swapped pairs, {} opening plies, d={}, eg={}, {:.2}s total)\n",
        cfg.mode.name(),
        games_per_match,
        pairs,
        cfg.opening_plies,
        cfg.search.max_depth,
        cfg.search.endgame_threshold,
        total_start.elapsed().as_secs_f64()
    );
    println!("Row vs. Column (lower triangle): `W-D-L (Elo)` from the row player's perspective.\n");

    // Header (omit the last AI from columns since the lower triangle has no entries in the last column)
    let col_count = n.saturating_sub(1);
    print!("| Row \\ Col |");
    for ai in &ais[..col_count] {
        print!(" `{}` |", ai.id());
    }
    println!(" Total ({} games) |", (n.saturating_sub(1)) * games_per_match);

    print!("| :--- |");
    for _ in 0..col_count {
        print!(" :---: |");
    }
    println!(" :---: |");

    for i in 0..n {
        print!("| **`{}`** |", ais[i].id());
        let mut total_w = 0usize;
        let mut total_d = 0usize;
        let mut total_l = 0usize;
        for j in 0..n {
            if let Some((w, d, l, _)) = matrix[i][j] {
                total_w += w;
                total_d += d;
                total_l += l;
            }
        }
        for j in 0..col_count {
            if j < i {
                if let Some((w, d, l, _)) = matrix[i][j] {
                    let rate = (w as f64 + 0.5 * d as f64) / (w + d + l) as f64;
                    print!(" {}-{}-{} ({}) |", w, d, l, estimate_elo(rate));
                }
            } else if j == i {
                print!(" — |");
            } else {
                print!(" |");
            }
        }
        let total_games = (total_w + total_d + total_l).max(1) as f64;
        let total_pct = 100.0 * (total_w as f64 + 0.5 * total_d as f64) / total_games;
        println!(
            " {}-{}-{} ({:.1}%) |",
            total_w, total_d, total_l, total_pct
        );
    }
}

fn main() {
    let cfg = match parse_args() {
        Ok(Some(c)) => c,
        Ok(None) => return,
        Err(err) => {
            eprintln!("Error: {}", err);
            std::process::exit(2);
        }
    };

    if cfg.round_robin {
        run_round_robin(&cfg);
        return;
    }

    let pairs = (cfg.games + 1) / 2;
    let worker_count = cfg.threads.min(pairs).max(1);
    let (combined, total_games, elapsed) = run_match(&cfg, cfg.p1, cfg.p2, cfg.seed);

    let score = (combined.p1_wins as f64 + 0.5 * combined.draws as f64) / total_games as f64;
    let avg_margin = combined.p1_disc_diff_sum as f64 / total_games as f64;
    let games_per_sec = total_games as f64 / elapsed.max(1e-9);
    let ms_per_move = (elapsed * 1000.0) / combined.total_moves.max(1) as f64;

    println!(
        "Arena [{}]: {} (P1) vs {} (P2) | {} games ({} swapped pairs, {} opening plies, {} threads)",
        cfg.mode.name(),
        cfg.p1.id(),
        cfg.p2.id(),
        total_games,
        pairs,
        cfg.opening_plies,
        worker_count
    );
    println!(
        "Result: P1 {}W - {}D - {}L  (score: {:.1}%, Elo: {})",
        combined.p1_wins,
        combined.draws,
        combined.p2_wins,
        score * 100.0,
        estimate_elo(score)
    );
    println!(
        "By side: P1 won {}/{} as White, {}/{} as Black | Avg disc margin: {:+.2}",
        combined.p1_as_white_wins,
        pairs,
        combined.p1_as_black_wins,
        pairs,
        avg_margin
    );
    println!(
        "Speed: {:.2}s wall ({:.1} games/s, {} moves, {:.3} ms/move wall)",
        elapsed, games_per_sec, combined.total_moves, ms_per_move
    );
    if let Some(s) = combined.p1_tel.format_summary("P1") {
        println!("{}", s);
    }
    if let Some(s) = combined.p2_tel.format_summary("P2") {
        println!("{}", s);
    }
}
