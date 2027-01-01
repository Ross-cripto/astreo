# Astreo

A desktop app for anyone to work with coding agents (Claude Code, Codex), each closed in by the operating system. Rust and GPUI, on macOS and Linux. The work is in the GitHub issues, in order.

Two things decide every doubt: it looks and works **exactly** as designed, and it stays fast.

## Layout
- `crates/engine` (`astreo-engine`): what Astreo knows and does. No GPUI, no colours, no texts of the interface.
- `crates/ui` (`astreo-ui`): the design system. It knows nothing about projects, tasks or agents.
- `crates/app` (`astreo`): the window. It joins the other two.
- `vendor`: our copies of GPUI, with what the design needs and GPUI lacks. See `vendor/README.md`.

## The engine
- One thread owns the state (`State` in `engine.rs`). The window sends `Command`s and gets `Update`s: whole pictures, behind `Arc`, that never change once sent.
- Each part is a folder or a file of its own (`store`, `git`, `sandbox`, `agent`…) with its own types and tests. What it does with the state is an `impl State` in that file; `engine.rs` only gets the lines that call it.
- The engine's thread never waits for a disk, a process or the network: `State::work` for one thing, `State::back` for something that keeps telling.
- Errors are values the window can explain: an enum per part, never a text for the person. What a person reads is written in `crates/app`.

## Commands
- Check what you touch: `cargo check -p <crate>`, `cargo test -p astreo-engine --features sample <filter>`
- Format your crate only: `cargo fmt -p <crate>`. Never `cargo fmt --all`: it would rewrite `vendor`.
- Open it with the data of the drawings: `cargo run -p astreo --features sample -- --sample`

## Rules
- Code says what it does by its names. A comment only says why, or warns; never what the next line does, what changed or who asked.
- English in code, commits and issues. The words of the interface are in `crates/app/src/text`, in Spanish and English.
- No secrets, emails, names of people or paths of someone's computer.
- No placeholder that looks real: what does not work yet is not shown.
- Paths, commands and what an agent writes are data of others: never through a shell, never trusted as a path inside the project without checking it.
- macOS and Linux both, always. What differs goes behind `cfg` in one file per system.
- Commits: `type(scope): summary`, in lowercase and imperative.
