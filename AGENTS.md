# AGENTS.md

`t3deck` is a Rust and Tauri 2 desktop deck for one [T3 Code](https://github.com/pingdotgg/t3code) server (`t3 serve`). A sidebar with up to eight nested tiers (Miller columns) and Emacs-style keybindings stands beside the real T3 Code web UI.

## Architecture

- **One `t3 serve`**: switching between servers is out of scope.
- **Deck server** (`src/deck.rs`, `127.0.0.1:<port>`): the React page (`rust-embed`), the GraphQL API (`/api/graphql`), the live state (`/api/state`, and `/api/events` as server-sent events) and `POST /api/pair-local`.
- **Reverse proxy** (`src/proxy.rs`, `src/headers.rs`, `127.0.0.1:<proxy_port>`): gives the embedded T3 Code an origin of its own, relays HTTP and WebSocket traffic, and injects the bridge.
- **Bridge** (`src/bridge.js`): hides the sidebar of T3 Code, forwards configured keys, and navigates with `postMessage`.
- **Feed** (`src/stream.rs`): one state for the threads (over `t3wire`), the settings and the selection. Every change raises `revision`, and a page drops an older state that arrives late.
- **Settings** (`src/config.rs`): one TOML file, replaced in one step. A file that cannot be read stops the start and is never overwritten.
- **Frontend** (`frontend/`): React 19, TanStack Query, React Aria Components, Tailwind CSS v4 and `lucide-react`, built with `vite-plus` (`vp`), pnpm and Node 26.

## Rules

- The proxy rewrites `Origin` and `Referer` only when they name the proxy itself, narrows `frame-ancestors` to `'self'` and the deck, and leaves isolated pages alone.
- `POST /api/pair-local` needs the origin of the deck page and a loopback server. `/api/graphql` refuses every foreign `Origin`.
- `frontend/src/api.graphql` holds every operation. The live state is the answer of its `State` query, so events and answers have one shape.
- `frontend/src/interceptor.js` decides which keys leave a page. The deck page imports it, and `src/bridge.rs` inlines it into the bridge, so it must stay plain JavaScript with one `export function`. It never decides what a key does.
- Without `--proxy-port`, the port of the settings (4774 at first) is used, or a free port while it is taken. Browsers keep the session and the settings of T3 Code per origin. An explicit port is used or the start fails.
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
