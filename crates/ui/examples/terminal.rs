//! A terminal on your login shell, in a temporary folder.
//!
//! `cargo run -p astreo-ui --example terminal` opens it. With `--shot <folder>` it types a fixed
//! set of programs by itself, saves a picture of each and prints what it costs.

use std::{
	path::{Path, PathBuf},
	process::Command,
	rc::Rc,
	sync::Arc,
	time::{Duration, Instant},
};

use astreo_engine::terminal::{
	self as engine, Color, CursorShape, Key, Mouse, MouseAction, Place, Screen, Select, SelectBy,
	Size, Terminal, Wheel,
};
use astreo_ui::{
	ActiveTheme, TermColor, TermCursor, TermCursorShape, TermLink, TermMouseAction, TermRun,
	TermSelectBy, TermSelection, TerminalInput, TerminalPicture, TerminalView,
};
use gpui::{
	AnyWindowHandle, App, AsyncApp, Bounds, ClipboardItem, Context, Entity, Focusable, Keystroke,
	Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput, TitlebarOptions, Window,
	WindowBounds, WindowOptions, div, point, prelude::*, px, size,
};

/// The engine's screen, as the view wants to read it. Nothing is copied but the names of colours.
struct Shown(Arc<Screen>);

fn color(color: Color) -> TermColor {
	match color {
		Color::Default => TermColor::Default,
		Color::Named(index) => TermColor::Named(index),
		Color::Indexed(index) => TermColor::Indexed(index),
		Color::Rgb(r, g, b) => TermColor::Rgb(r, g, b),
	}
}

impl TerminalPicture for Shown {
	fn columns(&self) -> u16 {
		self.0.columns
	}

	fn rows(&self) -> u16 {
		self.0.rows
	}

	fn runs(&self, row: u16) -> impl Iterator<Item = TermRun<'_>> {
		let line = &self.0.lines[usize::from(row)];
		line.runs.iter().map(|run| TermRun {
			column: run.column,
			cells: run.cells,
			text: &line.text[run.text.clone()],
			foreground: color(run.foreground),
			background: color(run.background),
			bold: run.attrs.bold,
			dim: run.attrs.dim,
			italic: run.attrs.italic,
			underline: run.attrs.underline,
			curly: run.attrs.curly,
			strikeout: run.attrs.strikeout,
			inverse: run.attrs.inverse,
		})
	}

	fn cursor(&self) -> Option<TermCursor> {
		self.0.cursor.map(|cursor| TermCursor {
			column: cursor.column,
			row: cursor.row,
			cells: cursor.cells,
			shape: match cursor.shape {
				CursorShape::Block => TermCursorShape::Block,
				CursorShape::Underline => TermCursorShape::Underline,
				CursorShape::Beam => TermCursorShape::Beam,
				CursorShape::Hollow => TermCursorShape::Hollow,
			},
		})
	}

	fn selection(&self) -> Option<TermSelection> {
		self.0.selection.map(|selected| TermSelection {
			start: selected.start,
			end: selected.end,
			block: selected.block,
		})
	}

	fn link_at(&self, column: u16, row: u16) -> Option<TermLink> {
		let link = self.0.links.iter().find(|link| {
			link.spans
				.iter()
				.any(|span| span.row == row && (span.start..span.end).contains(&column))
		})?;
		Some(TermLink {
			url: link.url.to_string(),
			spans: link
				.spans
				.iter()
				.map(|span| (span.row, span.start, span.end))
				.collect(),
		})
	}

	fn wants_mouse(&self) -> bool {
		self.0.mouse
	}
}

