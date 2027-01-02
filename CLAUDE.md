# Astreo

A desktop app for anyone to work with coding agents (Claude Code, Codex), each closed in by the operating system. Rust and GPUI, on macOS and Linux. The work is in the GitHub issues, in order.

Two things decide every doubt: it looks and works **exactly** as designed, and it stays fast.

## Layout
- `crates/engine` (`astreo-engine`): what Astreo knows and does. No GPUI, no colours, no texts of the interface. The data of the drawings is behind the `sample` feature; what the tour also shows is `example.rs`, always there.
- `crates/syntax` (`astreo-syntax`): what each piece of code is (tree-sitter and its grammars). It knows nothing of the engine, which exports again what the rest uses.
- `crates/ui` (`astreo-ui`): the design system. It knows nothing about projects, tasks or agents.
- `crates/app` (`astreo`): the window. It joins the other two.
- `vendor`: our copies of GPUI, with what the design needs and GPUI lacks. See `vendor/README.md`.

## The engine
- One thread owns the state (`State` in `engine.rs`). The window sends `Command`s and gets `Update`s: whole pictures, behind `Arc`, that never change once sent.
- Each part is a folder or a file of its own (`store`, `git`, `sandbox`, `agent`…) with its own types and tests. What it does with the state is an `impl State` in that file; `engine.rs` only gets the lines that call it.
- The engine's thread never waits for a disk, a process or the network: `State::work` for one thing (`work_or` when something waits for it, to put that back if the job panics), `State::back` for something that keeps telling.
- A program that runs to its end goes through `computer::run`, with its time limit; every program is started with `apart()` or after `prepare_to_fork()`, and a test says so.
- A file that has to be there whole goes through `replace`, `Private` or `Shared`; what is written in a folder that an agent can write may have to be made outside of it.
- A task at work is in `desk/`: what is said to it makes its copy (`git`), raises its wall (`sandbox`) and starts its agent (`agent`) inside. Everything a task runs goes inside that wall, and nothing runs on after the task or the app is closed (`Engine::close`).
- A new `Command` goes in `engine.rs` (the enum and `handle`), in `road` of `link/remote.rs`, which says how it gets there from a device, and in `is_for_this_computer` of `link/visit.rs` if only who is at the computer may ask for it. If it carries a secret, `kept` of `link/asked.rs` must not write it.
- A new `Update` goes in `engine.rs`, in `Audience::of` of `clients.rs`, in `key` of `link/visit.rs` and in `AppState`. A change in either, or in what they carry, makes the test of `link/travels.rs` fail: write there what it says, and raise `PROTOCOL` of `link/talk.rs` if a release has that number.
- The database grows by adding to the end of `MIGRATIONS` in `store/schema.rs`; one that is out is never changed.
- Errors are values the window can explain: an enum per part, never a text for the person. What a person reads is written in `crates/app`.

## The window
- `AppState` (`state.rs`) holds what the engine last said and emits `Changed`; a view asks for the part it shows and is told only about that. Nothing else talks to the engine.
- A screen is a file or a folder in `screens/`, an entity with its own `render`, a variant of `Screen` and a line in `screens::build`. What goes over the screen is a `Layer`. Long lists are `list` or `uniform_list`, and each screen is `cached`, so a change repaints one piece.
- Build with the pieces of `crates/ui` (`button`, `icon_button`, `card`, `float`, `chip`, `segmented`, `composer`, `bot`…). A new piece goes there if two screens use it; colours come only from `Theme`.
- What failed, or is in the way, is said in one short line where it happened, with a button only when pressing it can change something (`text/failure.rs`, `text/halt.rs`).
- Words: `text/<area>.rs`, with `texts!`, Spanish and English side by side. Keys and their actions: `actions.rs`, always with `key()`, so `secondary` is ⌘ on macOS and Ctrl on Linux.
- An icon alone has its name in a hint (`.hint(…)`), and everything that is clicked can be reached with the keyboard.

## The drawings
- `design/<Name>.png` is how a screen looks, at twice its size, and `design/<Name>.html` has every measure and colour. The folder is not in the repo.
- To compare: add the screen to the list of its area in `boards.rs` and run `cargo run -p astreo --features sample --example capture -- <Name>`. It writes `target/capture/<Name>.png` and `<Name>.diff.png` and says how much differs. A finished screen is under 0.2 %.
- In the drawings an element with a border is that much bigger than its `height` unless it says `border-box`; here the border is always inside.

## Commands
- Check what you touch: `cargo check -p <crate>`, `cargo test -p astreo-engine --features sample <filter>`
- Format your crate only: `cargo fmt -p <crate>`. Never `cargo fmt --all`: it would rewrite `vendor`.
- Try an agent for real without the window: `cargo run -p astreo-engine --example work -- <empty folder> <project> <what to do>`
- A test waits with what `testing.rs` of its crate has (`eventually`, `heard`, `Patience`; `until` in the app), which gives up at the same limit everywhere. Never a limit or a loop of its own.
- GitHub builds and tests every push to `main` on macOS and Linux (`.github/workflows/check.yml`).
- Open it with the data of the drawings: `cargo run -p astreo --features sample -- --sample`

## Rules
- Code says what it does by its names. A comment only says why, or warns; never what the next line does, what changed or who asked.
- English in code, commits and issues. The words of the interface are in `crates/app/src/text`, in Spanish and English.
- No secrets, emails, names of people or paths of someone's computer.
- No placeholder that looks real: what does not work yet is not shown.
- Paths, commands and what an agent writes are data of others: never through a shell, never trusted as a path inside the project without checking it.
- macOS and Linux both, always. What differs goes behind `cfg` in one file per system.
- Commits: `type(scope): summary`, in lowercase and imperative.
