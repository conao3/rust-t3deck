# AGENTS.md

`t3deck` is a Rust and Tauri 2 desktop deck for [T3 Code](https://github.com/pingdotgg/t3code). It shows the threads of the local server (`t3 serve`) and of every host that the embedded T3 Code is connected to. A sidebar with up to eight nested tiers (Miller columns) and Emacs-style keybindings stands beside the real T3 Code web UI.

## Architecture

- **Hosts**: every host runs one `t3 serve`. The deck follows the primary host itself, and learns the remote hosts and their threads from the embedded T3 Code, which owns their connections and credentials. Switching the primary host is out of scope.
- **Server** (`src/app.rs`): one listener on `127.0.0.1:<port>`. It refuses every other `Host`, gives `/__t3deck__` and everything below it to the deck, and all other paths to the reverse proxy.
- **Deck** (`src/deck.rs`, `/__t3deck__/`): the React page (`rust-embed`), the GraphQL API (`api/graphql`), the live state (`api/state`, and `api/events` as server-sent events) and `POST api/pair-local`.
- **Reverse proxy** (`src/proxy.rs`, `src/headers.rs`): serves the embedded T3 Code on the origin of the deck page, relays HTTP and WebSocket traffic, and injects the bridge.
- **Bridge** (`src/bridge.js`): hides the sidebar of T3 Code, forwards configured keys, reports the remote hosts, and navigates with `postMessage`.
- **Observer** (`frontend/src/observer.js`, a part of the bridge): reads the hosts and their stored thread lists from the IndexedDB `t3code:connection-runtime`, follows writes to its `catalog` and `shell` stores, and follows `orchestration.subscribeShell` on the sockets to remote hosts. The page forwards both with the mutations `syncRemoteHosts` and `applyRemoteHostItems`, one after another.
- **Hosts** (`src/hosts.rs`): the remote hosts, in memory only, and the merge of all hosts into one list of threads, projects and labels.
- **Feed** (`src/stream.rs`): one state for the threads (those of the primary host over `t3wire`), the settings and the selection. Every change raises `revision`, and a page drops an older state that arrives late.
- **Settings** (`src/config.rs`): one TOML file, replaced in one step. A file that cannot be read stops the start and is never overwritten.
- **Frontend** (`frontend/`): React 19, TanStack Query, React Aria Components, Tailwind CSS v4 and `lucide-react`, built with `vite-plus` (`vp`), pnpm and Node 26.

## Rules

- The proxy rewrites `Origin` and `Referer` only when they name the proxy itself, narrows `frame-ancestors` to `'self'`, and leaves isolated pages alone.
- The deck page and the embedded T3 Code must share scheme, host and port. WebKit keeps the IndexedDB and the local storage of a frame from another origin in memory only, and T3 Code stores its hosts and settings there.
- The server writes a random token of each run into the deck page (`<meta name="t3deck-token">`), and the page sends it as `X-T3Deck-Token`. `POST api/pair-local` needs the own `Origin`, the token and a loopback server. `api/graphql` needs the own `Origin` and the token when the request has an `Origin`, and answers local programs, which send none.
- The token stops other sites and sandboxed frames. It is no boundary against T3 Code itself, whose scripts share the origin and can read the deck page.
- `frontend/src/api.graphql` holds every operation. The live state is the answer of its `State` query, so events and answers have one shape.
- `frontend/src/interceptor.js` decides which keys leave a page. The deck page imports it, and `src/bridge.rs` inlines it into the bridge, so it must stay plain JavaScript with one `export function`. It never decides what a key does.
- `frontend/src/observer.js` is inlined the same way, into one scope with `interceptor.js` and `src/bridge.js`, so their top-level names must differ. The catalog of T3 Code holds credentials, and socket addresses carry tickets: build every message from named fields, never read `credentials` or `remoteDpopTokens`, and never report or log an address. An error in it must not reach T3 Code.
- T3 Code loads a thread list over HTTP and receives only later changes on the socket, and it stores the list up to 10 seconds late. So a remote host shows nothing before its first stored list, and `RemoteHost` repeats recent live items on every stored list.
- Live changes need a socket whose origin is a `wsBaseUrl` in the profiles of T3 Code. Hosts that are only reachable over T3 Connect or SSH have none, and follow the stored lists.
- A thread belongs to the first host that lists its id, with the primary host first. Labels of hosts are unique, because host groups and host rules use them. The route of a thread is `/<environment id>/<thread id>`.
- Projects of several hosts with the same title (ASCII case ignored) share one key, `title:<title>`, and projects of one host never do. `tree` in `src/tree.rs` turns the id in a project rule into that key, so the Lean core sees keys only.
- `--port` and `--proxy-port` name the same port, and two different values are an error. Without them, the port of the settings (`proxy-port`, 4774 at first) is used, or a free port while it is taken. Browsers keep the session and the settings of T3 Code per origin. An explicit port is used or the start fails, and 0 picks a free one.
- Verify GUI changes on a headless desktop (`sellaite`), never on the active `DISPLAY`.
- This is an unofficial third-party tool. Do not include logos or trademarks of T3 Code.
- Documents, UI texts and sources avoid U+00B7, U+30FB and U+2014. In Lean, write `.` for proof bullets.

## Lean and Rust

Lean 4.37.1 lives in `leanfran::lean!` blocks, and leanfran 0.32.0 compiles it to Rust. Commit `.leanfran/rust/cache/` and `leanfran.manifest.json` together with the block they come from. `cargo build` and `nix build` need neither Lean nor leanfran.

| File | Lean (`lean!` block) | Rust |
| --- | --- | --- |
| `src/keys.rs` | Notation, digits and chords of key events, the binding table, conflicts, the prefix chord (`step`), presets | Texts of the settings and the API, words for actions |
| `src/tree.rs` | Rules, generated groups, columns, selection, movement, assignment, checks of stored trees | The nested tree of the settings and its flat form, rows of the page |

What the proofs do not cover, and the tests do:

- The interceptor must take exactly the keys that `step` does not ignore. `tests/keys.rs` writes the results of the core for about 10,000 key events to `frontend/src/key-vectors.json`, and `frontend/src/logic.test.ts` replays them.
- The browser reports `code`, `key` and the modifier flags. AltGraph never starts a shortcut, except on macOS, where some browsers report Option as AltGraph.
- `flat` in `src/tree.rs` gives every group the id of the group above it. `Config::validated` runs `treeProblem` and the conflict check before settings apply.
- `lower` changes only ASCII letters.

## Theorems

Independent properties of `src/keys.rs`:

- `parseModifiers_format`, `parseChord_format`: the notation of all modifiers and chords is read back, and an unusable one is refused. `parseModifiers_perm`: an accepted text names each modifier exactly once. `formatModifiers_order`: the order is `C-M-S-s-`.
- `digit_physical`, `digit_typed`: the physical digit does not depend on the layout, and without a `code` the digit and its shifted US character name the slot.
- `isChord_iff_recognized`: the settings accept a chord exactly when pressing it is recognized and it holds more than Shift.
- `conflicts_nil_iff`, `lookup_every_binding`, `lookup_sound`: no conflict means no repeated stroke, then every binding is reachable, and only bindings do something.
- `direct_dispatch`, `thread_dispatch`, `move_dispatch`, `prefix_dispatch`: in a keymap without conflicts, digits, movement chords and the three keys of a prefix sequence do what they are bound to.
- `escape_resets`, `sequence_ends`: Escape always returns to the idle stage, and a started sequence ends after at most two more keys.
- `bindings_commands`: every command has at most one binding.

Independent properties of `src/tree.rs`:

- `view_depth`, `view_anchored`, `view_path`, `view_threads`: at most eight columns, a selection in the first one, a path that leads back to the same view, and only given threads in their order.
- `select_selects`, `select_missing`, `itemAt_exists`: a slot that exists is selected, keeps the tiers before it and drops the tiers after it. Another slot changes nothing.
- `generate_count`, `generate_shape`, `values_order`: generated groups contain every thread exactly once and keep their slots.
- `auto_narrows`: below an automatic group, only its threads appear.
- `assign_exclusive`, `assign_keeps`, `assign_unassigned`: a moved thread is in its target only, and nothing else changes.
- `title_found`, `title_found_only`, `hasTag_first_word`, `hasTag_only_word`: title rules find every occurrence, and tag rules compare whole words.
- `treeProblem_none_iff`, `tierOf_top`, `tierOf_parent`: which trees are stored, and that a group is one tier below its parent.
- `neighbor_spec`, `focusOf_spec`, `navigate_group`, `navigate_step`, `navigate_thread`, `navigate_child_parent`, `navigate_parent_child`, `navigate_opens`: movement stays inside the columns, and only shown threads open.

Restatements of a definition, kept to catch editing mistakes: `manual_passes`, `accepts_manual`. `preset_usable` checks the three presets by evaluation. The remaining theorems are lemmas.

## Audit

`make audit` runs leanassay. `audit/Audit/` has one file per topic, which Lake builds in parallel. `KeyInputs.lean` and `Trees.lean` hold the generators. `using` selects theorems that reject at least one mutant; leanassay reports the others as unhelpful, and `--wfail` turns that into an error.

| File | Functions |
| --- | --- |
| `Notation` | `formatModifiers`, `modifierChars`, `addModifier`, `readModifiers`, `parseModifiers`, `formatChord`, `parseChord` |
| `Strokes` | `isChord`, `strokeOf`, `digit`, `physicalDigit`, `typedDigit`, `slot`, `chordKey` |
| `Keymaps` | `bindings`, `tierBindings`, `conflicts`, `lookup` |
| `Dispatch` | `step` |
| `Rules` | `containsText`, `wordsFrom`, `hasTag`, `accepts`, `assign` |
| `Splits` | `values`, `generate`, `enter` |
| `Columns`, `Selection` | `walk`, `anchor`, `select`, `itemAt` |
| `Movement`, `Steps`, `Navigation` | `neighbor`, `focusOf`, `advance`, `navigate` |
| `Storage` | `treeProblem`, `groupProblem`, `tierOf` |

Proved but not listed, because no generated mutant breaks them alone: `view_depth`, `view_threads`, `select_missing`, `navigate_opens`.

Not audited:

- `preset`, `matchesRule`, `isManual`, `listedBy`, `isAssigned`, `moveChord`, `tierTarget`, `digitBinding`, `chordBinding`, `isModifierKey`, `statusValue`, `valueOf`, `dimensionName`, `missesValue`, `isBlank`: tables and small tests whose theorems would repeat them. The unit tests cover their rows.
- `isChordKey`, `digitValue`, `isTagChar`, `lower`: character classes that the theorems use on both sides.
- `view`, `children`, `root`, `item`, `leaves`: leanassay finds nothing to mutate, or only parts that the functions above already cover.
- `distinct`: it takes a function, and `values_order` and `generate_count` depend on it.

When Rust starts to call another Lean function, add its theorems and its `#assay` line in the same change, or give the reason here.

## Commands

- `nix develop --command make check`: Lean generation, frontend (`vp run check`, `vp test run`, `vp build`), formatting, Clippy with and without the desktop window, Lean proofs, `leankeel`, generated files, `cargo test`.
- `nix develop --command make audit`: after every change to a Lean function or theorem.
- `nix build`: the wrapped Linux binary, tests included. After a change to `frontend/pnpm-lock.yaml`, update the `pnpmDeps` hash in `nix/package.nix`.
- `UPDATE_VECTORS=1 cargo test --test keys`: after a change to the keymap core.
- `cargo run -- schema get-graphql-schema --output text > schema.graphql`: after a change to the API.
- After a change to the `uses:` of a workflow, run `gh actions-lock --no-interactive` and commit `.github/workflows/actions.lock` with it.

New files must be known to git (`git add`) before `nix build` sees them, and `make check` compares the generated files with the index.
