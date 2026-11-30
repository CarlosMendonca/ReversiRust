use std::env;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Instant;

use reversi_ai::bitboard::{BitIter, BitboardState};
use reversi_ai::eval::{phase_blend, EvalWeights, Evaluator, NUM_PHASES};
use reversi_ai::patterns::{
    build_symmetry_maps, extract_patterns, extract_scalars, PatternEvaluator,
    NUM_PATTERN_INSTANCES, NUM_SCALARS, PHASE_PATTERN_LEN,
};
use reversi_ai::{SearchConfig, Searcher};

/// Logistello / Edax style pattern-table trainer:
/// - Target: exact final disc differential `y in [-64, +64]` (endgame solved exactly).
/// - Loss: quadratic MSE `(pred - y)^2` (10x more signal per game than binary W/L).
/// - Optimizer: diagonally preconditioned Ridge-Newton (exact Buro/Edax style) with
///   per-pattern visit-count damping `(count + prior)` so rare patterns shrink smoothly
///   toward 0 instead of overfitting, plus 4x mirror + color-inversion symmetry tying
///   and adjacent-phase smoothness regularization.
struct TunePatternConfig {
    games_per_gen: usize,
    generations: usize,
    depth: u8,
    endgame: u32,
    min_opening_plies: usize,
    max_opening_plies: usize,
    epochs: usize,
    step_size: f32,
    prior_count: f32,
    l2: f32,
    smooth: f32,
    /// Scale factor when exporting predicted disc differential to `i16` eval units
    /// (e.g., `64.0` => 1.0 disc = 64 eval units, max ±64 discs = ±4096 inside ±9000).
    export_scale: f32,
    seed: u64,
    threads: usize,
    out_path: String,
}

impl Default for TunePatternConfig {
    fn default() -> Self {
        let threads = thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1);
        Self {
            games_per_gen: 25_000,
            generations: 3,
            depth: 4,
            endgame: 12,
            min_opening_plies: 3,
            max_opening_plies: 11,
            epochs: 120,
            step_size: 0.20,
            prior_count: 60.0,
            l2: 2.0,
            smooth: 8.0,
            export_scale: 64.0,
            seed: 4242,
            threads,
            out_path: "crates/reversi-ai/data/v3_patterns.bin".to_string(),
        }
    }
}

