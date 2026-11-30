use std::env;
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Instant;

use reversi_ai::bitboard::{BitIter, BitboardState};
use reversi_ai::eval::{
    extract_features_with_moves, phase_blend, EvalWeights, NUM_FEATURES, NUM_PHASES,
};
use reversi_ai::{SearchConfig, Searcher};

const FEATURE_NAMES: [&str; NUM_FEATURES] = [
    "mobility",
    "pot_mob",
    "corners",
    "x_empty",
    "c_empty",
    "edges",
    "frontier",
    "parity",
    "disc_diff",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LossKind {
    Mse,
    Bce,
}

struct TuneConfig {
    games_per_gen: usize,
    generations: usize,
    depth: u8,
    endgame: u32,
    min_opening_plies: usize,
    max_opening_plies: usize,
    epochs: usize,
    lr: f64,
    l2: f64,
    smooth: f64,
    export_scale: f64,
    loss: LossKind,
    seed: u64,
    threads: usize,
    out_json: Option<String>,
}

impl Default for TuneConfig {
    fn default() -> Self {
        let threads = thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1);
        Self {
            games_per_gen: 6_000,
            generations: 3,
            depth: 4,
            endgame: 12,
            min_opening_plies: 4,
            max_opening_plies: 10,
            epochs: 400,
            lr: 0.03,
            l2: 1e-4,
            smooth: 5e-4,
            export_scale: 512.0,
            loss: LossKind::Mse,
            seed: 2026,
            threads,
            out_json: None,
        }
    }
}

