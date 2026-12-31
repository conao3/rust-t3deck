//! `t3deck` shows the T3 Code web UI of one `t3 serve` next to a multi-tier sidebar.

pub mod app;
pub mod bridge;
pub mod config;
pub mod deck;
pub mod graph;
pub mod headers;
pub mod keys;
pub mod pair;
pub mod proxy;
pub mod shell;
pub mod stream;
pub mod tree;
pub mod upstream;

/// A tier, slot or index of the Lean core. All of them are small.
fn number(value: leanfran::Nat) -> u32 {
    u64::try_from(value)
        .ok()
        .and_then(|value| u32::try_from(value).ok())
        .unwrap_or(u32::MAX)
}
