# Reversi in Rust

## Workspace Structure

- `crates/reversi-core` — Presentation-agnostic core Reversi game engine library (`reversi_core`).
- `crates/reversi-cli` — Interactive terminal client (`reversi-cli`) built on `reversi-core`.

## Environment Setup

### mise

This project includes a `mise.toml` for managing the Rust toolchain. With [mise](https://mise.jdx.dev/) installed, run:
```
$ mise install
```

### devenv (Nix)

This project also has Nix support with the help of devenv. To get started, type the following to set up the environment (devenv must be installed):
```
$ devenv shell
```

## Usage

Once the environment is set up, use Rust's own tools:
```
$ cargo test
$ cargo run
```