#[derive(Clone, Copy)]
struct PatternSample {
    indices: [u32; NUM_PATTERN_INSTANCES],
    scalars: [i8; NUM_SCALARS],
    p0: u8,
    w0: u8,
    /// Exact final disc differential from the sample's `me` perspective (`-64.0..=+64.0`).
    target_diff: f32,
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
fn sample_pred(
    s: &PatternSample,
    patterns: &[f32],
    scalars: &[[f32; NUM_SCALARS]; NUM_PHASES],
) -> f32 {
    let p0 = s.p0 as usize;
    let p1 = p0 + 1;
    let a0 = (s.w0 as f32) / 12.0;
    let a1 = 1.0 - a0;

    let base0 = p0 * PHASE_PATTERN_LEN;
    let base1 = p1 * PHASE_PATTERN_LEN;
    let t0 = &patterns[base0..base0 + PHASE_PATTERN_LEN];
    let t1 = &patterns[base1..base1 + PHASE_PATTERN_LEN];

    let mut v0 = s.scalars[0] as f32 * scalars[p0][0] + s.scalars[1] as f32 * scalars[p0][1];
    let mut v1 = s.scalars[0] as f32 * scalars[p1][0] + s.scalars[1] as f32 * scalars[p1][1];

    for &idx in &s.indices {
        let i = idx as usize;
        v0 += t0[i];
        v1 += t1[i];
    }

    a0 * v0 + a1 * v1
}

fn generate_games<E: Evaluator + Clone + Send + Sync>(
    evaluator: &E,
    cfg: &TunePatternConfig,
    gen_idx: usize,
) -> (Vec<PatternSample>, Vec<PatternSample>) {
    let next_game = AtomicUsize::new(0);
    let worker_count = cfg.threads.min(cfg.games_per_gen).max(1);
    let search_cfg = SearchConfig {
        max_depth: cfg.depth,
        time_limit: None,
        max_nodes: None,
        endgame_threshold: cfg.endgame,
        tt_bits: 14,
    };

    let (train_parts, val_parts): (Vec<Vec<PatternSample>>, Vec<Vec<PatternSample>>) =
        thread::scope(|scope| {
            let mut handles = Vec::with_capacity(worker_count);
            for _ in 0..worker_count {
                let eval_clone = evaluator.clone();
                let next_game_ref = &next_game;
                handles.push(scope.spawn(move || {
                    let mut searcher = Searcher::new(eval_clone, search_cfg);
                    let mut local_train = Vec::new();
                    let mut local_val = Vec::new();
                    let mut pending: Vec<(
                        [u32; NUM_PATTERN_INSTANCES],
                        [i8; NUM_SCALARS],
                        u8,
                        u8,
                        bool,
                    )> = Vec::with_capacity(64);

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

                        let span =
                            cfg.max_opening_plies.saturating_sub(cfg.min_opening_plies) + 1;
                        let opening_plies = cfg.min_opening_plies + rng.next_usize(span);

                        // Train on BOTH Ollehto (diagonal cross) and classic Reversi (parallel cross)
                        // so the unified v3 pattern tables are sharp in both game modes.
                        let mut state = if (game_id & 1) == 0 {
                            BitboardState::standard_start()
                        } else {
                            BitboardState::parallel_start()
                        };
                        let mut is_first_player = true;
                        let mut ply = 0usize;
                        pending.clear();

                        loop {
                            let legal = state.legal_moves();
                            if legal == 0 {
                                let passed = state.pass();
                                if passed.legal_moves() == 0 {
                                    break;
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
                                if disc_count >= 6 && disc_count <= 58 {
                                    let indices = extract_patterns(&state);
                                    let sc = extract_scalars(&state, legal);
                                    let (p0, _, w0, _) = phase_blend(disc_count);
                                    pending.push((
                                        indices,
                                        [sc[0] as i8, sc[1] as i8],
                                        p0 as u8,
                                        w0 as u8,
                                        is_first_player,
                                    ));
                                }

                                searcher
                                    .search(state)
                                    .best_move
                                    .expect("legal move exists")
                            };

                            state = state.apply_move(sq);
                            is_first_player = !is_first_player;
                            ply += 1;
                        }

                        let terminal_diff = state.disc_diff();
                        let first_diff = if is_first_player {
                            terminal_diff
                        } else {
                            -terminal_diff
                        };

                        let bucket = if game_id % 10 == 0 {
                            &mut local_val
                        } else {
                            &mut local_train
                        };

                        for &(indices, scalars, p0, w0, sample_is_first) in &pending {
                            let my_diff = if sample_is_first {
                                first_diff
                            } else {
                                -first_diff
                            };
                            bucket.push(PatternSample {
                                indices,
                                scalars,
                                p0,
                                w0,
                                target_diff: my_diff as f32,
                            });
                        }
                    }

                    (local_train, local_val)
                }));
            }

            let mut trains = Vec::with_capacity(worker_count);
            let mut vals = Vec::with_capacity(worker_count);
            for h in handles {
                let (t, v) = h.join().expect("worker panicked");
                trains.push(t);
                vals.push(v);
            }
            (trains, vals)
        });

    (
        train_parts.into_iter().flatten().collect(),
        val_parts.into_iter().flatten().collect(),
    )
}

fn eval_rmse(
    samples: &[PatternSample],
    patterns: &[f32],
    scalars: &[[f32; NUM_SCALARS]; NUM_PHASES],
    threads: usize,
) -> (f64, f64) {
    let chunk_size = (samples.len() + threads - 1) / threads.max(1);
    let partials: Vec<(f64, f64)> = thread::scope(|scope| {
        let mut handles = Vec::new();
        for chunk in samples.chunks(chunk_size.max(1)) {
            handles.push(scope.spawn(move || {
                let mut sq_err = 0.0f64;
                let mut abs_err = 0.0f64;
                for s in chunk {
                    let pred = sample_pred(s, patterns, scalars) as f64;
                    let diff = pred - s.target_diff as f64;
                    sq_err += diff * diff;
                    abs_err += diff.abs();
                }
                (sq_err, abs_err)
            }));
        }
        handles
            .into_iter()
            .map(|h| h.join().expect("eval worker panicked"))
            .collect()
    });

    let mut sq = 0.0;
    let mut abs = 0.0;
    for (s, a) in partials {
        sq += s;
        abs += a;
    }
    let n = samples.len().max(1) as f64;
    ((sq / n).sqrt(), abs / n)
}

fn train_patterns(
    train: &[PatternSample],
    val: &[PatternSample],
    init_patterns: &[f32],
    init_scalars: &[[f32; NUM_SCALARS]; NUM_PHASES],
    mirror: &[usize],
    invert: &[usize],
    cfg: &TunePatternConfig,
) -> (Vec<f32>, [[f32; NUM_SCALARS]; NUM_PHASES], f64, f64) {
    let total_p = NUM_PHASES * PHASE_PATTERN_LEN;
    let mut w_pat = init_patterns.to_vec();
    let mut w_sca = *init_scalars;

    let chunk_size = (train.len() + cfg.threads - 1) / cfg.threads.max(1);

    // Precompute diagonal Hessian / weighted visit counts across training samples ONCE.
    // Note: each sample has ~40 active correlated features, so multiplying diagonal count by
    // the feature multiplicity (or scaling step_size accordingly) guarantees smooth convergence.
    let (raw_cnt_pat, raw_cnt_sca) = {
        let partials: Vec<(Vec<f32>, [[f32; NUM_SCALARS]; NUM_PHASES])> = thread::scope(|scope| {
            let mut handles = Vec::new();
            for chunk in train.chunks(chunk_size.max(1)) {
                handles.push(scope.spawn(move || {
                    let mut cp = vec![0.0f32; total_p];
                    let mut cs = [[0.0f32; NUM_SCALARS]; NUM_PHASES];
                    for s in chunk {
                        let p0 = s.p0 as usize;
                        let p1 = p0 + 1;
                        let a0 = (s.w0 as f32) / 12.0;
                        let a1 = 1.0 - a0;
                        let a0_sq = a0 * a0;
                        let a1_sq = a1 * a1;

                        let s0_sq = (s.scalars[0] as f32).powi(2);
                        let s1_sq = (s.scalars[1] as f32).powi(2);
                        cs[p0][0] += a0_sq * s0_sq;
                        cs[p0][1] += a0_sq * s1_sq;
                        cs[p1][0] += a1_sq * s0_sq;
                        cs[p1][1] += a1_sq * s1_sq;

                        let base0 = p0 * PHASE_PATTERN_LEN;
                        let base1 = p1 * PHASE_PATTERN_LEN;
                        for &idx in &s.indices {
                            let i = idx as usize;
                            cp[base0 + i] += a0_sq;
                            cp[base1 + i] += a1_sq;
                        }
                    }
                    (cp, cs)
                }));
            }
            handles
                .into_iter()
                .map(|h| h.join().expect("count worker panicked"))
                .collect()
        });

        let mut cp = vec![0.0f32; total_p];
        let mut cs = [[0.0f32; NUM_SCALARS]; NUM_PHASES];
        for (p_part, s_part) in partials {
            for i in 0..total_p {
                cp[i] += p_part[i];
            }
            for p in 0..NUM_PHASES {
                for k in 0..NUM_SCALARS {
                    cs[p][k] += s_part[p][k];
                }
            }
        }
        (cp, cs)
    };

    // Symmetrize counts across the 4-element dihedral/color orbit so denominator matches symmetrized grad.
    let mut cnt_pat = vec![0.0f32; total_p];
    for p in 0..NUM_PHASES {
        let base = p * PHASE_PATTERN_LEN;
        for i in 0..PHASE_PATTERN_LEN {
            let mi = mirror[i];
            let ii = invert[i];
            let mii = mirror[ii];
            cnt_pat[base + i] =
                raw_cnt_pat[base + i] + raw_cnt_pat[base + mi] + raw_cnt_pat[base + ii] + raw_cnt_pat[base + mii];
        }
    }

    let mut best_pat = w_pat.clone();
    let mut best_sca = w_sca;
    let (mut best_val_rmse, mut best_val_mae) = eval_rmse(val, &w_pat, &w_sca, cfg.threads);

    // Momentum buffers for fast convergence on diagonally preconditioned Ridge-Newton steps.
    let mut vel_pat = vec![0.0f32; total_p];
    let mut vel_sca = [[0.0f32; NUM_SCALARS]; NUM_PHASES];
    let momentum = 0.70f32;

    let mut grad_pat = vec![0.0f32; total_p];
    let mut sym_grad_pat = vec![0.0f32; total_p];

    // Effective step damped by active feature count (~40 overlapping patterns per board).
    let base_lr = cfg.step_size / (NUM_PATTERN_INSTANCES as f32 + 2.0);

    for epoch in 1..=cfg.epochs {
        let partials: Vec<(Vec<f32>, [[f32; NUM_SCALARS]; NUM_PHASES])> = thread::scope(|scope| {
            let w_pat_ref = &w_pat;
            let w_sca_ref = &w_sca;
            let mut handles = Vec::new();
            for chunk in train.chunks(chunk_size.max(1)) {
                handles.push(scope.spawn(move || {
                    let mut gp = vec![0.0f32; total_p];
                    let mut gs = [[0.0f32; NUM_SCALARS]; NUM_PHASES];
                    for s in chunk {
                        let pred = sample_pred(s, w_pat_ref, w_sca_ref);
                        let err = pred - s.target_diff;

                        let p0 = s.p0 as usize;
                        let p1 = p0 + 1;
                        let a0 = (s.w0 as f32) / 12.0;
                        let a1 = 1.0 - a0;

                        let g0 = err * a0;
                        let g1 = err * a1;

                        gs[p0][0] += g0 * s.scalars[0] as f32;
                        gs[p0][1] += g0 * s.scalars[1] as f32;
                        gs[p1][0] += g1 * s.scalars[0] as f32;
                        gs[p1][1] += g1 * s.scalars[1] as f32;

                        let base0 = p0 * PHASE_PATTERN_LEN;
                        let base1 = p1 * PHASE_PATTERN_LEN;
                        for &idx in &s.indices {
                            let i = idx as usize;
                            gp[base0 + i] += g0;
                            gp[base1 + i] += g1;
                        }
                    }
                    (gp, gs)
                }));
            }
            handles
                .into_iter()
                .map(|h| h.join().expect("grad worker panicked"))
                .collect()
        });

        grad_pat.fill(0.0);
        let mut grad_sca = [[0.0f32; NUM_SCALARS]; NUM_PHASES];
        for (gp, gs) in partials {
            for i in 0..total_p {
                grad_pat[i] += gp[i];
            }
            for p in 0..NUM_PHASES {
                for k in 0..NUM_SCALARS {
                    grad_sca[p][k] += gs[p][k];
                }
            }
        }

        // Symmetrize raw error sums over the 4-element orbit (preserving sum scale to match `cnt_pat`).
        for p in 0..NUM_PHASES {
            let base = p * PHASE_PATTERN_LEN;
            for i in 0..PHASE_PATTERN_LEN {
                let mi = mirror[i];
                let ii = invert[i];
                let mii = mirror[ii];
                sym_grad_pat[base + i] = grad_pat[base + i] + grad_pat[base + mi]
                    - grad_pat[base + ii]
                    - grad_pat[base + mii];
            }
        }

        // Cosine decay on step size.
        let progress = (epoch - 1) as f32 / cfg.epochs.max(1) as f32;
        let lr = base_lr * (0.1 + 0.9 * 0.5 * (1.0 + (std::f32::consts::PI * progress).cos()));

        // Diagonally preconditioned Ridge-Newton update with Bayesian visit-count prior + smoothness!
        for p in 0..NUM_PHASES {
            let base = p * PHASE_PATTERN_LEN;
            for i in 0..PHASE_PATTERN_LEN {
                let idx = base + i;
                let c = cnt_pat[idx];
                if c == 0.0 && w_pat[idx] == 0.0 {
                    continue;
                }
                let mut g = sym_grad_pat[idx] + cfg.l2 * w_pat[idx];
                let mut smooth_h = 0.0f32;
                if p > 0 {
                    g += cfg.smooth * (w_pat[idx] - w_pat[idx - PHASE_PATTERN_LEN]);
                    smooth_h += cfg.smooth;
                }
                if p + 1 < NUM_PHASES {
                    g += cfg.smooth * (w_pat[idx] - w_pat[idx + PHASE_PATTERN_LEN]);
                    smooth_h += cfg.smooth;
                }
                // Denominator includes `prior_count` so rare patterns shrink cleanly toward 0.
                let step = g / (c + cfg.prior_count + cfg.l2 + smooth_h);
                vel_pat[idx] = momentum * vel_pat[idx] + lr * step;
                w_pat[idx] -= vel_pat[idx];
            }

            for k in 0..NUM_SCALARS {
                let c = raw_cnt_sca[p][k];
                let mut g = grad_sca[p][k] + cfg.l2 * w_sca[p][k];
                let mut smooth_h = 0.0f32;
                if p > 0 {
                    g += cfg.smooth * (w_sca[p][k] - w_sca[p - 1][k]);
                    smooth_h += cfg.smooth;
                }
                if p + 1 < NUM_PHASES {
                    g += cfg.smooth * (w_sca[p][k] - w_sca[p + 1][k]);
                    smooth_h += cfg.smooth;
                }
                let step = g / (c + cfg.prior_count + cfg.l2 + smooth_h);
                vel_sca[p][k] = momentum * vel_sca[p][k] + lr * step;
                w_sca[p][k] -= vel_sca[p][k];
            }
        }

        if epoch % 10 == 0 || epoch == cfg.epochs {
            let (val_rmse, val_mae) = eval_rmse(val, &w_pat, &w_sca, cfg.threads);
            if val_rmse < best_val_rmse {
                best_val_rmse = val_rmse;
                best_val_mae = val_mae;
                best_pat.copy_from_slice(&w_pat);
                best_sca = w_sca;
            }
        }
    }

    (best_pat, best_sca, best_val_rmse, best_val_mae)
}

fn quantize_evaluator(
    w_pat: &[f32],
    w_sca: &[[f32; NUM_SCALARS]; NUM_PHASES],
    scale: f32,
) -> PatternEvaluator {
    let patterns: Vec<i16> = w_pat
        .iter()
        .map(|&v| (v * scale).round().clamp(i16::MIN as f32, i16::MAX as f32) as i16)
        .collect();
    let mut scalars = [[0i32; NUM_SCALARS]; NUM_PHASES];
    for p in 0..NUM_PHASES {
        for k in 0..NUM_SCALARS {
            scalars[p][k] = (w_sca[p][k] * scale).round() as i32;
        }
    }
    PatternEvaluator::from_tables(patterns, scalars)
}

fn parse_args() -> Result<Option<TunePatternConfig>, String> {
    let mut cfg = TunePatternConfig::default();
    let mut args = env::args().skip(1);

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("Reversi Logistello/Edax Pattern-Table Trainer (Exact Disc-Diff Ridge-Newton)");
                println!("Options: --games <N> --generations <G> --depth <D> --endgame <E> --epochs <E> --step <F> --prior <F> --l2 <F> --smooth <F> --seed <S> --threads <T> --out <PATH>");
                return Ok(None);
            }
            "--games" => cfg.games_per_gen = args.next().ok_or("Missing --games")?.parse().map_err(|_| "Bad --games")?,
            "--generations" => cfg.generations = args.next().ok_or("Missing --generations")?.parse().map_err(|_| "Bad --generations")?,
            "--depth" => cfg.depth = args.next().ok_or("Missing --depth")?.parse().map_err(|_| "Bad --depth")?,
            "--endgame" => cfg.endgame = args.next().ok_or("Missing --endgame")?.parse().map_err(|_| "Bad --endgame")?,
            "--epochs" => cfg.epochs = args.next().ok_or("Missing --epochs")?.parse().map_err(|_| "Bad --epochs")?,
            "--step" => cfg.step_size = args.next().ok_or("Missing --step")?.parse().map_err(|_| "Bad --step")?,
            "--prior" => cfg.prior_count = args.next().ok_or("Missing --prior")?.parse().map_err(|_| "Bad --prior")?,
            "--l2" => cfg.l2 = args.next().ok_or("Missing --l2")?.parse().map_err(|_| "Bad --l2")?,
            "--smooth" => cfg.smooth = args.next().ok_or("Missing --smooth")?.parse().map_err(|_| "Bad --smooth")?,
            "--seed" => cfg.seed = args.next().ok_or("Missing --seed")?.parse().map_err(|_| "Bad --seed")?,
            "--threads" => cfg.threads = args.next().ok_or("Missing --threads")?.parse().map_err(|_| "Bad --threads")?,
            "--out" => cfg.out_path = args.next().ok_or("Missing --out")?,
            other => return Err(format!("Unknown argument '{}'", other)),
        }
    }

    Ok(Some(cfg))
}