#[derive(Clone, Copy)]
struct Sample {
    features: [i16; NUM_FEATURES],
    p0: u8,
    w0: u8,
    target: f32, // 1.0 win, 0.5 draw, 0.0 loss (from sample `me` perspective)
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
        if upper <= 1 {
            return 0;
        }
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

#[inline(always)]
fn sigmoid(x: f64) -> f64 {
    if x >= 0.0 {
        let z = (-x).exp();
        1.0 / (1.0 + z)
    } else {
        let z = x.exp();
        z / (1.0 + z)
    }
}

#[inline(always)]
fn sample_score(sample: &Sample, weights: &[[f64; NUM_FEATURES]; NUM_PHASES]) -> f64 {
    let p0 = sample.p0 as usize;
    let p1 = p0 + 1;
    let a0 = (sample.w0 as f64) / 12.0;
    let a1 = 1.0 - a0;

    let wp0 = &weights[p0];
    let wp1 = &weights[p1];
    let mut s0 = 0.0;
    let mut s1 = 0.0;
    for k in 0..NUM_FEATURES {
        let f = sample.features[k] as f64;
        s0 += f * wp0[k];
        s1 += f * wp1[k];
    }
    a0 * s0 + a1 * s1
}

fn generate_dataset(
    weights: &EvalWeights,
    cfg: &TuneConfig,
    gen_idx: usize,
) -> (Vec<Sample>, Vec<Sample>) {
    let next_game = AtomicUsize::new(0);
    let worker_count = cfg.threads.min(cfg.games_per_gen).max(1);
    let search_cfg = SearchConfig {
        max_depth: cfg.depth,
        time_limit: None,
        max_nodes: None,
        endgame_threshold: cfg.endgame,
        tt_bits: 15,
    };

    let (train_parts, val_parts): (Vec<Vec<Sample>>, Vec<Vec<Sample>>) = thread::scope(|scope| {
        let mut handles = Vec::with_capacity(worker_count);
        for _ in 0..worker_count {
            let w_clone = weights.clone();
            let next_game_ref = &next_game;
            handles.push(scope.spawn(move || {
                let mut searcher = Searcher::new(w_clone, search_cfg);
                let mut local_train: Vec<Sample> = Vec::new();
                let mut local_val: Vec<Sample> = Vec::new();
                let mut pending: Vec<([i16; NUM_FEATURES], u8, u8, bool)> = Vec::with_capacity(64);

                loop {
                    let game_id = next_game_ref.fetch_add(1, Ordering::Relaxed);
                    if game_id >= cfg.games_per_gen {
                        break;
                    }

                    let game_seed = cfg
                        .seed
                        .wrapping_add((gen_idx as u64).wrapping_mul(0xD1B5_4A32_D192_ED03))
                        .wrapping_add((game_id as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
                    let mut rng = SplitMix64(game_seed);

                    let span = cfg.max_opening_plies.saturating_sub(cfg.min_opening_plies) + 1;
                    let opening_plies = cfg.min_opening_plies + rng.next_usize(span);

                    let mut state = BitboardState::standard_start();
                    let mut is_first_player = true;
                    let mut ply = 0usize;
                    pending.clear();

                    loop {
                        let legal = state.legal_moves();
                        if legal == 0 {
                            let passed = state.pass();
                            if passed.legal_moves() == 0 {
                                break; // Terminal
                            }
                            state = passed;
                            is_first_player = !is_first_player;
                            continue;
                        }

                        let disc_count = state.disc_count();
                        let sq = if ply < opening_plies {
                            let moves: Vec<u8> = BitIter(legal).collect();
                            moves[rng.next_usize(moves.len())]
                        } else {
                            // Record non-opening positions before exact endgame dominates.
                            if disc_count >= 8 && disc_count <= 58 {
                                let feats = extract_features_with_moves(&state, legal);
                                let mut f16 = [0i16; NUM_FEATURES];
                                for k in 0..NUM_FEATURES {
                                    f16[k] = feats[k] as i16;
                                }
                                let (p0, _, w0, _) = phase_blend(disc_count);
                                pending.push((f16, p0 as u8, w0 as u8, is_first_player));
                            }

                            searcher
                                .search(state)
                                .best_move
                                .expect("non-empty legal moves must return a move")
                        };

                        state = state.apply_move(sq);
                        is_first_player = !is_first_player;
                        ply += 1;
                    }

                    // Determine exact outcome from first player's perspective.
                    let terminal_diff = state.disc_diff();
                    let first_diff = if is_first_player {
                        terminal_diff
                    } else {
                        -terminal_diff
                    };

                    // Split 90% train / 10% validation strictly by game_id (zero game-level leakage).
                    let bucket = if game_id % 10 == 0 {
                        &mut local_val
                    } else {
                        &mut local_train
                    };

                    for &(features, p0, w0, sample_is_first) in &pending {
                        let my_diff = if sample_is_first {
                            first_diff
                        } else {
                            -first_diff
                        };
                        let target = if my_diff > 0 {
                            1.0
                        } else if my_diff < 0 {
                            0.0
                        } else {
                            0.5
                        };
                        bucket.push(Sample {
                            features,
                            p0,
                            w0,
                            target,
                        });
                    }
                }

                (local_train, local_val)
            }));
        }

        let mut trains = Vec::with_capacity(worker_count);
        let mut vals = Vec::with_capacity(worker_count);
        for h in handles {
            let (t, v) = h.join().expect("self-play worker panicked");
            trains.push(t);
            vals.push(v);
        }
        (trains, vals)
    });

    let train: Vec<Sample> = train_parts.into_iter().flatten().collect();
    let val: Vec<Sample> = val_parts.into_iter().flatten().collect();
    (train, val)
}

fn eval_metrics(samples: &[Sample], weights: &[[f64; NUM_FEATURES]; NUM_PHASES]) -> (f64, f64) {
    let mut mse = 0.0;
    let mut bce = 0.0;
    for s in samples {
        let p = sigmoid(sample_score(s, weights));
        let z = s.target as f64;
        let diff = p - z;
        mse += diff * diff;
        let p_clamped = p.clamp(1e-12, 1.0 - 1e-12);
        bce -= z * p_clamped.ln() + (1.0 - z) * (1.0 - p_clamped).ln();
    }
    let n = samples.len().max(1) as f64;
    (mse / n, bce / n)
}

/// Find the optimal scalar multiplier `K` for a fixed integer `EvalWeights` so we can
/// measure its fair baseline MSE/BCE on the validation set.
fn baseline_calibrated_metrics(samples: &[Sample], weights: &EvalWeights) -> (f64, f64, f64) {
    let mut best_k = 0.002f64;
    let mut best_mse = f64::INFINITY;
    let mut best_bce = f64::INFINITY;

    // Coarse-to-fine log search over K in [1e-5, 1e-1]
    for step in 0..80 {
        let k = 10f64.powf(-5.0 + (step as f64) * (4.0 / 79.0));
        let mut wf = [[0.0f64; NUM_FEATURES]; NUM_PHASES];
        for p in 0..NUM_PHASES {
            for f in 0..NUM_FEATURES {
                wf[p][f] = weights.phases[p][f] as f64 * k;
            }
        }
        let (mse, bce) = eval_metrics(samples, &wf);
        if mse < best_mse {
            best_mse = mse;
            best_bce = bce;
            best_k = k;
        }
    }
    (best_k, best_mse, best_bce)
}

fn compute_parallel_gradient(
    samples: &[Sample],
    weights: &[[f64; NUM_FEATURES]; NUM_PHASES],
    loss: LossKind,
    threads: usize,
) -> ([[f64; NUM_FEATURES]; NUM_PHASES], f64) {
    let n = samples.len();
    let chunk_size = (n + threads - 1) / threads.max(1);

    let partials: Vec<([[f64; NUM_FEATURES]; NUM_PHASES], f64)> = thread::scope(|scope| {
        let mut handles = Vec::new();
        for chunk in samples.chunks(chunk_size.max(1)) {
            handles.push(scope.spawn(move || {
                let mut grad = [[0.0f64; NUM_FEATURES]; NUM_PHASES];
                let mut loss_sum = 0.0f64;
                for s in chunk {
                    let p = sigmoid(sample_score(s, weights));
                    let z = s.target as f64;
                    let diff = p - z;
                    let dloss_dscore = match loss {
                        LossKind::Mse => {
                            loss_sum += diff * diff;
                            2.0 * diff * p * (1.0 - p)
                        }
                        LossKind::Bce => {
                            let pc = p.clamp(1e-12, 1.0 - 1e-12);
                            loss_sum -= z * pc.ln() + (1.0 - z) * (1.0 - pc).ln();
                            diff
                        }
                    };

                    let p0 = s.p0 as usize;
                    let p1 = p0 + 1;
                    let a0 = (s.w0 as f64) / 12.0;
                    let a1 = 1.0 - a0;

                    for k in 0..NUM_FEATURES {
                        let f = s.features[k] as f64;
                        grad[p0][k] += dloss_dscore * a0 * f;
                        grad[p1][k] += dloss_dscore * a1 * f;
                    }
                }
                (grad, loss_sum)
            }));
        }

        handles
            .into_iter()
            .map(|h| h.join().expect("grad worker panicked"))
            .collect()
    });

    let mut total_grad = [[0.0f64; NUM_FEATURES]; NUM_PHASES];
    let mut total_loss = 0.0;
    for (g, l) in partials {
        total_loss += l;
        for p in 0..NUM_PHASES {
            for k in 0..NUM_FEATURES {
                total_grad[p][k] += g[p][k];
            }
        }
    }

    let inv_n = 1.0 / (n.max(1) as f64);
    for p in 0..NUM_PHASES {
        for k in 0..NUM_FEATURES {
            total_grad[p][k] *= inv_n;
        }
    }
    (total_grad, total_loss * inv_n)
}

fn train_weights(
    train: &[Sample],
    val: &[Sample],
    init: &EvalWeights,
    init_k: f64,
    cfg: &TuneConfig,
) -> ([[f64; NUM_FEATURES]; NUM_PHASES], f64, f64) {
    let mut w = [[0.0f64; NUM_FEATURES]; NUM_PHASES];
    for p in 0..NUM_PHASES {
        for k in 0..NUM_FEATURES {
            w[p][k] = init.phases[p][k] as f64 * init_k;
        }
    }

    let mut m = [[0.0f64; NUM_FEATURES]; NUM_PHASES];
    let mut v = [[0.0f64; NUM_FEATURES]; NUM_PHASES];
    let beta1 = 0.9f64;
    let beta2 = 0.999f64;
    let eps = 1e-8f64;

    let mut best_w = w;
    let (mut best_val_mse, mut best_val_bce) = eval_metrics(val, &w);

    for epoch in 1..=cfg.epochs {
        let (mut grad, _) = compute_parallel_gradient(train, &w, cfg.loss, cfg.threads);

        // Add L2 regularization + adjacent-phase smoothness regularization.
        for p in 0..NUM_PHASES {
            for k in 0..NUM_FEATURES {
                grad[p][k] += 2.0 * cfg.l2 * w[p][k];
                if p > 0 {
                    grad[p][k] += 2.0 * cfg.smooth * (w[p][k] - w[p - 1][k]);
                }
                if p + 1 < NUM_PHASES {
                    grad[p][k] += 2.0 * cfg.smooth * (w[p][k] - w[p + 1][k]);
                }
            }
        }

        // Cosine learning rate decay for clean convergence.
        let progress = (epoch - 1) as f64 / cfg.epochs.max(1) as f64;
        let lr = cfg.lr * 0.5 * (1.0 + (std::f64::consts::PI * progress).cos());
        let b1_corr = 1.0 - beta1.powi(epoch as i32);
        let b2_corr = 1.0 - beta2.powi(epoch as i32);

        for p in 0..NUM_PHASES {
            for k in 0..NUM_FEATURES {
                let g = grad[p][k];
                m[p][k] = beta1 * m[p][k] + (1.0 - beta1) * g;
                v[p][k] = beta2 * v[p][k] + (1.0 - beta2) * g * g;
                let m_hat = m[p][k] / b1_corr;
                let v_hat = v[p][k] / b2_corr;
                w[p][k] -= lr * m_hat / (v_hat.sqrt() + eps);
            }
        }

        if epoch % 10 == 0 || epoch == cfg.epochs {
            let (val_mse, val_bce) = eval_metrics(val, &w);
            let improved = match cfg.loss {
                LossKind::Mse => val_mse < best_val_mse,
                LossKind::Bce => val_bce < best_val_bce,
            };
            if improved {
                best_val_mse = val_mse;
                best_val_bce = val_bce;
                best_w = w;
            }
        }
    }

    (best_w, best_val_mse, best_val_bce)
}

fn quantize_weights(wf: &[[f64; NUM_FEATURES]; NUM_PHASES], scale: f64) -> EvalWeights {
    let mut phases = [[0i32; NUM_FEATURES]; NUM_PHASES];
    for p in 0..NUM_PHASES {
        for k in 0..NUM_FEATURES {
            phases[p][k] = (wf[p][k] * scale).round() as i32;
        }
    }
    EvalWeights { phases }
}

fn format_weights_rust(weights: &EvalWeights) -> String {
    let mut out = String::new();
    out.push_str("    pub const fn v2_texel() -> Self {\n");
    out.push_str("        Self {\n");
    out.push_str("            phases: [\n");
    let labels = [
        "Phase 0: 4 discs (opening)",
        "Phase 1: 16 discs (early midgame)",
        "Phase 2: 28 discs (midgame)",
        "Phase 3: 40 discs (late midgame)",
        "Phase 4: 52 discs (early endgame)",
        "Phase 5: 64 discs (endgame)",
    ];
    for (p, row) in weights.phases.iter().enumerate() {
        out.push_str(&format!("                // {}\n", labels[p]));
        let cols: Vec<String> = row.iter().map(|v| format!("{:5}", v)).collect();
        out.push_str(&format!("                [{}],\n", cols.join(", ")));
    }
    out.push_str("            ],\n");
    out.push_str("        }\n");
    out.push_str("    }\n");
    out
}

fn format_weights_json(weights: &EvalWeights) -> String {
    let mut out = String::from("{\n  \"features\": [");
    for (i, name) in FEATURE_NAMES.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str(&format!("\"{}\"", name));
    }
    out.push_str("],\n  \"phases\": [\n");
    for (p, row) in weights.phases.iter().enumerate() {
        let cols: Vec<String> = row.iter().map(|v| v.to_string()).collect();
        let comma = if p + 1 < NUM_PHASES { "," } else { "" };
        out.push_str(&format!("    [{}]{}\n", cols.join(", "), comma));
    }
    out.push_str("  ]\n}\n");
    out
}

fn print_usage() {
    println!("Reversi Parallel Self-Play & Texel Tuner");
    println!();
    println!("Usage: tune [OPTIONS]");
    println!();
    println!("Options:");
    println!("  --games <N>            Self-play games per generation (default: 6000)");
    println!("  --generations <G>      Iterative self-play + tune rounds (default: 3)");
    println!("  --depth <D>            Self-play midgame search depth (default: 4)");
    println!("  --endgame <E>          Exact endgame solve threshold (default: 12)");
    println!("  --epochs <E>           Adam optimization epochs per generation (default: 400)");
    println!("  --lr <F>               Initial Adam learning rate (default: 0.03)");
    println!("  --l2 <F>               L2 regularization strength (default: 1e-4)");
    println!("  --smooth <F>           Adjacent-phase smoothness penalty (default: 5e-4)");
    println!("  --scale <F>            Integer export scale multiplier (default: 512.0)");
    println!("  --loss <mse|bce>       Training loss function (default: mse)");
    println!("  --seed <SEED>          RNG seed (default: 2026)");
    println!("  --threads <T>          Worker threads (default: available CPU parallelism)");
    println!("  --out <PATH>           Optional output JSON file for learned weights");
    println!("  -h, --help             Show this help message");
}

fn parse_args() -> Result<Option<TuneConfig>, String> {
    let mut cfg = TuneConfig::default();
    let mut args = env::args().skip(1);

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                print_usage();
                return Ok(None);
            }
            "--games" => {
                let v = args.next().ok_or("Missing value for --games")?;
                cfg.games_per_gen = v.parse().map_err(|_| format!("Invalid --games '{}'", v))?;
            }
            "--generations" => {
                let v = args.next().ok_or("Missing value for --generations")?;
                cfg.generations = v
                    .parse()
                    .map_err(|_| format!("Invalid --generations '{}'", v))?;
            }
            "--depth" => {
                let v = args.next().ok_or("Missing value for --depth")?;
                cfg.depth = v.parse().map_err(|_| format!("Invalid --depth '{}'", v))?;
            }
            "--endgame" => {
                let v = args.next().ok_or("Missing value for --endgame")?;
                cfg.endgame = v
                    .parse()
                    .map_err(|_| format!("Invalid --endgame '{}'", v))?;
            }
            "--epochs" => {
                let v = args.next().ok_or("Missing value for --epochs")?;
                cfg.epochs = v.parse().map_err(|_| format!("Invalid --epochs '{}'", v))?;
            }
            "--lr" => {
                let v = args.next().ok_or("Missing value for --lr")?;
                cfg.lr = v.parse().map_err(|_| format!("Invalid --lr '{}'", v))?;
            }
            "--l2" => {
                let v = args.next().ok_or("Missing value for --l2")?;
                cfg.l2 = v.parse().map_err(|_| format!("Invalid --l2 '{}'", v))?;
            }
            "--smooth" => {
                let v = args.next().ok_or("Missing value for --smooth")?;
                cfg.smooth = v.parse().map_err(|_| format!("Invalid --smooth '{}'", v))?;
            }
            "--scale" => {
                let v = args.next().ok_or("Missing value for --scale")?;
                cfg.export_scale = v.parse().map_err(|_| format!("Invalid --scale '{}'", v))?;
            }
            "--loss" => {
                let v = args.next().ok_or("Missing value for --loss")?;
                cfg.loss = match v.to_ascii_lowercase().as_str() {
                    "mse" => LossKind::Mse,
                    "bce" => LossKind::Bce,
                    _ => return Err(format!("Unknown --loss '{}'. Use 'mse' or 'bce'.", v)),
                };
            }
            "--seed" => {
                let v = args.next().ok_or("Missing value for --seed")?;
                cfg.seed = v.parse().map_err(|_| format!("Invalid --seed '{}'", v))?;
            }
            "--threads" => {
                let v = args.next().ok_or("Missing value for --threads")?;
                cfg.threads = v
                    .parse()
                    .map_err(|_| format!("Invalid --threads '{}'", v))?;
            }
            "--out" => {
                let v = args.next().ok_or("Missing value for --out")?;
                cfg.out_json = Some(v);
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

fn main() {
    let cfg = match parse_args() {
        Ok(Some(c)) => c,
        Ok(None) => return,
        Err(err) => {
            eprintln!("Error: {}", err);
            std::process::exit(2);
        }
    };

    println!(
        "Texel Tuner: {} generations x {} games (d={}, eg={}, loss={:?}, {} threads)",
        cfg.generations, cfg.games_per_gen, cfg.depth, cfg.endgame, cfg.loss, cfg.threads
    );

    let mut current_weights = EvalWeights::v1_default();
    let total_start = Instant::now();

    for gen in 0..cfg.generations {
        let gen_start = Instant::now();
        let (train, val) = generate_dataset(&current_weights, &cfg, gen);
        let gen_secs = gen_start.elapsed().as_secs_f64();

        let (init_k, base_mse, base_bce) = baseline_calibrated_metrics(&val, &current_weights);

        let train_start = Instant::now();
        let (learned_f64, best_mse, best_bce) =
            train_weights(&train, &val, &current_weights, init_k, &cfg);
        let train_secs = train_start.elapsed().as_secs_f64();

        current_weights = quantize_weights(&learned_f64, cfg.export_scale);

        println!(
            "Gen {}/{}: {} train / {} val samples ({:.2}s self-play, {:.2}s Adam) | val MSE {:.5} -> {:.5} | val BCE {:.5} -> {:.5}",
            gen + 1,
            cfg.generations,
            train.len(),
            val.len(),
            gen_secs,
            train_secs,
            base_mse,
            best_mse,
            base_bce,
            best_bce
        );
    }

    println!("\nCompleted in {:.2}s wall.", total_start.elapsed().as_secs_f64());
    println!("\nLearned integer weights (scale = {:.1}):", cfg.export_scale);
    println!("Features: {:?}\n", FEATURE_NAMES);
    println!("{}", format_weights_rust(&current_weights));

    if let Some(ref path) = cfg.out_json {
        let json = format_weights_json(&current_weights);
        fs::write(path, json).expect("failed to write weights JSON");
        println!("Saved JSON weights to {}", path);
    }
}
