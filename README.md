<p align="center"><img src="docs/assets/banner.png" alt="t3deck: multi-tier nested sidebar deck for T3 Code" width="880"></p>
<p align="center"><strong>Multi-tier nested sidebar deck for T3 Code</strong></p>
<p align="center"><a href="https://github.com/conao3/rust-t3deck/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/conao3/rust-t3deck/ci.yml?branch=master" alt="CI"></a> <a href="LICENSE"><img src="https://img.shields.io/github/license/conao3/rust-t3deck" alt="License: Apache-2.0"></a> <a href="https://github.com/conao3/rust-t3deck/stargazers"><img src="https://img.shields.io/github/stars/conao3/rust-t3deck?style=flat" alt="GitHub stars"></a></p>
<p align="center"><a href="#quick-start">Quick start</a> | <a href="#before-and-after">Before and after</a> | <a href="#keybindings">Keybindings</a> | <a href="#architecture">Architecture</a> | <a href="#verification">Verification</a> | <a href="#license">License</a></p>
<h1>t3deck</h1>

Running dozens of concurrent agent threads in [T3 Code](https://github.com/pingdotgg/t3code) quickly turns a single flat sidebar into a wall of scrolling. `t3deck` puts an arbitrary N-tier nested sidebar (2, 3, 4, 5+ levels of Miller columns) beside the real T3 Code Web UI from a single `t3 serve` instance, with configurable Emacs-style modifier shortcuts (`M-1`, `C-1`, `C-M-1`, and more) for instant keyboard switching across every level.

The name comes from `t3` (T3 Code) + `deck` (a control deck or stream deck for switching across nested tiers of active agent threads). `t3deck` is an unofficial third-party project and is not affiliated with T3 Code or Ping Labs.

## Quick start

With a local `t3 serve` running:

```bash
nix run github:conao3/rust-t3deck
```

You can also run the local server for a regular browser without launching the desktop window:

```bash
t3deck server start-server
```

To point at a specific `t3 serve` URL instead of auto-discovering the local server:

```bash
t3deck desktop start-app --server-url http://127.0.0.1:3774
```

## Before and after

Before, every project, routine, sub-task, and ad-hoc chat lives in one flat sidebar, so jumping between areas of work means scrolling and hunting by eye.

After, `t3deck` organizes threads from your single `t3 serve` into an arbitrary-depth tree combining automatic classification rules (title tags like `#job`, `#routine`, project, host, status) and manual custom groups. Press `M-1`..`M-9` to switch top-level decks, `C-1`..`C-9` to jump directly to a thread, and `C-M-1`..`C-M-9` (or your own configured modifiers and prefix chords) for deeper tiers.

## Keybindings

Each tier in the sidebar tree binds a configurable Emacs-style modifier prefix (`C-`, `M-`, `C-M-`, `S-`, `s-`, etc.) combined with physical number keys `1` through `9` (`Digit1`..`Digit9`), so bindings stay consistent across keyboard layouts and macOS Option composition.

| Default tier | Default binding | Notes |
| --- | --- | --- |
| Tier 1 (top group) | `M-1` .. `M-9` | Alt / Option + 1..9 |
| Leaf (threads) | `C-1` .. `C-9` | Ctrl + 1..9 |
| Tier 2 (sub-group) | `C-M-1` .. `C-M-9` | Ctrl + Alt + 1..9 |
| Deeper tiers (3+) | Configurable modifier or 2-stroke prefix | Includes `C-x <tier> <num>` prefix fallback and active-column movement |

OS-specific presets (Linux, macOS, Windows) and a live Key Capture tester in Settings let you verify which modifiers your OS and window manager deliver before saving.

## Architecture

- **Single `t3 serve` integration**: Streams live projects and threads over orchestration protocol 2 via [t3wire](https://github.com/conao3/rust-t3wire), while keeping all thread chat, diff review, approvals, and terminals handled by the real T3 Code Web UI.
- **Dedicated local reverse proxy**: Runs an `axum` reverse proxy on a separate loopback port that proxies HTTP and WebSocket traffic to `t3 serve`, strips frame-blocking headers (`X-Frame-Options` and `CSP frame-ancestors`), rewrites origin headers for loopback browser auth, and injects a minimal bridge script to hide T3 Code's built-in sidebar and forward configured shortcuts cleanly even when focus is inside the editor or terminal.
- **Desktop + Web**: Built in Rust + Tauri 2 (single WebView) with a React 19 + TanStack + React Aria Components + Tailwind CSS v4 frontend.

## Verification

Pure state transitions (N-tier tree navigation and grouping, automatic rule matching, Emacs modifier keybinding parsing/resolution, and the two-stroke prefix state machine) are implemented and proved in Lean 4 via `leanfran`, checked by `leankeel`, and mutation-audited by `leanassay`.

```bash
nix develop --command make check
nix develop --command make audit
nix build
```

## License

Apache-2.0. See [LICENSE](LICENSE).
