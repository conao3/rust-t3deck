<p align="center"><img src="docs/assets/banner.png" alt="t3deck: multi-tier nested sidebar deck for T3 Code" width="880"></p>
<p align="center"><strong>Multi-tier nested sidebar deck for T3 Code</strong></p>
<p align="center"><a href="https://github.com/conao3/rust-t3deck/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/conao3/rust-t3deck/ci.yml?branch=master" alt="CI"></a> <a href="LICENSE"><img src="https://img.shields.io/github/license/conao3/rust-t3deck" alt="License: Apache-2.0"></a> <a href="https://github.com/conao3/rust-t3deck/stargazers"><img src="https://img.shields.io/github/stars/conao3/rust-t3deck?style=flat" alt="GitHub stars"></a></p>
<p align="center"><a href="#quick-start">Quick start</a> | <a href="#hosts">Hosts</a> | <a href="#before-and-after">Before and after</a> | <a href="#groups">Groups</a> | <a href="#keybindings">Keybindings</a> | <a href="#settings">Settings</a> | <a href="#architecture">Architecture</a> | <a href="#verification">Verification</a> | <a href="#license">License</a></p>
<h1>t3deck</h1>

Running dozens of concurrent agent threads in [T3 Code](https://github.com/pingdotgg/t3code) quickly turns a single flat sidebar into a wall of scrolling. `t3deck` puts a nested sidebar with up to eight tiers (Miller columns) beside the real T3 Code Web UI, with the threads of all your T3 Code hosts in one tree and configurable Emacs-style modifier shortcuts (`M-1`, `C-1`, `C-M-1`, and more) for instant keyboard switching across every level.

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

It prints the address to open as one JSON line. To point at a specific `t3 serve` URL instead of auto-discovering the local server:

```bash
t3deck desktop start-app --server-url http://127.0.0.1:3774
```

The first start shows a button that signs the embedded T3 Code in to your local server. `--auto-pair` does this without the button.

## Hosts

Every machine runs its own `t3 serve`. `t3deck` follows the local one, and shows the threads of every other host that the embedded T3 Code is connected to, for example over Tailscale or T3 Connect. The server button in the header shows the number of hosts and opens the connection settings of T3 Code, where you add, disable and remove them.

- Threads of all hosts share one order: pinned ones first, then the latest conversation. With more than one host, every thread shows the name of its host.
- Projects with the same title on several hosts form one group. Below a group for a host, only the threads of that host appear.
- Opening a thread shows it on its own host.
- Threads of a remote host follow live when T3 Code reaches it at an address of its own. Over T3 Connect or SSH alone, changes appear after up to 10 seconds.

The credentials of the hosts stay in the embedded T3 Code, and `t3deck` never takes them.

## Before and after

Before, every project, routine, sub-task, and ad-hoc chat lives in one flat sidebar, so jumping between areas of work means scrolling and hunting by eye.

After, `t3deck` organizes threads from all your hosts into an arbitrary-depth tree combining automatic classification rules (title tags like `#job`, `#routine`, project, host, status) and manual custom groups. Press `M-1`..`M-9` to switch top groups, `C-M-1`..`C-M-9` for the groups below, and `C-1`..`C-9` to open a thread. The keys work in the sidebar and inside the T3 Code editor and terminal, and all other keys stay with T3 Code.

## Groups

The tree editor in the header changes the sidebar. A group is one of two kinds:

- **Automatic**: shows the threads that match a rule: a `#tag` in the title, a part of the title, the project, the host, the status (needs input, working, failed, done, idle), pinned, settled, all threads, or the threads in no manual group. Groups below it narrow the result.
- **Manual**: shows the threads that you move there with the menu of a thread, together with those of the groups below it. A thread is in one manual group at a time.

Every group can hold more groups, and it can generate tiers by project, host or status, so new projects appear by themselves. Three templates are a starting point:

| Template | Tiers |
| --- | --- |
| 2-Tier Default | All, Projects by project, `#routine`, Focus (manual), Unassigned |
| 3-Tier Workspace | What runs now by project, projects by status, tagged areas by status |
| 4-Tier Deep Deck | Hosts, their projects, and the status of each project |

Each column can shrink to a slim rail that keeps its numbers, and the whole sidebar can be hidden while the keys still work.

## Keybindings

A column has modifiers in Emacs notation (`C-` Ctrl, `M-` Alt or Option, `S-` Shift, `s-` Super or Command), which select its first nine entries together with the number keys. The physical key counts, so the bindings do not depend on the keyboard layout. When a keyboard reports no physical key, the typed digit counts instead.

| Column | Linux | macOS | Windows |
| --- | --- | --- | --- |
| Tier 1 | `M-` | `M-` | `M-` |
| Tier 2 | `C-M-` | `C-M-` | `M-S-` |
| Tier 3 | `M-S-` | `C-s-` | `C-S-` |
| Tier 4 | `C-S-` | `M-S-` | prefix only |
| Tier 5 | `C-M-S-` | `C-S-` | prefix only |
| Threads | `C-` | `C-` | `C-` |

The prefix chord `C-x` reaches every column, also when the system keeps a modifier for itself: `C-x 4 2` selects the second group of tier 4, and `C-x 0 3` opens the third thread. Escape or any other key cancels.

`C-M-n` and `C-M-p` select the next and the previous entry of the active column, and `C-M-f` and `C-M-b` move to the column on the right and on the left (`M-S-` instead of `C-M-` on Windows).

Settings changes all of these, warns about conflicts, and has a key tester that shows the `code`, `key` and modifiers that arrive and what t3deck does with them.

## Settings

The settings are in `$XDG_CONFIG_HOME/t3deck/config.toml`, or in `~/.config/t3deck/config.toml`. The file appears with the first change.

| Option of `desktop start-app` and `server start-server` | Effect |
| --- | --- |
| `--server-url <URL>` | T3 Code server (default: the running local one) |
| `--base-dir <PATH>` | T3 Code data directory (default: `T3CODE_HOME`, otherwise `~/.t3`) |
| `--config <PATH>` | Another settings file |
| `--show-settled`, `--no-show-settled` | Show or hide settled threads in this run |
| `--port <INTEGER>` | Port of the sidebar page and the embedded T3 Code (default: 4774 or the port in the settings, and a free one while it is taken) |
| `--proxy-port <INTEGER>` | Another name of `--port` |
| `--auto-pair`, `--no-auto-pair` | Sign in to a local server without the button |

`t3deck schema get-graphql-schema` prints the schema of the local API at `/__t3deck__/api/graphql`. `--output json`, `text` or `table` selects the format.

## Architecture

- **Primary host**: Streams live projects and threads of the local `t3 serve` over orchestration protocol 2 via [t3wire](https://github.com/conao3/rust-t3wire), while keeping all thread chat, diff review, approvals, and terminals handled by the real T3 Code Web UI.
- **One local server**: Runs one `axum` server on a fixed loopback port. The sidebar page is at `/__t3deck__/`, and every other path is a reverse proxy to `t3 serve`. Both share one origin, so the WebView keeps the hosts and the settings of the embedded T3 Code across restarts.
- **Reverse proxy**: Relays HTTP and WebSocket traffic to `t3 serve`, lets only the t3deck page embed it, rewrites its own origin for the session of T3 Code, and injects a small script that hides the built-in sidebar, forwards the configured shortcuts and reports the remote hosts.
- **Remote hosts**: The embedded T3 Code connects to them. The script reports only their names, projects and thread states to the local GraphQL API, which joins them with the primary host.
- **Desktop + Web**: Built in Rust + Tauri 2 (single WebView) with a React 19 + TanStack + React Aria Components + Tailwind CSS v4 frontend and a local GraphQL API.

## Verification

The keymap and the group tree are written and proved in Lean 4, and [leanfran](https://github.com/conao3/lean-leanfran) compiles them to the Rust code that runs. The proofs cover, among other things, that every binding of a keymap without conflicts is reachable, that a prefix sequence always ends and Escape cancels it, that selecting a slot selects exactly that slot, and that generated groups neither lose nor repeat a thread. [leankeel](https://github.com/conao3/rust-leankeel) refuses `sorry` and extra axioms, and [leanassay](https://github.com/conao3/lean-leanassay) checks that the theorems reject broken versions of the functions.

```bash
nix develop --command make check
nix develop --command make audit
nix build
```

## License

Apache-2.0. See [LICENSE](LICENSE).
