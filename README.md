<p align="center"><img src="docs/assets/banner.png" alt="t3deck: multi-tier nested sidebar deck for T3 Code" width="880"></p>
<p align="center"><strong>Multi-tier nested sidebar deck for T3 Code</strong></p>
<p align="center"><a href="https://github.com/conao3/rust-t3deck/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/conao3/rust-t3deck/ci.yml?branch=master" alt="CI"></a> <a href="LICENSE"><img src="https://img.shields.io/github/license/conao3/rust-t3deck" alt="License: Apache-2.0"></a> <a href="https://github.com/conao3/rust-t3deck/stargazers"><img src="https://img.shields.io/github/stars/conao3/rust-t3deck?style=flat" alt="GitHub stars"></a></p>
<p align="center"><a href="#quick-start">Quick start</a> | <a href="#hosts">Hosts</a> | <a href="#before-and-after">Before and after</a> | <a href="#folders">Folders</a> | <a href="#keybindings">Keybindings</a> | <a href="#settings">Settings</a> | <a href="#architecture">Architecture</a> | <a href="#verification">Verification</a> | <a href="#license">License</a></p>
<h1>t3deck</h1>

Running dozens of concurrent agent threads in [T3 Code](https://github.com/pingdotgg/t3code) quickly turns a single flat sidebar into a wall of scrolling. `t3deck` puts a filer with one to eight columns (Miller columns) beside the real T3 Code Web UI: you sort the threads of all your T3 Code hosts into nested folders, and reach every folder and thread with configurable Emacs-style shortcuts (`C-1`, `M-1`, `C-M-1`, and more).

The name comes from `t3` (T3 Code) + `deck` (a control deck or stream deck for switching across active agent threads). `t3deck` is an unofficial third-party project and is not affiliated with T3 Code or Ping Labs.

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
- A folder can hold threads of several hosts. It keeps the threads of a host that is away, and shows them again when the host is back.
- Opening a thread shows it on its own host.
- Threads of a remote host follow live when T3 Code reaches it at an address of its own. Over T3 Connect or SSH alone, changes appear after up to 10 seconds.

The credentials of the hosts stay in the embedded T3 Code, and `t3deck` never takes them.

## Before and after

Before, every project, routine, sub-task, and ad-hoc chat lives in one flat sidebar, so jumping between areas of work means scrolling and hunting by eye.

After, every thread is where you put it. The sidebar shows folders side by side, like the columns of a file manager. Press `C-1`..`C-9` to open a thread of the selected folder, and `M-1`..`M-9` to select another folder in the column on its left. The keys work in the sidebar and inside the T3 Code editor and terminal, and all other keys stay with T3 Code.

## Folders

The column on the far left shows Root, and every other column shows the folder that is selected on its left. The columns have levels that count from the right:

| Levels | Columns from left to right |
| --- | --- |
| 1 | Level 1 `C-` (Root) |
| 2 (default) | Level 2 `M-` (Root), Level 1 `C-` |
| 3 | Level 3 `C-M-` (Root), Level 2 `M-`, Level 1 `C-` |

At first, Root holds one folder, `Inbox`. It is selected and shows all threads at level 1. New threads appear there too, until you put them somewhere else. `Inbox` is a folder like any other: rename, reorder, move or delete it.

Settings changes the number of levels from 1 to 8:

- A new level puts everything in Root into a new folder `Inbox`, which becomes the only entry of the new column on the left. The other columns keep their contents, their selection and their keys. With 3 levels, for example, level 3 shows `Inbox`, and level 2 still shows `Inbox` and `Work`.
- Removing a level takes the folder in Root away again and leaves what is in it, while it is the only entry of Root. Otherwise nothing moves, and folders below the last column stay stored.
- Folders nest up to seven deep, which eight levels show completely. A new level that would nest them deeper is refused.

- Root and every folder can hold both folders and threads. A column lists its folders first, in your order, and then its threads: pinned ones first, then the latest conversation.
- A thread is in Root or in one folder. One that you put in Root stays there.
- The folder button in the header of a column creates a folder there. Double-click a folder to rename it. Enter confirms and Escape cancels.
- Drag a thread or a folder onto a folder, or onto a column to move it into the directory that the column shows.
- The menu of a folder (at the end of its row, or with the right mouse button) renames, reorders and deletes it, or moves it to Root. The menu of a thread moves it to any folder or to Root, also without a mouse.
- Deleting a folder deletes the folders in it and settles all their threads in T3 Code. The deck asks first when there are open threads. When the folder also showed the new threads, later ones appear in the directory above.
- T3 Code settles a thread on its own host. One that it cannot settle, because it is still running or its host is not connected, shows again in the directory of the new threads, and the header names the reason. Hosts that are only reachable over T3 Connect or SSH count as not connected here.

Each column except level 1 can shrink to a slim rail that keeps its numbers, and the whole sidebar can be hidden while the keys still work.

## Keybindings

Every level has modifiers in Emacs notation (`C-` Ctrl, `M-` Alt or Option, `S-` Shift, `s-` Super or Command), which choose its first nine entries together with the number keys. Hold them, and the numbers appear beside the entries. A folder gets selected, and a thread opens. The physical key counts, so the bindings do not depend on the keyboard layout. When a keyboard reports no physical key, the typed digit counts instead.

| Level | Linux | macOS | Windows |
| --- | --- | --- | --- |
| 1 | `C-` | `C-` | `C-` |
| 2 | `M-` | `M-` | `M-` |
| 3 | `C-M-` | `C-M-` | `C-M-` |
| 4 | `M-S-` | `C-S-` | `C-S-` |
| 5 | `C-M-S-` | `M-S-` | prefix only |
| 6 to 8 | prefix only | prefix only | prefix only |

The prefix chord `C-x` reaches every level, also when the system keeps a modifier for itself: `C-x 4 2` chooses the second entry of level 4, and `C-x 1 3` the third one of level 1. Escape or any other key cancels.

`C-M-n` and `C-M-p` select the next and the previous entry of the active column, and `C-M-f` and `C-M-b` move to the column on the right and on the left.

Modifiers of levels that the sidebar does not have stay with T3 Code, and such a level does nothing after the prefix. Settings changes all bindings, warns about conflicts, and has a key tester that shows the `code`, `key` and modifiers that arrive and what t3deck does with them.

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

- **Primary host**: Streams the live threads of the local `t3 serve` over orchestration protocol 2 via [t3wire](https://github.com/conao3/rust-t3wire), while keeping all thread chat, diff review, approvals, and terminals handled by the real T3 Code Web UI.
- **One local server**: Runs one `axum` server on a fixed loopback port. The sidebar page is at `/__t3deck__/`, and every other path is a reverse proxy to `t3 serve`. Both share one origin, so the WebView keeps the hosts and the settings of the embedded T3 Code across restarts.
- **Reverse proxy**: Relays HTTP and WebSocket traffic to `t3 serve`, lets only the t3deck page embed it, rewrites its own origin for the session of T3 Code, and injects a small script that hides the built-in sidebar, forwards the configured shortcuts, reports the remote hosts, and settles the threads of deleted folders on the connections of T3 Code.
- **Remote hosts**: The embedded T3 Code connects to them. The script reports only their names, projects and thread states to the local GraphQL API, which joins them with the primary host.
- **Desktop + Web**: Built in Rust + Tauri 2 (single WebView) with a React 19 + TanStack + React Aria Components + Tailwind CSS v4 frontend and a local GraphQL API.

## Verification

The keymap and the folders are written and proved in Lean 4, and [leanfran](https://github.com/conao3/lean-leanfran) compiles them to the Rust code that runs. The proofs cover, among other things, that every binding of a keymap without conflicts is reachable, that a prefix sequence always ends and Escape cancels it, that a slot chooses exactly the entry at its place, that a thread shows in one place only, that a new level keeps every thread in its place and goes without a trace, that deleting a folder settles exactly the threads in it, and that a folder never moves into itself. [leankeel](https://github.com/conao3/rust-leankeel) refuses `sorry` and extra axioms, and [leanassay](https://github.com/conao3/lean-leanassay) checks that the theorems reject broken versions of the functions.

```bash
nix develop --command make check
nix develop --command make audit
nix build
```

## License

Apache-2.0. See [LICENSE](LICENSE).
