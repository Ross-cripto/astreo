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

On macOS you also need the Xcode command line tools; on Linux, the [packages GPUI lists](https://gpui.rs/docs/platforms/linux/). Linux has not been tried yet.

On a computer that is always on or has no screen, `astreo --serve` runs it without a window and prints the command that lets another of your computers work with its projects.

## Built with

Rust and [GPUI](https://gpui.rs), the open source engine of the Zed editor (Apache-2.0), which opens the window and draws on the graphics card. What you see and what it does on top of that is Astreo's own.

The earlier Astreo, a review app for macOS, is in the [`mac`](https://github.com/Ross-cripto/astreo/tree/mac) branch.

## License

[GPL-3.0](LICENSE). The fonts keep their own, beside them in `crates/app/fonts`.
