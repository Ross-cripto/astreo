# Astreo

A desktop app to work with coding agents: your projects at the side, a task per change, and everything you need to trust what the agent did before it goes out.

It runs on macOS and Linux. There is no release yet: for now you [build it](#run-it) yourself. It has been tried mostly with its tests, so expect rough edges.

## What it does

- **Tasks.** Each one works in its own copy of the project, on its own branch. Several run at once.
- **Agents that stay inside.** Claude Code or Codex runs closed in by the operating system (Seatbelt on macOS, bubblewrap on Linux): it sees the copy of its task, not your keys or the rest of your disk, and reaches only the sites you allow.
- **Keys it never sees.** You write them in Astreo, and they are put in on the way out, only for the site they are for.
- **Changes you can read.** The diff with notes on its lines, and an audit that says what was checked, what was not and what was stopped.
- **Guardrails.** Rules of each project that are checked by Astreo and not by the good will of the model.
- **Pull requests.** Written, sent and followed from the task. In a project of others, nothing goes out without your yes.
- **Bots.** They work by themselves on what you ask of them, at their hours, each with what it may do.
- **Another computer.** Work from this one with the projects of a PC that is always on.
- **Your own account.** You sign in to your own Claude Code or Codex, with its own command, in an account apart from the one you already use.

Every screen is in the [canvas](https://claude.ai/artifact/2mCqnUBQq3yUe5SQZTyU5h), and what is left in the [issues](https://github.com/Ross-cripto/astreo/issues).

## Run it

You need [rustup](https://rustup.rs), git, and Claude Code or Codex. The first build installs the pinned Rust version by itself.

```sh
cargo run --release
```

- **macOS:** also the Xcode command line tools.
- **Linux:** also the [packages GPUI lists](https://gpui.rs/docs/platforms/linux/), bubblewrap 0.8 or newer and `nsenter` (in util-linux). Ubuntu 24.04 lets bubblewrap work only with the profile in `packaging/linux/bwrap.apparmor`. Without them Astreo opens, but no agent starts: it never runs one without its wall.

To look around without an account or a project, with the example of the design:

```sh
cargo run --release --features sample -- --sample
```

On a computer that is always on or has no screen, `astreo --serve` runs it without a window and prints the command that lets another of your computers work with its projects.

## Built with

Rust and [GPUI](https://gpui.rs), the open source engine of the Zed editor (Apache-2.0), which opens the window and draws on the graphics card. What you see and what it does on top of that is Astreo's own.

The earlier Astreo, a review app for macOS, is in the [`mac`](https://github.com/Ross-cripto/astreo/tree/mac) branch.

## License

[GPL-3.0](LICENSE). The fonts keep their own, beside them in `crates/ui/assets/fonts`.
