# Reversi / Ollehto in Rust

A modular Reversi & Ollehto engine, interactive terminal client, and pluggable AI sandbox written in Rust.

## Workspace Structure

- `crates/reversi-core` — Presentation-agnostic core rules and board engine (`reversi_core`) supporting both **Ollehto** and classic **Reversi**.
- `crates/reversi-ai` — Pluggable AI trait (`AiPlayer`), registry (`AiKind`), fast two-`u64` bitboard engine (`BitboardState`), and AI implementations (`reversi_ai`).
- `crates/reversi-cli` — Interactive terminal client (`reversi-cli`) supporting hot-seat play, Human vs. AI, AI vs. AI, and live mid-game AI switching.
- `crates/reversi-bench` — Parallel arena match runner (`arena`), scalar Texel tuner (`tune`), and Logistello/Edax pattern-table trainer (`tune_patterns`).

## Game Modes

Game mode is chosen at startup (or when starting a new game) and **cannot be changed mid-game**:

- **`ollehto`** *(default)* — Pre-populated diagonal cross in the center 2×2 (`D4/E5` White, `E4/D5` Black); Black moves first; shared 64-disc pool.
- **`reversi`** — Classic 1883 Reversi opening: starts with an empty board where Black and White alternate placing the first 4 discs freely inside the center 2×2 (allowing either a diagonal or parallel setup) before standard capturing play begins.

## Current Features

### Console Client (`reversi-cli`)
- In-place terminal rendering with crisp hollow/filled discs (`●` Black, `○` White), dimmed Unicode box-drawing grid lines, legal-move dots (`·`), and bracketed last-move highlights (`[●]` / `[○]`).
- Defaults to **Ollehto** **Human vs. Human** hot-seating, or launch with `-m/--mode`, `-b/--black`, and `-w/--white`.
- Switch either or both players between Human and any registered AI at **any point during a game**.