fn main() {
    let cfg = match parse_args() {
        Ok(Some(c)) => c,
        Ok(None) => return,
        Err(e) => {
            eprintln!("Error: {}", e);
            std::process::exit(2);
        }
    };

    println!(
        "Pattern Ridge-Newton Trainer: {} gens x {} games (d={}, eg={}, {} epochs, prior={:.0}, {} threads)",
        cfg.generations, cfg.games_per_gen, cfg.depth, cfg.endgame, cfg.epochs, cfg.prior_count, cfg.threads
    );

    let (mirror, invert) = build_symmetry_maps();
    let total_start = Instant::now();

    let mut cur_pat = vec![0.0f32; NUM_PHASES * PHASE_PATTERN_LEN];
    let mut cur_sca = [[0.0f32; NUM_SCALARS]; NUM_PHASES];
    let mut cur_eval = PatternEvaluator::zeros();

    let mut prev_train: Vec<PatternSample> = Vec::new();
    let mut prev_val: Vec<PatternSample> = Vec::new();

    for gen in 0..cfg.generations {
        let sp_start = Instant::now();
        let (new_train, new_val) = if gen == 0 {
            let v2 = EvalWeights::v2_texel();
            generate_games(&v2, &cfg, gen)
        } else {
            generate_games(&cur_eval, &cfg, gen)
        };
        let sp_secs = sp_start.elapsed().as_secs_f64();

        let mut train = Vec::with_capacity(prev_train.len() + new_train.len());
        train.extend_from_slice(&prev_train);
        train.extend_from_slice(&new_train);

        let mut val = Vec::with_capacity(prev_val.len() + new_val.len());
        val.extend_from_slice(&prev_val);
        val.extend_from_slice(&new_val);

        let tr_start = Instant::now();
        let (best_pat, best_sca, val_rmse, val_mae) =
            train_patterns(&train, &val, &cur_pat, &cur_sca, &mirror, &invert, &cfg);
        let tr_secs = tr_start.elapsed().as_secs_f64();

        cur_pat = best_pat;
        cur_sca = best_sca;
        cur_eval = quantize_evaluator(&cur_pat, &cur_sca, cfg.export_scale);

        println!(
            "Gen {}/{}: {} train / {} val samples ({:.2}s self-play, {:.2}s Ridge-Newton) | val RMSE {:.3} discs | val MAE {:.3} discs",
            gen + 1,
            cfg.generations,
            train.len(),
            val.len(),
            sp_secs,
            tr_secs,
            val_rmse,
            val_mae
        );

        prev_train = new_train;
        prev_val = new_val;
    }

    let bytes = cur_eval.to_bytes();
    if let Some(parent) = Path::new(&cfg.out_path).parent() {
        fs::create_dir_all(parent).expect("failed to create output directory");
    }
    fs::write(&cfg.out_path, &bytes).expect("failed to write pattern weights file");

    println!(
        "\nCompleted in {:.2}s wall. Wrote {} bytes ({:.1} KB) to {}",
        total_start.elapsed().as_secs_f64(),
        bytes.len(),
        bytes.len() as f64 / 1024.0,
        cfg.out_path
    );
    println!("Learned scalar weights (mobility, parity) in discs:");
    for p in 0..NUM_PHASES {
        println!(
            "  Phase {}: mob={:+.3} discs, parity={:+.3} discs",
            p, cur_sca[p][0], cur_sca[p][1],
        );
    }
}
