//! Everything a message can hold, in one window.
//!
//! `cargo run -p astreo-ui --example markdown` opens it; `-- --slow` writes it a few letters at a
//! time, as an agent does. `-- --shot <folder>` saves pictures of it, dark and light, half written,
//! with a selection and under the pointer, without opening a window.

use std::{path::Path, sync::Arc, time::Duration};

use astreo_ui::{
	ActiveTheme, Appearance, Assets, MARKDOWN, Markdown, MarkdownEvent, TextExt, Token,
	markdown_keys,
};
use gpui::{
	App, AppContext, Bounds, Context, Entity, Focusable, HeadlessAppContext, InputEvent,
	KeyBinding, MouseMoveEvent, Render, TitlebarOptions, Window, WindowBounds, WindowOptions, div,
	point, prelude::*, px, size,
};

const MESSAGE: &str = r#"# Exportar a PDF

Cada receta tiene ya su botón **«Descargar PDF»**. Uso tu *hoja de impresión*, con la foto y los
pasos numerados, ~~con una librería nueva~~ sin librerías nuevas. El cambio está en
`src/receta/BotonPdf.tsx:12` y la idea viene de [la guía de impresión](https://developer.mozilla.org/docs/Web/CSS/@media).

## Qué cambié

- El botón en la página de la receta
- La hoja de impresión:
  1. La foto arriba
  2. Los pasos numerados, desde donde iban en la hoja anterior, también cuando la receta es larga
- [x] Pruebas en A4
- [ ] Pruebas en A5

> Si la receta no tiene foto, queda un hueco en blanco.
> > Dímelo y lo quito.

```rust
fn pages(steps: &[Step]) -> usize {
	// Twelve steps fit in a sheet.
	steps.len().div_ceil(12)
}
```

| Papel | Hojas | Probado |
|:------|------:|:-------:|
| A4    |     2 |   sí    |
| A5    |     4 | no, porque no hay ninguna impresora con ese papel a mano |

---

El HTML se ve como es: <b>esto no es negrita</b>, y ![una foto](https://example.com/foto.png) es un enlace.
שלום עולם, y مرحبا también.
"#;

struct Shown {
	markdown: Entity<Markdown>,
}

impl Render for Shown {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme();
		div()
			.id("message")
			.size_full()
			.overflow_y_scroll()
			.bg(theme.pane)
			.text_color(theme.text_1)
			.sans()
			.type_size(14., 21.)
			.text_pretty()
			.child(
				div()
					.max_w(px(656.))
					.px(px(18.))
					.py(px(14.))
					.child(self.markdown.clone()),
			)
	}
}

/// A few words coloured by hand, to show where the colours of a highlighter go.
fn colour(markdown: &mut Markdown, cx: &mut Context<Markdown>) {
	for block in markdown.code_blocks() {
		if block.language != "rust" {
			continue;
		}
		let words = [
			("fn", Token::Keyword),
			("pages", Token::Function),
			("Step", Token::Type),
			("usize", Token::Type),
			("// Twelve steps fit in a sheet.", Token::Comment),
			("12)", Token::Number),
		];
		let mut tokens: Vec<_> = words
			.iter()
			.filter_map(|(word, token)| {
				let start = block.text.find(word)?;
				Some((start..start + word.trim_end_matches(')').len(), *token))
			})
			.collect();
		tokens.sort_by_key(|(range, _)| range.start);
		markdown.highlight(block.index, Arc::clone(&block.text), tokens, cx);
	}
}

fn prepare(cx: &mut App) {
	astreo_ui::init(cx);
	let (copy, all) = if cfg!(target_os = "macos") {
		("cmd-c", "cmd-a")
	} else {
		("ctrl-c", "ctrl-a")
	};
	cx.bind_keys([
		KeyBinding::new(copy, markdown_keys::Copy, Some(MARKDOWN)),
		KeyBinding::new(all, markdown_keys::SelectAll, Some(MARKDOWN)),
		KeyBinding::new("right", markdown_keys::NextLink, Some(MARKDOWN)),
		KeyBinding::new("left", markdown_keys::PreviousLink, Some(MARKDOWN)),
		KeyBinding::new("enter", markdown_keys::OpenLink, Some(MARKDOWN)),
	]);
}

fn shown(window: &mut Window, text: &str, cx: &mut App) -> Entity<Shown> {
	let markdown = cx.new(|cx| {
		let mut markdown = Markdown::new("Copiar", cx).open_files();
		markdown.set_text(text, cx);
		colour(&mut markdown, cx);
		markdown
	});
	cx.subscribe(&markdown, |_, event, _| {
		let MarkdownEvent::OpenFile { path, line } = event;
		println!("open {path} {line:?}");
	})
	.detach();
	window.focus(&markdown.focus_handle(cx), cx);
	cx.new(|_| Shown { markdown })
}

fn main() {
	let arguments: Vec<String> = std::env::args().skip(1).collect();
	match arguments.iter().position(|argument| argument == "--shot") {
		Some(at) => shots(Path::new(arguments.get(at + 1).map_or(".", String::as_str))),
		None => open(arguments.iter().any(|argument| argument == "--slow")),
	}
}

fn open(slow: bool) {
	gpui_platform::application()
		.with_assets(Assets)
		.run(move |cx: &mut App| {
			prepare(cx);
			let options = WindowOptions {
				window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
					None,
					size(px(700.), px(900.)),
					cx,
				))),
				titlebar: Some(TitlebarOptions {
					title: Some("Markdown".into()),
					..Default::default()
				}),
				..Default::default()
			};
			cx.spawn(async move |cx| {
				cx.open_window(options, move |window, cx| {
					astreo_ui::set_appearance(Appearance::System, window, cx);
					let view = shown(window, if slow { "" } else { MESSAGE }, cx);
					if slow {
						write(view.read(cx).markdown.clone(), cx);
					}
					view
				})
				.await
				.expect("the system can open a window");
				cx.update(|cx| cx.activate(true));
			})
			.detach();
			cx.on_window_closed(|cx, _| cx.quit()).detach();
		});
}

