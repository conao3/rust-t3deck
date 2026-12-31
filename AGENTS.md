# AGENTS.md

`t3deck` is a Rust and Tauri 2 desktop deck for [T3 Code](https://github.com/pingdotgg/t3code). It shows the threads of the local server (`t3 serve`) and of every host that the embedded T3 Code is connected to. A sidebar of folders in one to eight columns (Miller columns) with Emacs-style keybindings stands beside the real T3 Code web UI.

## Architecture

- **Hosts**: every host runs one `t3 serve`. The deck follows the primary host itself, and learns the remote hosts and their threads from the embedded T3 Code, which owns their connections and credentials. Switching the primary host is out of scope.
- **Server** (`src/app.rs`): one listener on `127.0.0.1:<port>`. It refuses every other `Host`, gives `/__t3deck__` and everything below it to the deck, and all other paths to the reverse proxy.
- **Deck** (`src/deck.rs`, `/__t3deck__/`): the React page (`rust-embed`), the GraphQL API (`api/graphql`), the live state (`api/state`, and `api/events` as server-sent events) and `POST api/pair-local`.
- **Reverse proxy** (`src/proxy.rs`, `src/headers.rs`): serves the embedded T3 Code on the origin of the deck page, relays HTTP and WebSocket traffic, and injects the bridge.
- **Bridge** (`src/bridge.js`): hides the sidebar of T3 Code, forwards configured keys, reports the remote hosts, settles threads, and navigates with `postMessage`.
- **Observer** (`frontend/src/observer.js`, a part of the bridge): reads the hosts and their stored thread lists from the IndexedDB `t3code:connection-runtime`, follows writes to its `catalog` and `shell` stores, and follows `orchestration.subscribeShell` on the sockets to remote hosts. The page forwards both with the mutations `syncRemoteHosts` and `applyRemoteHostItems`, one after another. It also sends `thread.settle` commands on the sockets of T3 Code.
- **Hosts** (`src/hosts.rs`): the remote hosts, in memory only, and the merge of all hosts into one list of threads and labels.
- **Feed** (`src/stream.rs`): one state for the threads (those of the primary host over `t3wire`), the settings and the selection. Every change raises `revision`, and a page drops an older state that arrives late.
- **Settings** (`src/config.rs`): one TOML file, replaced in one step. A file that cannot be read stops the start and is never overwritten.
- **Frontend** (`frontend/`): React 19, TanStack Query, React Aria Components, Tailwind CSS v4 and `lucide-react`, built with `vite-plus` (`vp`), pnpm and Node 26.

## Sidebar

- Levels count from the right: level 1 (`C-`) is the column on the right, level 2 (`M-`) the next one to its left. The setting `levels` (1 to 8, 2 at first) adds columns on the left, so the lower levels keep their meaning and keys.
- The highest level shows Root under the name of the level, and every other column the folder that is selected on its left. All columns are always there. One without a selection on its left is closed (`isOpen: false`).
- Every directory (Root or a folder) holds folders and threads. A column lists the folders in the order of the user and then the threads in the live order of `src/shell.rs`, and slots count both lists as one.
- The settings store a tree: the `threads` that the user put in Root, the `folders` with their threads, and `default-folder-id`. They name threads by id and keep those of hosts that are away. A thread is in one place at most. An unfiled one, which the tree does not name, shows in the folder of `default-folder-id`, or in Root without one.
- Without a settings file, the tree is one empty folder `Inbox` with the unfiled threads, and it is selected at the start. No code may treat a folder by its name `Inbox`: it can be renamed, reordered, moved and deleted. A file without `default-folder-id` shows the unfiled threads in Root.
- Raising `levels` wraps Root once per level into a new folder `Inbox` with a random id (`wrapInbox`). The selection gets the new folder in front, so the columns below stay the same. When unfiled threads were in Root, the new folder shows them. Folders that would nest too deep refuse the change.
- Lowering `levels` unwraps Root once per level while it holds one folder and no threads (`unwrapTop`), and stops otherwise. Deeper folders stay stored. The title of the folder that goes is lost.
- Deleting a folder removes everything below it. The mutation `deleteFolder` returns the open threads that were shown there, the unfiled ones included, and the page has T3 Code settle them. `default-folder-id` moves to the directory above when its folder goes.
- The feed hides those threads for 15 seconds, or until they are settled or gone. When T3 Code cannot settle one, the page calls `clearSettling`, and the thread shows again as an unfiled one. T3 Code refuses to settle a thread that is running, has a queued message or waits for an approval.
- Root and the folders share eight levels, so folders nest up to seven deep, and eight columns can open every folder. A folder in level 1 can be selected, but has no column to open in.
- Only the modifiers of the levels that the sidebar has take keys and take part in conflicts. Those of higher levels stay stored. The prefix accepts 1 to 8 with any number of levels, and a level without a column does nothing.
- The page keeps the dragged item itself, because browsers hide the data of a drag until the drop. `canDrop` in `frontend/src/folders.ts` marks the places, and the core decides again. The frame of T3 Code ignores the pointer during a drag.

## Rules

- The proxy rewrites `Origin` and `Referer` only when they name the proxy itself, narrows `frame-ancestors` to `'self'`, and leaves isolated pages alone.
- The deck page and the embedded T3 Code must share scheme, host and port. WebKit keeps the IndexedDB and the local storage of a frame from another origin in memory only, and T3 Code stores its hosts and settings there.
- The server writes a random token of each run into the deck page (`<meta name="t3deck-token">`), and the page sends it as `X-T3Deck-Token`. `POST api/pair-local` needs the own `Origin`, the token and a loopback server. `api/graphql` needs the own `Origin` and the token when the request has an `Origin`, and answers local programs, which send none.
- The token stops other sites and sandboxed frames. It is no boundary against T3 Code itself, whose scripts share the origin and can read the deck page.
- `frontend/src/api.graphql` holds every operation. The live state is the answer of its `State` query, so events and answers have one shape.
- `frontend/src/interceptor.js` decides which keys leave a page. The deck page imports it, and `src/bridge.rs` inlines it into the bridge, so it must stay plain JavaScript with one `export function`. It never decides what a key does.
- `frontend/src/observer.js` is inlined the same way, into one scope with `interceptor.js` and `src/bridge.js`, so their top-level names must differ. The catalog of T3 Code holds credentials, and socket addresses carry tickets: build every message from named fields, never read `credentials` or `remoteDpopTokens`, and never report or log an address. An error in it must not reach T3 Code.
- `settleThreads` uses the latest open socket on which T3 Code sent a request, on the own origin or at a `wsBaseUrl` of the host. Its request ids start at 9000000000001, far above those of T3 Code, which ignores answers to ids that it does not know. Problems are fixed texts, because the answer of a host can hold anything.
- T3 Code loads a thread list over HTTP and receives only later changes on the socket, and it stores the list up to 10 seconds late. So a remote host shows nothing before its first stored list, and `RemoteHost` repeats recent live items on every stored list.
- Live changes need a socket whose origin is a `wsBaseUrl` in the profiles of T3 Code. Hosts that are only reachable over T3 Connect or SSH have none, follow the stored lists, and cannot settle threads for the deck.
- A thread belongs to the first host that lists its id, with the primary host first. Labels of hosts are unique, because people tell hosts apart by them. The route of a thread is `/<environment id>/<thread id>`.
- `--port` and `--proxy-port` name the same port, and two different values are an error. Without them, the port of the settings (`proxy-port`, 4774 at first) is used, or a free port while it is taken. Browsers keep the session and the settings of T3 Code per origin. An explicit port is used or the start fails, and 0 picks a free one.
- The desktop window turns off the drag and drop handler of Tauri, which takes the events that the page needs.
- Verify GUI changes on a headless desktop (`sellaite`), never on the active `DISPLAY`.
- This is an unofficial third-party tool. Do not include logos or trademarks of T3 Code.
- Documents, UI texts and sources avoid U+00B7, U+30FB and U+2014. In Lean, write `.` for proof bullets.

## Lean and Rust

Lean 4.37.1 lives in `leanfran::lean!` blocks, and leanfran 0.32.0 compiles it to Rust. Commit `.leanfran/rust/cache/` and `leanfran.manifest.json` together with the block they come from. `cargo build` and `nix build` need neither Lean nor leanfran.

| File | Lean (`lean!` block) | Rust |
| --- | --- | --- |
| `src/keys.rs` | Notation, digits and chords of key events, the binding table, conflicts, the prefix chord (`step`), presets | Texts of the settings and the API, words for actions |
| `src/tree.rs` | The tree, its checks and changes, levels, columns, slots, movement | The same folders in the settings and the API, texts of refusals, counts and rows of the page |

What the proofs do not cover, and the tests do:

- The interceptor must take exactly the keys that `step` does not ignore. `tests/keys.rs` writes the results of the core for about 10,000 key events to `frontend/src/key-vectors.json`, and `frontend/src/logic.test.ts` replays them.
- The browser reports `code`, `key` and the modifier flags. AltGraph never starts a shortcut, except on macOS, where some browsers report Option as AltGraph.
- `Config::validated` runs `problem` and the conflict check before settings apply.
- A new folder gets a random id, and the threads come in their live order and without repeated ids.
- `relevel` in `src/tree.rs` runs `wrapInbox` and `unwrapTop` once per level and moves the cursor along.
- `thread_count` and `subtree_unsettled_count` count in Rust what `place` says. The threads that a deletion settles come from `leaving`.

## Theorems

Independent properties of `src/keys.rs`:

- `parseModifiers_format`, `parseChord_format`: the notation of all modifiers and chords is read back, and an unusable one is refused. `parseModifiers_perm`: an accepted text names each modifier exactly once. `formatModifiers_order`: the order is `C-M-S-s-`.
- `digit_physical`, `digit_typed`: the physical digit does not depend on the layout, and without a `code` the digit and its shifted US character name the slot.
- `isChord_iff_recognized`: the settings accept a chord exactly when pressing it is recognized and it holds more than Shift.
- `conflicts_nil_iff`, `lookup_every_binding`, `lookup_sound`: no conflict means no repeated stroke, then every binding is reachable, and only bindings do something.
- `direct_dispatch`, `move_dispatch`, `prefix_dispatch`: in a keymap without conflicts, digits, movement chords and the three keys of a prefix sequence do what they are bound to. After the prefix, 1 to 8 name a level, and 0 and 9 cancel.
- `escape_resets`, `sequence_ends`: Escape always returns to the idle stage, and a started sequence ends after at most two more keys.
- `bindings_commands`: every command has at most one binding.

Independent properties of `src/tree.rs`. `rows` lists every folder with its parent, `siblings` the folders of a directory, `holder` the folder that names a thread, and `place` the directory that shows it:

- `folderProblem_none_iff`, `folderProblem_names`: which folders are stored (own ids, titles, every thread in one folder, at most seven deep), and that a reported problem is there.
- `problem_none_iff`, `problem_names`: the same for the tree, where no thread is in Root and in a folder, and the folder of the unfiled threads exists. `folders_keep_tree`: changes of the folders alone keep that.
- `landing_spec`: unfiled threads are in a directory that exists.
- `create_spec`, `create_refused`: a new folder is empty and the last one of its directory, and nothing else changes.
- `move_spec`, `move_refused`: a moved folder keeps everything in it and is the last one of its new directory, all other folders keep their directory and order, and a move into the folder itself, into a folder in it or below the last level is refused.
- `delete_spec`: exactly the folders whose path leads through the deleted one go, with their threads, and all other rows and the threads in Root stay. The unfiled threads go to the directory above only when their folder goes. The tree can still be stored.
- `delete_leaving`: the threads to settle are exactly those whose `place` was in a folder that goes.
- `wrap_spec`, `wrap_place`: a new level is refused or holds the whole tree in one folder. What Root showed is in the new folder, and every other thread keeps its directory.
- `unwrap_wrap`, `unwrap_spec`: taking a new level away gives the same tree, only a single folder without threads beside it goes, and only what it showed itself moves to Root.
- `rename_rows`, `reorder_spec`: only the title changes, or only two neighbors swap.
- `thread_exclusive`, `thread_keeps`: a moved thread shows in its target, is named there once and nowhere else, and every other thread and folder stays.
- `columns_levels`, `columns_follow`, `columns_contents`: one column for every level from the highest one down to 1, Root first, then the selected folder on the left of each column, with exactly the folders and threads of that directory. `columns_once`: no thread shows twice, in one column or in two.
- `initial_opens`: at the start the active column shows the folder of the unfiled threads, or the last folder on the way to it that has a column.
- `columns_path`: a stored path leads back to the same columns.
- `height_paths`, `pathTo_opens`: the height is the longest path, and eight columns open every stored folder.
- `itemAt_zero`, `itemAt_slots`: slots count from 1, the folders first and then the threads.
- `navigate_slot`: a folder slot selects that folder, keeps the columns on the left and closes the selection on the right, a thread slot opens that thread, and an empty slot changes nothing.
- `navigate_step`, `position_spec`, `neighbor_spec`: a step does what the slot of the neighbor does.
- `openCount_first`, `focusOf_open`, `navigate_child_parent`, `navigate_parent_child`: the active column always shows a directory, and moves between columns lead back.

Restatement of a definition, kept to catch editing mistakes: `rename_spec`. `preset_usable` checks the three presets by evaluation. The remaining theorems are lemmas.

## Audit

`make audit` runs leanassay. `audit/Audit/` has one file per topic, which Lake builds in parallel. `KeyInputs.lean` and `Trees.lean` hold the generators. `using` selects theorems that reject at least one mutant; leanassay reports the others as unhelpful, and `--wfail` turns that into an error.

| File | Functions |
| --- | --- |
| `Notation` | `formatModifiers`, `modifierChars`, `addModifier`, `readModifiers`, `parseModifiers`, `formatChord`, `parseChord` |
| `Strokes` | `isChord`, `strokeOf`, `digit`, `physicalDigit`, `typedDigit`, `slot`, `chordKey` |
| `Keymaps` | `bindings`, `levelBindings`, `conflicts`, `lookup` |
| `Dispatch` | `step`, `levelOf` |
| `Stored`, `Paths` | `problem`, `folderProblem`, `repeated`, `checked`, `height`, `pathTo` |
| `Places`, `Start` | `landing`, `place`, `holder`, `initialCursor` |
| `Levels` | `wrapInbox`, `unwrapTop` |
| `Creation`, `Insertion` | `createFolder`, `unknown`, `put`, `insert` |
| `Moves`, `Removal` | `moveFolder`, `find`, `remove` |
| `Titles`, `Order` | `renameFolder`, `retitle`, `reorderFolder`, `swap`, `swaps` |
| `Deletion` | `deleteFolder`, `parentOf`, `leaving` |
| `Threads` | `moveThread`, `file` |
| `Columns`, `Directories` | `walk`, `columns`, `chosen`, `pathOf`, `root`, `enter` |
| `Slots`, `Focus` | `itemAt`, `items`, `choose`, `openCount`, `focusOf`, `neighbor`, `position` |
| `Navigation`, `Steps` | `navigate`, `advance` |

Lean derives no `DecidableEq` for the nested `Folder`, so `Trees.lean` defines it for the audit.

Proved but not listed, because no generated mutant breaks them alone: `problem_names`, `folders_keep_tree`.

Not audited:

- `preset`, `moveChord`, `chordBinding`, `isModifierKey`, `isBlank`: tables and small tests whose theorems would repeat them. The unit tests cover their rows.
- `isChordKey`, `digitValue`: character classes that the theorems use on both sides.
- `rows`, `ids`, `filed`, `stored`: the form in which the theorems describe the tree, so it is on both sides. The unit tests cover what Rust reads from `rows`.

When Rust starts to call another Lean function, add its theorems and its `#assay` line in the same change, or give the reason here.

## Commands

- `nix develop --command make check`: Lean generation, frontend (`vp run check`, `vp test run`, `vp build`), formatting, Clippy with and without the desktop window, Lean proofs, `leankeel`, generated files, `cargo test`.
- `nix develop --command make audit`: after every change to a Lean function or theorem.
- `nix build`: the wrapped Linux binary, tests included. After a change to `frontend/pnpm-lock.yaml`, update the `pnpmDeps` hash in `nix/package.nix`.
- `UPDATE_VECTORS=1 cargo test --test keys`: after a change to the keymap core.
- `cargo run -- schema get-graphql-schema --output text > schema.graphql`: after a change to the API.
- After a change to the `uses:` of a workflow, run `gh actions-lock --no-interactive` and commit `.github/workflows/actions.lock` with it.

New files must be known to git (`git add`) before `nix build` sees them, and `make check` compares the generated files with the index.
