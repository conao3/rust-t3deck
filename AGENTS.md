# AGENTS.md

`t3deck` is a Rust + Tauri 2 desktop multiplexer for a single [T3 Code](https://github.com/pingdotgg/t3code) server (`t3 serve`), providing an arbitrary N-tier nested sidebar (Miller columns) with configurable Emacs-style modifier keybindings (`C-`, `M-`, `C-M-`, `S-`, `s-`) while embedding the real T3 Code Web UI in the right pane.

## Architecture

- **Single `t3 serve` only**: Multi-server switching is out of scope.
- **Local Rust (`axum`) servers**:
  - Deck server (`127.0.0.1:<deck_port>`): Serves the `t3deck` React 19 UI (embedded via `rust-embed` in production), GraphQL API (`/api/graphql`), and SSE live state stream (`/api/events`).
  - Reverse proxy (`127.0.0.1:<proxy_port>`): Dedicated loopback origin for the embedded T3 Code Web UI `<iframe>`. Proxies HTTP and WebSocket upgrades to the single `t3 serve` instance, strips `x-frame-options` and `frame-ancestors` from CSP, rewrites `Host`/`Origin`/`Referer` to match upstream `t3 serve`, and injects a lightweight bridge script that hides T3 Code's built-in sidebar, captures configured modifier+digit shortcuts, and handles SPA route navigation via `postMessage`.
- **Live thread stream**: Connects to `t3 serve` via `t3wire` (`orchestration.subscribeShell`) to receive projects and threads in real time without polling.
- **Lean 4 verified core (`leanfran`)**: Pure N-tier tree model, auto-classification rule evaluation, Emacs modifier keybinding parser/resolver, and two-stroke prefix state machine live in Lean 4 via `leanfran`, checked by `leankeel` (`make check`) and audited by `leanassay` (`make audit`).
- **Frontend (`frontend/`)**: React 19 + TanStack + React Aria Components + Tailwind CSS v4 + `lucide-react`, built with `vite-plus` (`vp`) + pnpm + Node 26.

## Commands

- `nix develop --command make check`: Sync Lean codegen, format check, `cargo clippy --all-targets -- -D warnings`, `lake build --wfail`, `leankeel`, frontend `vp run check` / `vp test`, and `cargo test`.
- `nix develop --command make audit`: Run `leanassay` proof mutation audit in `audit/`.
- `nix build`: Build the wrapped Linux Tauri binary (`WEBKIT_DISABLE_DMABUF_RENDERER=1` and GSettings/GIO environment included).

## Notes

- Verify GUI changes on a headless desktop (`sellaite`), never on the user's active `DISPLAY`.
- This is an unofficial third-party tool; do not include T3 Code logos or trademarks.