### Available AI Modules (`reversi-ai`)
All AI modules support both **Ollehto** and **Reversi**:
- **`random` (`RandomAi`)** — *Random*: uniformly random legal move baseline.
- **`v0` (`V0HeuristicAi`)** — *Pothelo Heuristic*: bug-fixed extraction of the original 2002 C 1-ply heuristic (8×8 positional weight matrix + opponent opportunity minimization + uniform random tie-breaking).
- **`v1` (`V1NegamaxAi`)** — *Bitboard Negamax*: two-`u64` bitboard Negamax with Alpha-Beta pruning, Iterative Deepening, Transposition Table, move ordering, exact endgame solver (12 empty squares), and hand-tuned phase-interpolated integer evaluation.
- **`v2` (`V2TexelAi`)** — *Texel-Tuned Negamax*: same bitboard search engine as `v1`, using phase-interpolated heuristic weights trained via 4 generations of parallel self-play (`40,000` depth-5 exact-endgame games) and Texel tuning.
- **`v3` (`V3PatternsAi`)** — *Pattern-Table Negamax*: Logistello/Edax-style base-3 pattern evaluator (38 overlapping row, column, diagonal, and 3×3 corner lookups + mobility/parity across 6 interpolated phases, 653 KB compiled-in table) trained via 5 generations of parallel self-play (`125,000` exact-endgame games across both Ollehto diagonal and Reversi parallel starts) and diagonally preconditioned disc-differential Ridge-Newton.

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
cargo run                              # Ollehto, Human vs. Human (hot-seat)
cargo run -- -w v3                     # Ollehto, Human (Black) vs. v3 AI (White)
cargo run -- --mode reversi -w v3      # Classic Reversi, Human (Black) vs. v3 AI (White)
cargo run -- -b v2 -w v3               # AI vs. AI watch mode
cargo run -- --list-ais                # List registered AI modules
```

Run head-to-head AI benchmarks or a full round-robin crosstable with `arena`, or train new weights with `tune` / `tune_patterns`:
```bash
cargo run --release -p reversi-bench --bin arena -- --mode ollehto --p1 v3 --p2 v2 --games 1000 --depth 6
cargo run --release -p reversi-bench --bin arena -- --mode ollehto --round-robin --games 1000 --depth 6 --endgame 12
cargo run --release -p reversi-bench --bin arena -- --mode reversi --round-robin --games 1000 --depth 6 --endgame 12 --opening-plies 8
cargo run --release -p reversi-bench --bin tune -- --games 10000 --generations 4 --depth 5 --endgame 12
cargo run --release -p reversi-bench --bin tune_patterns -- --games 25000 --generations 5 --depth 4 --endgame 12
```

### In-Game Commands

| Command | Action |
| :--- | :--- |
| `C4` (or `A1`–`H8`) | Play a move at the given coordinate (`D4`–`E5` during Reversi opening placement) |
| `ai` | List all available AI modules and usage |
| `ai <w\|b\|both> <human\|ID>` | Switch White, Black, or both players mid-game (e.g. `ai w v3`, `ai w human`) |
| `hint [ID]` | Ask an AI (defaults to `v3`) for a suggested move without playing it |
| `new` / `restart` | Start a new game in the current mode (keeping player controllers) |
| `new <ollehto\|reversi>` | Start a new game in the specified mode (mode cannot be changed mid-game) |
| `Enter` / `run` | In AI vs. AI mode: step one move (`Enter`) or finish automatically (`run`) |
| `help` / `?` | Show command help |
| `q` / `quit` | Exit |

---

## Benchmarks

All arena matches use color-swapped pairs on identical randomized openings (`seed = 42`, `--release`, 24-thread CPU).

### Step Progression Benchmarks (Ollehto)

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
| Step 4 | `v3` (5ms/move) vs. `v2` (5ms/move) | 200 | 120 - 7 - 73 | 61.8% | +83.2 | +5.09 | Equal wall-clock budget (avg depth 7.02 @ **7.24M NPS** vs. 7.36 @ 9.23M NPS) |

### Full Round-Robin Crosstable — **Ollehto** (1,000 Games/Pair = 10,000 Games)

`arena --mode ollehto --round-robin --games 1000 --depth 6 --endgame 12 --opening-plies 4 --seed 42` (`21.00s` wall on 24 threads).  
Each cell (lower triangle) shows **`W-D-L (Elo)`** from the **row player's** perspective:

| Row \ Col | `random` | `v0` | `v1` | `v2` | Total (4,000 games) |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **`random`** | — | | | | 57-17-3926 (1.6%) |
| **`v0`** | 927-16-57 (+463.2) | — | | | 938-18-3044 (23.7%) |
| **`v1`** | 1000-0-0 (+inf) | 999-0-1 (+1199.8) | — | | 2416-56-1528 (61.1%) |
| **`v2`** | 999-1-0 (+1320.3) | 988-2-10 (+781.5) | 684-21-295 (+142.7) | — | 2920-47-1033 (73.6%) |
| **`v3`** | 1000-0-0 (+inf) | 1000-0-0 (+inf) | 843-35-122 (+316.1) | 728-23-249 (+181.3) | 3571-58-371 (90.0%) |

### Full Round-Robin Crosstable — **Reversi** (1,000 Games/Pair = 10,000 Games)

`arena --mode reversi --round-robin --games 1000 --depth 6 --endgame 12 --opening-plies 8 --seed 42` (`21.23s` wall on 24 threads; 4 free center 2×2 placements + 4 random capturing plies):

| Row \ Col | `random` | `v0` | `v1` | `v2` | Total (4,000 games) |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **`random`** | — | | | | 47-10-3943 (1.3%) |
| **`v0`** | 943-10-47 (+504.3) | — | | | 958-10-3032 (24.1%) |
| **`v1`** | 1000-0-0 (+inf) | 996-0-4 (+958.5) | — | | 2398-59-1543 (60.7%) |
| **`v2`** | 1000-0-0 (+inf) | 989-0-11 (+781.5) | 701-27-272 (+159.4) | — | 2941-40-1019 (74.0%) |
| **`v3`** | 1000-0-0 (+inf) | 1000-0-0 (+inf) | 838-32-130 (+306.8) | 736-13-251 (+184.0) | 3574-45-381 (89.9%) |

---

## TODO / AI Roadmap

Planned step-by-step progression from the `v0` heuristic baseline to search-based and trained AIs:

### Step 1: Bitboard Engine & Arena Harness
- [x] Add two-`u64` (`me`, `opp`) `BitboardState` in `reversi-ai` with branchless 8-direction shift-and-mask legal move generation, disc flipping, forced pass/terminal handling, and fast non-symmetric 64-bit hashing.
- [x] Verify bitboard correctness with canonical Ollehto Perft tests (depths 1–7: `4`, `12`, `56`, `244`, `1,396`, `8,200`, `55,092`) and randomized fuzz equivalence tests against `reversi-core::Game` (both Ollehto and Reversi modes).
- [x] Create `crates/reversi-bench` with a parallel `arena` match runner (swapped colors per opening pair, randomized opening plies, W/D/L, Elo estimate, avg disc margin, and throughput metrics).
- [x] Record baseline `arena` win rates for `v0` against `random` and itself.

### Step 2: `v1` AI — Bitboard Negamax + Alpha-Beta + Exact Endgame Solver (Hand-Tuned)
- [x] Implement Negamax with Alpha-Beta pruning, Iterative Deepening (with safe abort returning the last completed depth), fixed-size Transposition Table (with bound flags and clean separation between midgame heuristic entries and exact endgame solves), and move ordering (TT move → corners → safe edges → interior → empty-corner C/X squares).
- [x] Implement an exact endgame solver for the final empty squares (default 12 empty squares) using fastest-first (least opponent mobility) move ordering, verified against brute-force minimax.
- [x] Parameterize heuristic features in integer arithmetic (`i32`) with smooth linear phase interpolation across game stages: mobility, potential mobility, corners, vacant-corner X/C squares, safe/anchored edges, frontier discs, parity, and disc count.
- [x] Register as `v1` in `AiKind` and benchmark `v1` vs. `v0` in `arena` (**10.58M** single-threaded NPS in `--release`, **+1008.6 Elo** vs. `v0` over 1,000 games).

### Step 3: `v2` AI — Parallel Self-Play & Texel-Tuned Heuristics
- [x] Add a `tune` binary in `crates/reversi-bench` that generates diverse self-play games in parallel across all CPU cores (`std::thread::scope`) with randomized 4–10 ply openings and exact 12-empty endgame finishes so outcome labels reflect ground truth.
- [x] Implement Texel tuning (parallel full-batch Adam logistic MSE with L2 + adjacent-phase smoothness regularization, cosine LR decay, and a game-level 90/10 train/validation split) over 4 iterative self-play generations (`40,000` depth-5 games in `30.0s` wall).
- [x] Export learned weights as integer-scaled constants (`EvalWeights::v2_texel()`) in `reversi-ai`, register as `v2`, and verify `v2` beats `v1` in `arena` (**+148.0 Elo** at depth 6 over 1,000 games; **+222.4 Elo** at depth 7).

### Step 4: `v3` AI — Pattern-Table Evaluator (Logistello / Edax Style)
- [x] Generalize `Searcher<E: Evaluator>` to plug in zero-cost evaluators (`EvalWeights`, `PatternEvaluator`, future NNUE).
- [x] Implement base-3 pattern extraction (`patterns.rs`) covering 10 families / 38 overlapping instances per board (`Edge8`, `Row2`, `Row3`, `Row4`, `Diag8..Diag4`, `Corner3x3`) plus mobility & parity across 6 interpolated phases, verified against naive coordinate extraction and dihedral/color-inversion symmetries.
- [x] Implement `tune_patterns` using parallel self-play (`125,000` exact-endgame games across 5 generations in `64.3s` wall, 50% Ollehto + 50% Reversi starts) and diagonally preconditioned disc-differential Ridge-Newton with 4× symmetry tying and Bayesian visit-count shrinkage (`val RMSE 18.30 → 15.04 discs`).
- [x] Embed the compact 653 KB binary table (`v3_patterns.bin`), register `v3` in `AiKind`, and verify in `arena` (**+181.3 Elo** vs. `v2` in Ollehto, **+184.0 Elo** vs. `v2` in Reversi, **1000–0** vs. `v0` in both modes).

### Step 5 (Optional): `v4` AI — GPU-Trained NNUE Evaluator
- [ ] Use the fast multi-core bitboard engine (`v3`) to generate 1M+ endgame-solved positions.
- [ ] Train a compact NNUE evaluator on GPU (e.g. RTX 2080 Ti via Rust `burn`/`wgpu` or a PyTorch CUDA trainer configured in `devenv.nix`).
- [ ] Export quantized (`i16`/`i8`) weights back into pure Rust for fast CPU inference inside `Searcher<NnueEvaluator>` with zero runtime GPU dependency (also compact enough for Playdate!).

### Step 6 (Optional): `v5` AI — GPU AlphaZero-Style ResNet + Batched MCTS
- [ ] Train an 8×8 policy + value CNN/ResNet via self-play MCTS with batched GPU inference on the RTX 2080 Ti, exposing a distinct non-Alpha-Beta opponent in `AiKind`.