fn pass_on(terminal: &Terminal, input: &TerminalInput, copies: bool, cx: &mut App) {
	match input.clone() {
		TerminalInput::Key {
			name,
			text,
			control,
			alt,
			shift,
		} => terminal.key(Key {
			name,
			text,
			control,
			alt,
			shift,
		}),
		TerminalInput::Text(text) => terminal.text(text),
		TerminalInput::Paste(text) => terminal.paste(text),
		TerminalInput::Copy => {
			if let Some(text) = terminal.selected_text().filter(|_| copies) {
				cx.write_to_clipboard(ClipboardItem::new_string(text));
			}
		}
		TerminalInput::Mouse {
			action,
			button,
			column,
			row,
			control,
			alt,
			shift,
		} => terminal.mouse(Mouse {
			action: match action {
				TermMouseAction::Press => MouseAction::Press,
				TermMouseAction::Release => MouseAction::Release,
				TermMouseAction::Move => MouseAction::Move,
			},
			button: match button {
				Some(MouseButton::Left) => Some(engine::MouseButton::Left),
				Some(MouseButton::Middle) => Some(engine::MouseButton::Middle),
				Some(MouseButton::Right) => Some(engine::MouseButton::Right),
				_ => None,
			},
			column,
			row,
			control,
			alt,
			shift,
		}),
		TerminalInput::Wheel {
			lines,
			column,
			row,
			control,
			alt,
			shift,
		} => terminal.wheel(Wheel {
			lines,
			column,
			row,
			control,
			alt,
			shift,
		}),
		TerminalInput::Select {
			column,
			row,
			right_half,
			start,
		} => {
			let place = Place {
				column,
				row,
				right_half,
			};
			terminal.select(match start {
				Some(by) => Select::Start(
					place,
					match by {
						TermSelectBy::Cell => SelectBy::Cell,
						TermSelectBy::Word => SelectBy::Word,
						TermSelectBy::Line => SelectBy::Line,
						TermSelectBy::Block => SelectBy::Block,
					},
				),
				None => Select::Extend(place),
			});
		}
		TerminalInput::Resize {
			columns,
			rows,
			cell_width,
			cell_height,
		} => terminal.resize(Size {
			columns,
			rows,
			cell_width,
			cell_height,
		}),
		TerminalInput::Focus(focused) => terminal.focus(focused),
		TerminalInput::OpenLink(url) => cx.open_url(&url),
	}
}

struct Pane {
	view: Entity<TerminalView<Shown>>,
}

impl Render for Pane {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		div()
			.size_full()
			.bg(cx.theme().pane)
			.child(self.view.clone())
	}
}

struct Opened {
	window: AnyWindowHandle,
	terminal: Rc<Terminal>,
	screens: Rc<std::cell::Cell<usize>>,
}

async fn open(cx: &mut AsyncApp, command: Command, copies: bool) -> Opened {
	let (terminal, screens) = Terminal::start(
		command,
		Size {
			columns: 80,
			rows: 24,
			cell_width: 15,
			cell_height: 38,
		},
	)
	.expect("the command starts");
	let terminal = Rc::new(terminal);
	let [r, g, b] = [0xa1u8; 3];
	terminal.colors([r, g, b], [0x0f, 0x0f, 0x12]);
	let received = Rc::new(std::cell::Cell::new(0));
	let bounds = cx.update(|cx| Bounds::centered(None, size(px(622.), px(816.)), cx));
	let options = WindowOptions {
		window_bounds: Some(WindowBounds::Windowed(bounds)),
		titlebar: Some(TitlebarOptions {
			title: Some("Terminal".into()),
			..Default::default()
		}),
		..Default::default()
	};
	let (input, count) = (terminal.clone(), received.clone());
	let window = cx
		.open_window(options, move |window, cx| {
			let view = cx.new(|cx| TerminalView::new(window, cx));
			cx.subscribe(&view, move |_, event: &TerminalInput, cx| {
				pass_on(&input, event, copies, cx);
			})
			.detach();
			let shown = view.downgrade();
			cx.spawn(async move |cx| {
				while let Ok(screen) = screens.recv().await {
					count.set(count.get() + 1);
					if shown
						.update(cx, |view, cx| view.set_picture(Shown(screen), cx))
						.is_err()
					{
						break;
					}
				}
			})
			.detach();
			window.focus(&view.read(cx).focus_handle(cx), cx);
			cx.new(|_| Pane { view })
		})
		.await
		.expect("the window opens");
	Opened {
		window: window.into(),
		terminal,
		screens: received,
	}
}

