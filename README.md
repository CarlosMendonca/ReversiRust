# Reversi in Rust

A modular Reversi (Othello) engine, interactive terminal client, and pluggable AI sandbox written in Rust.

## Workspace Structure

- `crates/reversi-core` — Presentation-agnostic core Reversi rules and board engine (`reversi_core`).
- `crates/reversi-ai` — Pluggable AI trait (`AiPlayer`), registry (`AiKind`), fast two-`u64` bitboard engine (`BitboardState`), and AI implementations (`reversi_ai`).
- `crates/reversi-cli` — Interactive terminal client (`reversi-cli`) supporting hot-seat play, Human vs. AI, AI vs. AI, and live mid-game AI switching.
- `crates/reversi-bench` — Parallel arena match runner (`arena`) and parallel self-play Texel tuner (`tune`).

## Current Features

### Console Client (`reversi-cli`)
- In-place terminal rendering with crisp hollow/filled discs (`○` White, `●` Black), dimmed Unicode box-drawing grid lines, legal-move dots (`·`), and bracketed last-move highlights (`[○]` / `[●]`).
- Defaults to **Human vs. Human** hot-seating, or launch directly against an AI via CLI flags (`-w` / `-b`).
- Switch either or both players between Human and any registered AI at **any point during a game**.

### Available AI Modules (`reversi-ai`)
- **`v0` (`V0HeuristicAi`)** — *Pothelo Heuristic*: bug-fixed extraction of the original 2002 C 1-ply heuristic (8×8 positional weight matrix + opponent opportunity minimization + uniform random tie-breaking).
- **`v1` (`V1NegamaxAi`)** — *Bitboard Negamax*: two-`u64` bitboard Negamax with Alpha-Beta pruning, Iterative Deepening, Transposition Table, move ordering, exact endgame solver (12 empty squares), and hand-tuned phase-interpolated integer evaluation.
- **`v2` (`V2TexelAi`)** — *Texel-Tuned Negamax*: same bitboard search engine as `v1`, using phase-interpolated heuristic weights trained via 4 generations of parallel self-play (`40,000` depth-5 exact-endgame games) and Texel tuning.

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

Run head-to-head AI benchmarks with `arena` or train new weights with `tune`:
```bash
cargo run --release -p reversi-bench --bin arena -- --p1 v2 --p2 v1 --games 1000 --depth 6
cargo run --release -p reversi-bench --bin tune -- --games 10000 --generations 4 --depth 5 --endgame 12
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

### Step 4 (Optional): Pattern-Table Evaluator (Logistello / Edax Style)
- [ ] Replace or augment the small scalar feature set with base-3 edge, corner (3×3), and diagonal pattern lookup tables trained with the same Texel pipeline for faster leaf evaluation and much stronger positional play.

### Step 5 (Optional): `v3` AI — GPU-Trained NNUE Evaluator
- [ ] Use the fast multi-core bitboard engine to generate 1M+ endgame-solved positions.
- [ ] Train a compact NNUE evaluator on GPU (e.g. RTX 2080 Ti via Rust `burn`/`wgpu` or a PyTorch CUDA trainer configured in `devenv.nix`).
- [ ] Export quantized (`i16`/`i8`) weights back into pure Rust for fast CPU inference inside the bitboard Alpha-Beta search with zero runtime GPU dependency.

### Step 6 (Optional): `v4` AI — GPU AlphaZero-Style ResNet + Batched MCTS
- [ ] Train an 8×8 policy + value CNN/ResNet via self-play MCTS with batched GPU inference on the RTX 2080 Ti, exposing a distinct non-Alpha-Beta opponent in `AiKind`.
