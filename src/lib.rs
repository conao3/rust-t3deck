//! `t3deck` shows the T3 Code web UI next to a sidebar of folders with the threads of all its hosts.

pub mod app;
pub mod bridge;
pub mod config;
pub mod deck;
pub mod graph;
pub mod headers;
pub mod hosts;
pub mod keys;
pub mod pair;
pub mod proxy;
pub mod shell;
pub mod stream;
pub mod tree;
pub mod upstream;

/// A level, slot or index of the Lean core. All of them are small.
fn number(value: leanfran::Nat) -> u32 {
    u64::try_from(value)
        .ok()
        .and_then(|value| u32::try_from(value).ok())
        .unwrap_or(u32::MAX)
}