fn shell(folder: &Path, plain: bool) -> Command {
	let shell = std::env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into());
	let mut command = Command::new(shell);
	command.arg("-l").current_dir(folder);
	if plain {
		// For the pictures, a prompt like the design's and none of anybody's own setup.
		command.env("ZDOTDIR", folder).env_remove("PS1");
	}
	command
}

/// The screen of the design, as a program would print it.
const DRAWING: &str = r#"
p() { printf '\033[32m❯\033[0m \033[1m%s\033[0m\n' "$1"; }
t() { printf ' \033[32m✓\033[0m %-26s\033[90m%s\033[0m\n' "$1" "$2"; }
p 'npm test'
t pruebas/Receta.test.tsx ' 21 pruebas   1,2 s'
t pruebas/Pasos.test.tsx ' 34 pruebas   0,8 s'
t pruebas/pdf.test.ts ' 11 pruebas   6,4 s'
t pruebas/compra.test.ts ' 18 pruebas   0,5 s'
t pruebas/buscar.test.ts ' 12 pruebas   0,4 s'
t pruebas/unidades.test.ts ' 15 pruebas   0,3 s'
t pruebas/datos.test.ts '  9 pruebas   0,6 s'
t pruebas/tiempo.test.ts '  7 pruebas   0,2 s'
t pruebas/Lista.test.tsx '  8 pruebas   0,9 s'
t pruebas/Foto.test.tsx '  5 pruebas   0,7 s'
t pruebas/App.test.tsx '  4 pruebas   1,1 s'
t pruebas/Hueco.test.tsx '  4 pruebas   0,3 s'
printf '\n \033[90mPruebas\033[0m  \033[32m148 bien\033[0m   \033[90mTiempo\033[0m  41,3 s\n\n'
p 'npm run pdf cocido'
printf ' cocido.pdf   \033[90m2 hojas   184 KB   1,3 s\033[0m\n\n'
p 'git status --short'
for f in Foto Pasos Receta; do printf ' \033[33mM\033[0m src/receta/%s.tsx\n' $f; done
printf ' \033[33mM\033[0m src/receta/imprimir.css\n \033[32mA\033[0m src/receta/BotonPdf.tsx\n \033[33mM\033[0m pruebas/Receta.test.tsx\n\n'
printf '\033[32m❯\033[0m '
read wait
"#;

const NOTES: &str = "Árbol, pingüino, señal: ¿cómo estás?\n\
Emoji 🎉 🚀 ✅ ❤️ and CJK 日本語テキスト ok\n\
e\u{301} combining, ① ✓ ❯ → …\n\
See https://example.org/docs_(v2).\n";

const BOXES: &str = "┌──────────┬──────────┐  ╭────────╮\n\
│ cell     │ \u{2588}\u{2588}\u{2593}\u{2593}\u{2592}\u{2592}\u{2591}\u{2591} │  │ round  │\n\
├──────────┼──────────┤  ╰────────╯\n\
│ ▀▀▄▄▌▌▐▐ │ ▁▂▃▄▅▆▇█ │  ╱╲╳ ┄┄┆┆\n\
└──────────┴──────────┘  ▖▗▘▝▙▛▜▟▚▞\n\
╔════╦════╗ ┏━━━┳━━━┓ ╒═╤═╕ ╓─╥─╖\n\
║    ║    ║ ┃   ┃   ┃ ╞═╪═╡ ╟─╫─╢\n\
╠════╬════╣ ┣━━━╋━━━┫ ╘═╧═╛ ╙─╨─╜\n\
╚════╩════╝ ┗━━━┻━━━┛ ╴╵╶╷ ╼╽╾╿\n";

