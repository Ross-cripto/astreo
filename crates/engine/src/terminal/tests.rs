use crate::testing::{PATIENCE, Patience};
use std::{
	process::Command,
	sync::Arc,
	thread,
	time::{Duration, Instant},
};

use alacritty_terminal::term::TermMode;

use super::*;

const SIZE: Size = Size {
	columns: 40,
	rows: 6,
	cell_width: 8,
	cell_height: 16,
};

struct Running {
	terminal: Terminal,
	screens: async_channel::Receiver<Arc<Screen>>,
	seen: Option<Arc<Screen>>,
}

fn sh(script: &str) -> Running {
	let mut command = Command::new("/bin/sh");
	command
		.args(["-c", script])
		.current_dir(std::env::temp_dir());
	let (terminal, screens) = Terminal::start(command, SIZE).unwrap();
	Running {
		terminal,
		screens,
		seen: None,
	}
}

impl Running {
	#[track_caller]
	fn until(&mut self, what: &str, is: impl Fn(&Screen) -> bool) -> Arc<Screen> {
		let patience = Patience::new();
		loop {
			if let Ok(screen) = self.screens.try_recv() {
				self.seen = Some(screen);
			}
			if let Some(screen) = self.seen.as_ref().filter(|screen| is(screen)) {
				return screen.clone();
			}
			patience.rest(format_args!("{what}: {:?}", self.seen));
		}
	}

	fn shows(&mut self, text: &str) -> Arc<Screen> {
		self.until(text, |screen| on(screen).contains(text))
	}
}

fn on(screen: &Screen) -> String {
	screen
		.lines
		.iter()
		.map(|line| line.text.as_str())
		.collect::<Vec<_>>()
		.join("\n")
}

#[test]
fn output_and_how_it_ended() {
	let mut running = sh("printf 'hola %s' $TERM; exit 7");
	let screen = running.until("the end", |screen| screen.exit.is_some());
	assert_eq!(screen.exit, Some(Exit::Code(7)));
	assert_eq!(screen.lines[0].text, "hola xterm-256color");
	assert_eq!(screen.cursor, None);

	let mut killed = sh("kill -TERM $$");
	let screen = killed.until("the end", |screen| screen.exit.is_some());
	assert_eq!(screen.exit, Some(Exit::Signal(libc::SIGTERM)));
}

#[test]
fn a_shell_that_waits_is_not_at_it_and_what_it_started_is() {
	let mut running =
		sh("echo ready; read line; sleep 60 & read line; kill $!; wait; echo gone; read line");
	let enter = || Key {
		name: "enter".into(),
		..Default::default()
	};
	running.shows("ready");
	assert!(!running.terminal.is_at_it());
	running.terminal.key(enter());
	let deadline = Instant::now() + PATIENCE;
	while !running.terminal.is_at_it() {
		assert!(
			Instant::now() < deadline,
			"the program to be at it did not come"
		);
		thread::sleep(Duration::from_millis(5));
	}
	running.terminal.key(enter());
	running.shows("gone");
	assert!(!running.terminal.is_at_it());
}

#[test]
fn typing_reaches_the_program() {
	let mut running = sh("read line; echo \"got <$line> $(stty size)\"");
	running.terminal.text("año");
	running.terminal.key(Key {
		name: "enter".into(),
		..Default::default()
	});
	running.shows("got <año> 6 40");
}

#[test]
fn looks_wide_characters_and_unchanged_lines() {
	let mut running = sh(
		"printf '\\033[1;32mok\\033[0m 日é🎉\\n\\033[38;5;200;48;2;1;2;3mx\\033[0m\\n'; read a; echo more",
	);
	let first = running.shows("x");
	let runs = &first.lines[0].runs;
	assert_eq!(runs[0].foreground, Color::Named(2));
	assert!(runs[0].attrs.bold);
	let placed: Vec<_> = runs
		.iter()
		.map(|run| {
			(
				run.column,
				run.cells,
				&first.lines[0].text[run.text.clone()],
			)
		})
		.collect();
	assert_eq!(
		placed,
		[
			(0, 2, "ok"),
			(2, 1, " "),
			(3, 2, "日"),
			(5, 1, "é"),
			(6, 2, "🎉"),
		]
	);
	assert_eq!(first.lines[1].runs[0].foreground, Color::Indexed(200));
	assert_eq!(first.lines[1].runs[0].background, Color::Rgb(1, 2, 3));
	running.terminal.key(Key {
		name: "enter".into(),
		..Default::default()
	});
	let second = running.shows("more");
	assert!(Arc::ptr_eq(&first.lines[0], &second.lines[0]));
}

#[test]
fn a_flood_keeps_bounded_history_and_few_pictures() {
	let started = Instant::now();
	let running = sh("seq 1 200000; echo done");
	let mut pictures = 0;
	let screen = loop {
		match running.screens.try_recv() {
			Ok(screen) => {
				pictures += 1;
				if screen.exit.is_some() {
					break screen;
				}
			}
			Err(_) => thread::sleep(Duration::from_millis(1)),
		}
		assert!(started.elapsed() < Duration::from_secs(60));
	};
	assert!(on(&screen).contains("200000\ndone"));
	assert_eq!(screen.history, 10_000);
	let frames = started.elapsed().as_millis() / 16 + 3;
	assert!(pictures <= frames, "{pictures} pictures in {frames} frames");
}

#[test]
fn the_last_it_wrote_is_read_with_its_history() {
	let mut running = sh("seq 1 30; read a");
	running.shows("30");
	let (_, text) = running.terminal.last_text(10).unwrap();
	assert_eq!(text.lines().next(), Some("22"));
	assert_eq!(text.lines().last(), Some("30"));
	let (_, all) = running.terminal.last_text(1000).unwrap();
	assert_eq!(all.lines().count(), 30);

	assert_eq!(sh("read a").terminal.last_text(10), None);
}

