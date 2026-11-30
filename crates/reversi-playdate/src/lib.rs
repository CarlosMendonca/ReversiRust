//! Panic Playdate frontend for Reversi / Ollehto.
//!
//! Uses `reversi-core` and `reversi-ai` in `#![no_std]` + `alloc` mode with
//! direct `playdate-sys` FFI bindings.

#![no_std]
extern crate alloc;

#[macro_use]
extern crate playdate_sys as pd;

mod app;
mod init;
mod render;
mod scores;
mod system_menu;
mod update;