fn main() {
	let mut args = std::env::args().skip(1);
	let shots = (args.next().as_deref() == Some("--shot"))
		.then(|| args.next().map(PathBuf::from))
		.flatten();
	let folder = std::env::temp_dir().join(format!("astreo-terminal-{}", std::process::id()));
	std::fs::create_dir_all(&folder).expect("a temporary folder");
	for (name, text) in [
		("notas.txt", NOTES),
		("cajas.txt", BOXES),
		("drawing.sh", DRAWING),
		(
			".zshrc",
			"PROMPT='%F{green}❯%f %B'\nunset zle_bracketed_paste\npreexec() { print -n '\\e[0m' }\n",
		),
	] {
		std::fs::write(folder.join(name), text).expect("a file in the folder");
	}

	let temporary = folder.clone();
	gpui_platform::application().run(move |cx: &mut App| {
		astreo_ui::init(cx);
		cx.on_window_closed(|cx, _| {
			if cx.windows().is_empty() {
				cx.quit();
			}
		})
		.detach();
		cx.activate(true);
		match shots {
			None => {
				let command = shell(&temporary, false);
				cx.spawn(async move |cx| {
					open(cx, command, true).await;
				})
				.detach();
			}
			Some(shots) => {
				cx.spawn(async move |cx| {
					script(&temporary, &shots, cx).await;
					cx.update(|cx| cx.quit());
				})
				.detach();
			}
		}
	});
	std::fs::remove_dir_all(folder).ok();
}

async fn pause(cx: &AsyncApp, milliseconds: u64) {
	cx.background_executor()
		.timer(Duration::from_millis(milliseconds))
		.await;
}

fn save(cx: &mut AsyncApp, window: AnyWindowHandle, path: PathBuf) {
	cx.update_window(window, |_, window, cx| {
		window.refresh();
		window.draw(cx).clear(cx);
		window
			.render_to_image()
			.expect("the frame renders")
			.save(&path)
			.expect("the picture is saved");
	})
	.expect("the window is open");
	println!("{}", path.display());
}

/// Types through the window, so the keys take the same way as the person's.
fn keys(cx: &mut AsyncApp, window: AnyWindowHandle, strokes: &'static [&'static str]) {
	cx.update_window(window, |_, window, cx| {
		for stroke in strokes {
			let mut key = Keystroke::parse(stroke).expect("a keystroke");
			if key.modifiers == Modifiers::default() && key.key.chars().count() == 1 {
				key.key_char = Some(key.key.clone());
			}
			window.dispatch_keystroke(key, cx);
		}
	})
	.expect("the window is open");
}

fn line(cx: &mut AsyncApp, opened: &Opened, text: &str) {
	opened.terminal.text(text);
	keys(cx, opened.window, &["enter"]);
}

fn click(cx: &mut AsyncApp, window: AnyWindowHandle, column: f32, row: f32, count: usize) {
	cx.update_window(window, |_, window, cx| {
		let position = point(px(16. + 7.5 * column), px(12. + 19. * row + 9.));
		window.dispatch_event(
			PlatformInput::MouseDown(MouseDownEvent {
				button: MouseButton::Left,
				position,
				click_count: count,
				..Default::default()
			}),
			cx,
		);
		window.dispatch_event(
			PlatformInput::MouseUp(MouseUpEvent {
				button: MouseButton::Left,
				position,
				click_count: count,
				..Default::default()
			}),
			cx,
		);
	})
	.expect("the window is open");
}

/// Processor seconds and resident megabytes of this process.
fn cost() -> (f64, f64) {
	let out = Command::new("ps")
		.args(["-o", "time=,rss=", "-p", &std::process::id().to_string()])
		.output()
		.expect("ps runs");
	let out = String::from_utf8_lossy(&out.stdout);
	let mut words = out.split_whitespace();
	let seconds = words.next().map_or(0., |time| {
		time.split(':')
			.fold(0., |all, part| all * 60. + part.parse().unwrap_or(0.))
	});
	let kilobytes: f64 = words.next().and_then(|n| n.parse().ok()).unwrap_or(0.);
	(seconds, kilobytes / 1024.)
}