/// Writes the message a few letters at a time.
fn write(markdown: Entity<Markdown>, cx: &mut App) {
	cx.spawn(async move |cx| {
		let mut end = 0;
		while end < MESSAGE.len() {
			end = (end + 4).min(MESSAGE.len());
			while !MESSAGE.is_char_boundary(end) {
				end += 1;
			}
			cx.background_executor()
				.timer(Duration::from_millis(25))
				.await;
			markdown.update(cx, |markdown, cx| {
				markdown.set_text(&MESSAGE[..end], cx);
				colour(markdown, cx);
			});
		}
	})
	.detach();
}

/// What is done to the window before its picture.
#[derive(Clone, Copy)]
enum Act {
	None,
	SelectAll,
	Point(f32, f32),
}

fn shots(folder: &Path) {
	let half = &MESSAGE[..MESSAGE.find("| A5").unwrap_or(MESSAGE.len()) + 4];
	let long = MESSAGE.repeat(250);
	let pictures = [
		("dark", Appearance::Dark, MESSAGE, Act::None),
		("light", Appearance::Light, MESSAGE, Act::None),
		("half", Appearance::Dark, half, Act::None),
		("selected", Appearance::Dark, MESSAGE, Act::SelectAll),
		("code", Appearance::Dark, MESSAGE, Act::Point(300., 440.)),
		("link", Appearance::Light, MESSAGE, Act::Point(320., 93.)),
		("long", Appearance::Dark, long.as_str(), Act::None),
	];
	std::fs::create_dir_all(folder).expect("the folder can be made");
	for (name, appearance, text, act) in pictures {
		let mut cx = HeadlessAppContext::with_platform(
			gpui_platform::current_platform(true).text_system(),
			Arc::new(Assets),
			gpui_platform::current_headless_renderer,
		);
		cx.update(prepare);
		let start = std::time::Instant::now();
		let window = cx
			.open_window(size(px(700.), px(1200.)), |window, cx| {
				astreo_ui::set_appearance(appearance, window, cx);
				shown(window, text, cx)
			})
			.expect("a window without a screen");
		cx.run_until_parked();
		cx.update_window(window.into(), |_, window, cx| {
			window.draw(cx).clear(cx);
			match act {
				Act::None => {}
				Act::SelectAll => window.dispatch_action(Box::new(markdown_keys::SelectAll), cx),
				Act::Point(x, y) => {
					let moved = MouseMoveEvent {
						position: point(px(x), px(y)),
						..Default::default()
					};
					window.dispatch_event(moved.to_platform_input(), cx);
				}
			}
		})
		.expect("the window is open");
		// Long enough for a hint to come out.
		cx.advance_clock(Duration::from_secs(2));
		cx.run_until_parked();
		let (image, first, again) = cx
			.update_window(window.into(), |_, window, cx| {
				window.refresh();
				window.draw(cx).clear(cx);
				let first = start.elapsed();
				let start = std::time::Instant::now();
				window.refresh();
				window.draw(cx).clear(cx);
				(window.render_to_image(), first, start.elapsed())
			})
			.expect("the window is open");
		println!(
			"{name}: {} KB, opened in {first:?}, a frame {again:?}",
			text.len() / 1024
		);
		image
			.expect("the picture can be drawn")
			.save(folder.join(format!("{name}.png")))
			.expect("the picture can be saved");
	}
}
