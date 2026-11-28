# Reversi in Rust

A modular Reversi (Othello) engine, interactive terminal client, and pluggable AI sandbox written in Rust.

## Workspace Structure

- `crates/reversi-core` — Presentation-agnostic core Reversi rules and board engine (`reversi_core`).
- `crates/reversi-ai` — Pluggable AI trait (`AiPlayer`), registry (`AiKind`), fast two-`u64` bitboard engine (`BitboardState`), and AI implementations (`reversi_ai`).
- `crates/reversi-cli` — Interactive terminal client (`reversi-cli`) supporting hot-seat play, Human vs. AI, AI vs. AI, and live mid-game AI switching.
- `crates/reversi-bench` — Parallel arena match runner (`arena`), scalar Texel tuner (`tune`), and Logistello/Edax pattern-table trainer (`tune_patterns`).

## Current Features

### Console Client (`reversi-cli`)
- In-place terminal rendering with crisp hollow/filled discs (`○` White, `●` Black), dimmed Unicode box-drawing grid lines, legal-move dots (`·`), and bracketed last-move highlights (`[○]` / `[●]`).
- Defaults to **Human vs. Human** hot-seating, or launch directly against an AI via CLI flags (`-w` / `-b`).
- Switch either or both players between Human and any registered AI at **any point during a game**.

### Available AI Modules (`reversi-ai`)
- **`random` (`RandomAi`)** — *Random*: uniformly random legal move baseline.
- **`v0` (`V0HeuristicAi`)** — *Pothelo Heuristic*: bug-fixed extraction of the original 2002 C 1-ply heuristic (8×8 positional weight matrix + opponent opportunity minimization + uniform random tie-breaking).
- **`v1` (`V1NegamaxAi`)** — *Bitboard Negamax*: two-`u64` bitboard Negamax with Alpha-Beta pruning, Iterative Deepening, Transposition Table, move ordering, exact endgame solver (12 empty squares), and hand-tuned phase-interpolated integer evaluation.
- **`v2` (`V2TexelAi`)** — *Texel-Tuned Negamax*: same bitboard search engine as `v1`, using phase-interpolated heuristic weights trained via 4 generations of parallel self-play (`40,000` depth-5 exact-endgame games) and Texel tuning.
- **`v3` (`V3PatternsAi`)** — *Pattern-Table Negamax*: Logistello/Edax-style base-3 pattern evaluator (38 overlapping row, column, diagonal, and 3×3 corner lookups + mobility/parity across 6 interpolated phases, 653 KB compiled-in table) trained via 5 generations of parallel self-play (`125,000` exact-endgame games) and diagonally preconditioned disc-differential Ridge-Newton.

## Environment Setup

### mise