async fn script(folder: &Path, shots: &Path, cx: &mut AsyncApp) {
	std::fs::create_dir_all(shots).expect("the folder of the pictures");

	let mut drawing = Command::new("/bin/sh");
	drawing.arg("drawing.sh").current_dir(folder);
	let drawing = open(cx, drawing, false).await;
	pause(cx, 1200).await;
	save(cx, drawing.window, shots.join("drawing.png"));

	let opened = open(cx, shell(folder, true), false).await;
	let window = opened.window;
	cx.update_window(drawing.window, |_, window, _| window.remove_window())
		.ok();
	pause(cx, 1500).await;
	keys(cx, window, &["l", "s", "space", "-", "l", "a"]);
	line(cx, &opened, " --color=always");
	pause(cx, 300).await;
	line(cx, &opened, "cat notas.txt cajas.txt");
	pause(cx, 800).await;
	save(cx, window, shots.join("text.png"));

	line(cx, &opened, "clear; cat notas.txt");
	pause(cx, 500).await;
	click(cx, window, 9., 0., 2);
	pause(cx, 200).await;
	println!("double click: {:?}", opened.terminal.selected_text());
	click(cx, window, 9., 1., 3);
	pause(cx, 200).await;
	println!("triple click: {:?}", opened.terminal.selected_text());
	save(cx, window, shots.join("selection.png"));

	line(
		cx,
		&opened,
		"clear; vim -u NONE -c 'syntax on | set number' drawing.sh",
	);
	pause(cx, 1500).await;
	save(cx, window, shots.join("vim.png"));
	keys(cx, window, &["escape", ":", "q", "!", "enter"]);
	pause(cx, 500).await;
	line(cx, &opened, "less -N drawing.sh");
	pause(cx, 800).await;
	save(cx, window, shots.join("less.png"));
	keys(cx, window, &["q"]);
	pause(cx, 500).await;

	let (_, rest_memory) = cost();
	println!("before the flood: {rest_memory:.0} MB");
	let started = Instant::now();
	line(cx, &opened, "clear; yes | head -200000; echo flood over");
	pause(cx, 1500).await;
	save(cx, window, shots.join("flood.png"));
	println!("head took under {:?}", started.elapsed());

	line(
		cx,
		&opened,
		"yes 'a line of a build log that never ends, with some text in it'",
	);
	pause(cx, 2000).await;
	let (before, _) = cost();
	let (seen, started) = (opened.screens.get(), Instant::now());
	pause(cx, 5000).await;
	let (after, memory) = cost();
	let seconds = started.elapsed().as_secs_f64();
	println!(
		"endless yes: {:.0}% CPU, {memory:.0} MB, {:.1} screens a second",
		100. * (after - before) / seconds,
		(opened.screens.get() - seen) as f64 / seconds,
	);
	let draws = cx
		.update_window(window, |_, window, cx| {
			let started = Instant::now();
			for _ in 0..30 {
				window.refresh();
				window.draw(cx).clear(cx);
			}
			started.elapsed() / 30
		})
		.expect("the window is open");
	println!("one frame of a full screen: {draws:?}");
	keys(cx, window, &["ctrl-c"]);
	pause(cx, 2000).await;
	save(cx, window, shots.join("stopped.png"));

	let (before, _) = cost();
	let seen = opened.screens.get();
	pause(cx, 10_000).await;
	let (after, memory) = cost();
	println!(
		"at rest: {:.2}% CPU over 10 s, {memory:.0} MB, {} screens",
		100. * (after - before) / 10.,
		opened.screens.get() - seen,
	);
}
