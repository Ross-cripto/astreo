# Astreo

A desktop app to work with coding agents: your projects at the side, a task per change, and everything you need to trust what the agent did before it goes out.

It is starting over. What works today is an empty window; the [issues](https://github.com/Ross-cripto/astreo/issues) are the way from here, in order, and the [canvas](https://claude.ai/artifact/2mCqnUBQq3yUe5SQZTyU5h) has every screen.

## What it will do

- **Tasks.** Each one works in its own copy of the project, on its own branch.
- **Agents that stay inside.** The agent runs closed in by the system: it sees the task's copy, not your keys or the rest of your disk.
- **Changes you can read.** The diff with notes on its lines, and an audit that says what was checked and what was not.
- **Your own account.** You sign in to your own Claude Code. Astreo never sees the password.

## Run it

You need [rustup](https://rustup.rs). The first build installs the pinned Rust version by itself.

```sh
cargo run
```

On macOS you also need the Xcode command line tools; on Linux, the Vulkan, Wayland and xkbcommon libraries. Linux has not been tried yet.

## Built with

Rust and the crates of [Tern](https://github.com/stencil-hq/tern) (MIT): the window, the interface in CSS, the diffs and the terminal. They have no published releases, so `Cargo.toml` pins one commit.

The earlier Astreo, a review app for macOS, is in the [`mac`](https://github.com/Ross-cripto/astreo/tree/mac) branch.

## License

[GPL-3.0](LICENSE). Tern's license is in [LICENSE-TERN](LICENSE-TERN), and the fonts' are beside them in `crates/app/fonts`.