#[test]
fn history_scrolls_and_selects() {
	let mut running = sh("seq 1 30; read a");
	running.shows("30");
	running.terminal.wheel(Wheel {
		lines: 100,
		column: 0,
		row: 0,
		control: false,
		alt: false,
		shift: false,
	});
	let top = running.until("the top", |screen| screen.lines[0].text == "1");
	assert_eq!(top.scrolled, top.history);
	assert_eq!(top.cursor, None);

	let place = |column, row, right_half| Place {
		column,
		row,
		right_half,
	};
	running
		.terminal
		.select(Select::Start(place(0, 0, false), SelectBy::Cell));
	running.terminal.select(Select::Extend(place(1, 1, true)));
	assert_eq!(running.terminal.selected_text().unwrap(), "1\n2");
}

#[test]
fn a_link_ends_before_what_it_did_not_open() {
	let mut running = sh("echo '[(https://example.org/a[1](b))].), done'; read a");
	let screen = running.shows("done");
	let urls: Vec<_> = screen.links.iter().map(|link| &*link.url).collect();
	assert_eq!(urls, ["https://example.org/a[1](b)"]);
}

#[test]
fn links_are_found_whole() {
	let long = "https://example.org/a/very/long/path/that/wraps(1)";
	let mut running = sh(&format!(
		"echo '(see {long}).'; printf '\\033]8;;file:///etc/passwd\\033\\\\no\\033]8;;\\033\\\\ \\033]8;;https://example.org/x\\033\\\\yes\\033]8;;\\033\\\\\\n'; read a"
	));
	let screen = running.shows("yes");
	let urls: Vec<_> = screen.links.iter().map(|link| &*link.url).collect();
	assert_eq!(urls, [long, "https://example.org/x"]);
	assert_eq!(screen.links[0].spans.len(), 2);
	assert_eq!(
		screen.links[0].spans[0],
		LinkSpan {
			row: 0,
			start: 5,
			end: 40
		}
	);
}

#[test]
fn the_mouse_the_title_and_no_clipboard() {
	// `cat -v` shows what the terminal sends back.
	let mut running = sh(
		"stty -echo -icanon; printf '\\033]0;my\\007title\\033]2;a title\\007\\033]52;c;?\\007\\033]52;c;aGk=\\007\\033[?1000h\\033[?1006hready\\n'; cat -v",
	);
	let screen = running.shows("ready");
	assert!(screen.mouse);
	assert_eq!(screen.title.as_deref(), Some("a title"));
	running.terminal.mouse(Mouse {
		action: MouseAction::Press,
		button: Some(MouseButton::Left),
		column: 2,
		row: 3,
		control: false,
		alt: false,
		shift: false,
	});
	let screen = running.shows("[<0;3;4M");
	assert!(!on(&screen).contains("52;"), "{}", on(&screen));
}

fn alive(process: libc::pid_t) -> bool {
	// SAFETY: signal 0 only asks.
	unsafe { libc::kill(process, 0) == 0 }
}

#[test]
fn dropping_kills_every_job() {
	// `set -m` gives each job its own group, as an interactive shell does; one ignores the hang up.
	let mut running = sh(
		"set -m; sleep 60 & a=$!; (trap '' HUP; exec sleep 60) & b=$!; echo \"jobs $a $b .\"; wait",
	);
	let screen = running.shows(" .");
	let jobs: Vec<libc::pid_t> = on(&screen)
		.split_whitespace()
		.filter_map(|word| word.parse().ok())
		.collect();
	assert_eq!(jobs.len(), 2);
	assert!(jobs.iter().all(|&job| alive(job)));
	drop(running);
	let deadline = Instant::now() + PATIENCE;
	while jobs.iter().any(|&job| alive(job)) {
		assert!(Instant::now() < deadline, "a job survived");
		thread::sleep(Duration::from_millis(20));
	}
}

#[test]
fn a_command_that_does_not_exist() {
	let started = Terminal::start(Command::new("/nonexistent"), SIZE);
	assert!(matches!(started, Err(StartError::Command(_))));
}

#[test]
fn keys_as_xterm_sends_them() {
	let key = |name: &str, control, alt, shift| {
		input::key(
			&Key {
				name: name.into(),
				text: None,
				control,
				alt,
				shift,
			},
			TermMode::empty(),
		)
		.unwrap()
	};
	assert_eq!(key("up", false, false, false), b"\x1b[A");
	assert_eq!(key("left", true, false, false), b"\x1b[1;5D");
	assert_eq!(key("f5", false, false, true), b"\x1b[15;2~");
	assert_eq!(key("c", true, false, false), b"\x03");
	assert_eq!(key("b", false, true, false), b"\x1bb");
	assert_eq!(key("enter", false, false, true), b"\x1b\r");
	assert_eq!(key("tab", false, false, true), b"\x1b[Z");
	assert_eq!(key("backspace", false, true, false), b"\x1b\x7f");
	let application = input::key(
		&Key {
			name: "up".into(),
			..Default::default()
		},
		TermMode::APP_CURSOR,
	);
	assert_eq!(application.unwrap(), b"\x1bOA");
}

#[test]
fn a_paste_cannot_leave_its_bracket() {
	let pasted = input::paste("a\r\nb\x1b[201~c\x03", TermMode::BRACKETED_PASTE);
	assert_eq!(pasted, b"\x1b[200~a\rb[201~c\x1b[201~");
	assert_eq!(input::paste("a\nb", TermMode::empty()), b"a\rb");
}