This project includes a `mise.toml` for managing the Rust toolchain. With [mise](https://mise.jdx.dev/) installed, run:
```bash
mise install
```

### devenv (Nix)

This project also has Nix support via [devenv](https://devenv.sh/):
```bash
devenv shell
```

## Usage

Run the test suite across all workspace crates:
```bash
cargo test --workspace
```

Play in the terminal:
```bash
cargo run                     # Human vs. Human (hot-seat)
cargo run -- -b v0            # Human (White) vs. v0 AI (Black)
cargo run -- -w v0 -b v0      # AI vs. AI watch mode
cargo run -- --list-ais       # List registered AI modules
```

Run head-to-head AI benchmarks or a full round-robin crosstable with `arena`, or train new weights with `tune` / `tune_patterns`:
```bash
cargo run --release -p reversi-bench --bin arena -- --p1 v3 --p2 v2 --games 1000 --depth 6
cargo run --release -p reversi-bench --bin arena -- --round-robin --games 1000 --depth 6 --endgame 12
cargo run --release -p reversi-bench --bin tune -- --games 10000 --generations 4 --depth 5 --endgame 12
cargo run --release -p reversi-bench --bin tune_patterns -- --games 25000 --generations 5 --depth 4 --endgame 12
```

### In-Game Commands

| Command | Action |
| :--- | :--- |
| `C4` (or `A1`–`H8`) | Play a move at the given coordinate |
| `ai` | List all available AI modules and usage |
| `ai <w\|b\|both> <human\|ID>` | Switch White, Black, or both players mid-game (e.g. `ai b v0`, `ai b human`) |
| `hint [ID]` | Ask an AI for a suggested move without playing it |
| `new` / `restart` | Start a new game keeping current player controllers |
| `Enter` / `run` | In AI vs. AI mode: step one move (`Enter`) or finish automatically (`run`) |
| `help` / `?` | Show command help |
| `q` / `quit` | Exit |

---

## Benchmarks

All arena matches use color-swapped pairs on identical randomized 4-ply openings (`seed = 42`, `--release`, 24-thread CPU).

| Step | Matchup (P1 vs. P2) | Games | W - D - L | P1 Score | Est. Elo | Avg Margin | Notes |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :--- |
| Step 1 | `v0` vs. `random` | 200 | 186 - 5 - 9 | 94.2% | +485.8 | +23.34 | `0.02s` wall (12,213 games/s) |
| Step 1 | `v0` vs. `v0` | 200 | 91 - 2 - 107 | 46.0% | -27.9 | -0.88 | Sanity check (within ±50 Elo 95% CI at N=200) |
| Step 2 | `v1` (d=2, eg=0) vs. `v0` | 400 | 326 - 2 - 72 | 81.8% | +260.5 | +23.29 | Apples-to-apples 2-ply comparison (pure minimax + eval gain) |
| Step 2 | `v1` (d=6, eg=12) vs. `v0` | 1000 | 997 - 0 - 3 | 99.7% | +1008.6 | +52.52 | `1.27s` wall (787 games/s, 6.14M NPS/thread, 21.4% exact solves) |
| Step 2 | `v1` (d=6, eg=12) vs. `random` | 200 | 200 - 0 - 0 | 100.0% | +inf | +55.70 | `0.38s` wall (525 games/s, 5.93M NPS/thread, 22.1% exact solves) |
| Step 2 | `v1` (d=7, eg=12, 1 thread) vs. `v0` | 20 | 20 - 0 - 0 | 100.0% | +inf | +55.00 | Single-threaded throughput check: **10.58M NPS** (avg depth 6.78) |
| Step 3 | `v2` (d=6, eg=12) vs. `v1` | 1000 | 691 - 20 - 289 | 70.1% | +148.0 | +10.49 | `2.57s` wall; same search engine, pure Texel-tuned weight gain |
| Step 3 | `v2` (d=7, eg=12) vs. `v1` | 200 | 147 - 19 - 34 | 78.2% | +222.4 | +12.72 | `1.73s` wall (5.20M NPS/thread, 21.0% exact solves vs. 13.0%) |
| Step 3 | `v2` (d=6, eg=12) vs. `v0` | 1000 | 987 - 0 - 13 | 98.7% | +752.1 | +50.32 | `1.26s` wall (796 games/s, 6.50M NPS/thread) |
| Step 4 | `v3` (d=6, eg=12) vs. `v2` | 1000 | 717 - 16 - 267 | 72.5% | +168.4 | +11.27 | `3.52s` wall (3.84M NPS/thread; 356W/361B symmetric) |
| Step 4 | `v3` (5ms/move) vs. `v2` (5ms/move) | 200 | 120 - 7 - 73 | 61.8% | +83.2 | +5.09 | Equal wall-clock budget (avg depth 7.02 @ **7.24M NPS** vs. 7.36 @ 9.23M NPS) |
| Step 4 | `v3` (d=6, eg=12) vs. `v1` | 1000 | 861 - 16 - 123 | 86.9% | +328.7 | +18.38 | `3.80s` wall (20.6% exact solves vs. 12.0%) |
| Step 4 | `v3` (d=6, eg=12) vs. `v0` | 1000 | 1000 - 0 - 0 | 100.0% | +inf | +52.47 | `1.92s` wall (522 games/s, zero losses in 1,000 games) |

### Full Round-Robin Crosstable (1,000 Games per Pair = 10,000 Games)

`cargo run --release -p reversi-bench --bin arena -- --round-robin --games 1000 --depth 6 --endgame 12 --opening-plies 4 --seed 42` (`20.42s` wall on 24 threads).  
Each cell (lower triangle) shows **`W-D-L (Elo)`** from the **row player's** perspective:

| Row \ Col | `random` | `v0` | `v1` | `v2` | Total (4,000 games) |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **`random`** | — | | | | 54-16-3930 (1.6%) |
| **`v0`** | 930-16-54 (+471.9) | — | | | 940-16-3044 (23.7%) |
| **`v1`** | 1000-0-0 (+inf) | 999-0-1 (+1199.8) | — | | 2438-28-1534 (61.3%) |
| **`v2`** | 1000-0-0 (+inf) | 991-0-9 (+816.7) | 684-21-295 (+142.7) | — | 2945-35-1020 (74.1%) |
| **`v3`** | 1000-0-0 (+inf) | 1000-0-0 (+inf) | 849-7-144 (+304.8) | 716-14-270 (+166.7) | 3565-21-414 (89.4%) |

---

## TODO / AI Roadmap

Planned step-by-step progression from the `v0` heuristic baseline to search-based and trained AIs:

### Step 1: Bitboard Engine & Arena Harness
- [x] Add two-`u64` (`me`, `opp`) `BitboardState` in `reversi-ai` with branchless 8-direction shift-and-mask legal move generation, disc flipping, forced pass/terminal handling, and fast non-symmetric 64-bit hashing.
- [x] Verify bitboard correctness with canonical Othello Perft tests (depths 1–7: `4`, `12`, `56`, `244`, `1,396`, `8,200`, `55,092`) and randomized fuzz equivalence tests against `reversi-core::Game`.
- [x] Create `crates/reversi-bench` with a parallel `arena` match runner (swapped colors per opening pair, randomized opening plies, W/D/L, Elo estimate, avg disc margin, and throughput metrics).
- [x] Record baseline `arena` win rates for `v0` (200 games, 4 opening plies, seed 42):
  - `v0` vs. `random`: **186W - 5D - 9L (94.2%, +485.8 Elo, +23.34 avg disc margin)**
  - `v0` vs. `v0`: **91W - 2D - 107L (46.0%, -0.88 avg disc margin)**

### Step 2: `v1` AI — Bitboard Negamax + Alpha-Beta + Exact Endgame Solver (Hand-Tuned)
- [x] Implement Negamax with Alpha-Beta pruning, Iterative Deepening (with safe abort returning the last completed depth), fixed-size Transposition Table (with bound flags and clean separation between midgame heuristic entries and exact endgame solves), and move ordering (TT move → corners → safe edges → interior → empty-corner C/X squares).
- [x] Implement an exact endgame solver for the final empty squares (default 12 empty squares) using fastest-first (least opponent mobility) move ordering, verified against brute-force minimax.
- [x] Parameterize heuristic features in integer arithmetic (`i32`) with smooth linear phase interpolation across game stages: mobility, potential mobility, corners, vacant-corner X/C squares, safe/anchored edges, frontier discs, parity, and disc count.
- [x] Register as `v1` in `AiKind` and benchmark `v1` vs. `v0` in `arena` (**10.58M** single-threaded NPS in `--release`, 997–3 / **+1008.6 Elo** vs. `v0` over 1,000 games).

### Step 3: `v2` AI — Parallel Self-Play & Texel-Tuned Heuristics
- [x] Add a `tune` binary in `crates/reversi-bench` that generates diverse self-play games in parallel across all CPU cores (`std::thread::scope`) with randomized 4–10 ply openings and exact 12-empty endgame finishes so outcome labels reflect ground truth.
- [x] Implement Texel tuning (parallel full-batch Adam logistic MSE with L2 + adjacent-phase smoothness regularization, cosine LR decay, and a game-level 90/10 train/validation split) over 4 iterative self-play generations (`40,000` depth-5 games in `30.0s` wall).
- [x] Export learned weights as integer-scaled constants (`EvalWeights::v2_texel()`) in `reversi-ai`, register as `v2`, and verify `v2` beats `v1` in `arena` (**+148.0 Elo** at depth 6 over 1,000 games; **+222.4 Elo** at depth 7).

### Step 4: `v3` AI — Pattern-Table Evaluator (Logistello / Edax Style)
- [x] Generalize `Searcher<E: Evaluator>` to plug in zero-cost evaluators (`EvalWeights`, `PatternEvaluator`, future NNUE).
- [x] Implement base-3 pattern extraction (`patterns.rs`) covering 10 families / 38 overlapping instances per board (`Edge8`, `Row2`, `Row3`, `Row4`, `Diag8..Diag4`, `Corner3x3`) plus mobility & parity across 6 interpolated phases, verified against naive coordinate extraction and dihedral/color-inversion symmetries.
- [x] Implement `tune_patterns` using parallel self-play (`125,000` exact-endgame games across 5 generations in `63.2s` wall) and diagonally preconditioned disc-differential Ridge-Newton with 4× symmetry tying and Bayesian visit-count shrinkage (`val RMSE 17.67 → 14.82 discs`).
- [x] Embed the compact 653 KB binary table (`v3_patterns.bin`), register `v3` in `AiKind`, and verify in `arena` (**+168.4 Elo** vs. `v2` at depth 6, **+83.2 Elo** vs. `v2` at equal 5ms/move, **+328.7 Elo** vs. `v1`, **1000–0** vs. `v0`, **7.37M** single-threaded NPS).

### Step 5 (Optional): `v4` AI — GPU-Trained NNUE Evaluator
- [ ] Use the fast multi-core bitboard engine (`v3`) to generate 1M+ endgame-solved positions.
- [ ] Train a compact NNUE evaluator on GPU (e.g. RTX 2080 Ti via Rust `burn`/`wgpu` or a PyTorch CUDA trainer configured in `devenv.nix`).
- [ ] Export quantized (`i16`/`i8`) weights back into pure Rust for fast CPU inference inside `Searcher<NnueEvaluator>` with zero runtime GPU dependency.

### Step 6 (Optional): `v5` AI — GPU AlphaZero-Style ResNet + Batched MCTS
- [ ] Train an 8×8 policy + value CNN/ResNet via self-play MCTS with batched GPU inference on the RTX 2080 Ti, exposing a distinct non-Alpha-Beta opponent in `AiKind`.
