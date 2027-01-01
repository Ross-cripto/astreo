//! The fields, to try them by hand: `cargo run -p astreo-ui --example field`.
//!
//! With `-- --shots <folder>` it opens no window and saves a picture of each thing a field does.

use std::{path::Path, sync::Arc, time::Instant};

use astreo_ui::{
	ActiveTheme, Appearance, Assets, BotColor, BotShape, Field, FieldEvent, FieldPiece, IconName,
	Mention, MenuKey, SANS, TextExt, bot, button, composer, field_area, float, icon, icon_button,
	set_appearance,
};
use gpui::{
	AnyWindowHandle, App, Bounds, Context, Entity, EntityInputHandler, Focusable,
	HeadlessAppContext, IntoElement, Keystroke, Render, Role, SharedString, Window, WindowBounds,
	WindowHandle, WindowOptions, div, prelude::*, px, size,
};

const SIZE: (f32, f32) = (860., 720.);
const FILES: [&str; 5] = [
	"Recipe.tsx",
	"RecipeList.tsx",
	"print.css",
	"export.ts",
	"README.md",
];
const ORDERS: [&str; 3] = ["plan", "review", "ship"];

struct Example {
	message: Entity<Field>,
	search: Entity<Field>,
	name: Entity<Field>,
	minutes: Entity<Field>,
	about: Entity<Field>,
	fixed: Entity<Field>,
	off: Entity<Field>,
	menu: Option<Menu>,
	said: Vec<SharedString>,
	is_light: bool,
	/// How wide the composer is.
	width: f32,
}

struct Menu {
	trigger: char,
	names: Vec<&'static str>,
	chosen: usize,
}

impl Example {
	fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
		let message = cx.new(|cx| {
			Field::new(window, cx)
				.type_size(14., 20.)
				.rows(1, 8)
				.enter_sends()
				.triggers("@/")
				.placeholder("Pide otro cambio o pregunta")
		});
		let search = cx.new(|cx| {
			Field::new(window, cx)
				.role(Role::SearchInput)
				.placeholder("Search a setting")
		});
		let name = cx.new(|cx| {
			Field::new(window, cx)
				.label("Name")
				.text_to_edit("recetario")
		});
		let minutes = cx.new(|cx| {
			Field::new(window, cx)
				.label("Minutes")
				.centered()
				.text_to_edit("30")
		});
		let about = cx.new(|cx| {
			Field::new(window, cx)
				.label("What it does")
				.type_size(13., 20.)
				.rows(2, 6)
				.text_to_edit("Looks at every pull request\nand says what it would change.")
		});
		let fixed = cx.new(|cx| {
			Field::new(window, cx)
				.label("Id")
				.read_only(true)
				.text_to_edit("7f3a-91")
		});
		let off = cx.new(|cx| {
			Field::new(window, cx)
				.label("Off")
				.disabled(true)
				.text_to_edit("Off")
		});
		for (name, field) in [
			("message", &message),
			("search", &search),
			("name", &name),
			("minutes", &minutes),
			("about", &about),
			("fixed", &fixed),
		] {
			cx.subscribe_in(field, window, move |this, field, event, window, cx| {
				this.hear(name, field, event, window, cx);
			})
			.detach();
		}
		window.focus(&message.focus_handle(cx), cx);
		Self {
			message,
			search,
			name,
			minutes,
			about,
			fixed,
			off,
			menu: None,
			said: Vec::new(),
			is_light: false,
			width: 490.5,
		}
	}

	fn hear(
		&mut self,
		name: &'static str,
		field: &Entity<Field>,
		event: &FieldEvent,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		match event {
			FieldEvent::Queried => {
				let query = field.read(cx).query();
				self.menu = query.and_then(|query| {
					let names = if query.trigger == '@' {
						&FILES[..]
					} else {
						&ORDERS[..]
					};
					let wanted = query.text.to_lowercase();
					let names: Vec<_> = names
						.iter()
						.copied()
						.filter(|name| name.to_lowercase().contains(&wanted))
						.collect();
					(!names.is_empty()).then_some(Menu {
						trigger: query.trigger,
						names,
						chosen: 0,
					})
				});
				let is_open = self.menu.is_some();
				field.update(cx, |field, _| field.set_menu_open(is_open));
			}
			FieldEvent::Menu(key) => {
				let Some(menu) = &mut self.menu else {
					return;
				};
				let count = menu.names.len();
				match key {
					MenuKey::Up => menu.chosen = (menu.chosen + count - 1) % count,
					MenuKey::Down => menu.chosen = (menu.chosen + 1) % count,
					MenuKey::Escape => {}
					MenuKey::Enter | MenuKey::Tab | MenuKey::Right => {
						let mention = mention(menu.trigger, menu.names[menu.chosen]);
						field.update(cx, |field, cx| field.insert_mention(mention, window, cx));
					}
				}
			}
			FieldEvent::Sent => {
				let text = field.read(cx).text();
				self.said.push(format!("{name} sent: {text:?}").into());
				if name == "message" {
					field.update(cx, |field, cx| field.clear(window, cx));
				}
			}
			FieldEvent::Changed => {}
			FieldEvent::Pasted(entries) => {
				self.said
					.push(format!("{name}: {} things pasted", entries.len()).into());
			}
			other => self.said.push(format!("{name}: {other:?}").into()),
		}
		let old = self.said.len().saturating_sub(7);
		self.said.drain(..old);
		cx.notify();
	}

	fn switch_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		self.is_light = !self.is_light;
		let appearance = if self.is_light {
			Appearance::Light
		} else {
			Appearance::Dark
		};
		set_appearance(appearance, window, cx);
		cx.notify();
	}
}

fn mention(trigger: char, name: &str) -> Mention {
	let mention = Mention::new(name.to_owned(), format!("{trigger}{name}")).label(name.to_owned());
	match trigger {
		'@' => mention.mark(13., |cx| {
			icon(IconName::File).size(13.).color(cx.theme().text_2)
		}),
		_ => mention.mark(13., |cx| {
			icon(IconName::Slash).size(13.).color(cx.theme().text_2)
		}),
	}
}

impl Render for Example {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme();
		let box_of = |field: &Entity<Field>| {
			field_area(field, cx)
				.flex()
				.items_center()
				.gap(px(8.))
				.px(px(10.))
				.h(px(32.))
				.rounded(px(7.))
				.bg(theme.fill_1)
				.border_1()
				.border_color(theme.line_2)
		};
		let row = |label: &'static str| {
			div()
				.flex()
				.items_center()
				.gap(px(12.))
				.child(div().w(px(90.)).text_color(theme.text_2).child(label))
		};
		let form =
			div()
				.flex()
				.flex_col()
				.gap(px(10.))
				.type_size(13., 20.)
				.child(
					box_of(&self.search)
						.h(px(28.))
						.px(px(9.))
						.child(icon(IconName::Search).size(13.).color(theme.text_3))
						.child(self.search.clone()),
				)
				.child(row("Name").child(box_of(&self.name).flex_1().child(self.name.clone())))
				.child(
					row("Minutes").child(
						box_of(&self.minutes)
							.w(px(54.))
							.h(px(26.))
							.child(self.minutes.clone()),
					),
				)
				.child(
					row("What it does").child(
						box_of(&self.about)
							.flex_1()
							.h_auto()
							.py(px(8.))
							.child(self.about.clone()),
					),
				)
				.child(
					row("Fixed, off")
						.child(box_of(&self.fixed).flex_1().child(self.fixed.clone()))
						.child(box_of(&self.off).flex_1().child(self.off.clone())),
				)
				.child(
					div()
						.flex()
						.gap(px(8.))
						.child(button("theme", "Switch theme").on_click(
							cx.listener(|this, _, window, cx| this.switch_theme(window, cx)),
						))
						.child(button("log", "Write 5,000 lines").on_click(cx.listener(
							|this, _, window, cx| {
								let text = log(5_000);
								this.message
									.update(cx, |field, cx| field.set_text(&text, window, cx));
							},
						))),
				)
				.children(self.said.iter().map(|said| {
					div()
						.type_size(12., 16.)
						.text_color(theme.text_3)
						.truncate()
						.child(said.clone())
				}));
		let menu = self.menu.as_ref().map(|menu| {
			float(cx)
				.absolute()
				.left_0()
				.right_0()
				.bottom_full()
				.mb(px(8.))
				.p(px(6.))
				.children(menu.names.iter().enumerate().map(|(ix, name)| {
					div()
						.px(px(8.))
						.py(px(5.))
						.rounded(px(6.))
						.type_size(13., 18.)
						.when(ix == menu.chosen, |row| row.bg(theme.fill_2))
						.child(*name)
				}))
		});
		let message = self.message.clone();
		div()
			.size_full()
			.relative()
			.bg(theme.pane)
			.text_color(theme.text_1)
			.font_family(SANS)
			.p(px(24.))
			.child(form)
			.child(
				div()
					.absolute()
					.left(px(40.))
					.bottom(px(40.))
					.w(px(self.width))
					.child(
						composer("")
							.field(&self.message)
							.child(div().h(px(28.)))
							.action(icon_button("send", IconName::Enter, "Send").on_click(
								move |_, window, cx| {
									window.focus(&message.focus_handle(cx), cx);
								},
							)),
					)
					.children(menu),
			)
	}
}

fn log(lines: usize) -> String {
	(0..lines)
		.map(|line| {
			let detail = "compiled the module and everything that depends on it, ";
			format!("{line:>5} [info] {}done\n", detail.repeat(line % 4))
		})
		.collect()
}

fn open(window: &mut Window, cx: &mut App) -> Entity<Example> {
	set_appearance(Appearance::Dark, window, cx);
	cx.new(|cx| Example::new(window, cx))
}

fn main() {
	let mut arguments = std::env::args().skip(1);
	if arguments.next().as_deref() == Some("--shots") {
		let folder = arguments.next().expect("say in which folder");
		return shots(Path::new(&folder));
	}
	gpui_platform::application()
		.with_assets(Assets)
		.run(|cx: &mut App| {
			astreo_ui::init(cx);
			let bounds = Bounds::centered(None, size(px(SIZE.0), px(SIZE.1)), cx);
			let options = WindowOptions {
				window_bounds: Some(WindowBounds::Windowed(bounds)),
				..Default::default()
			};
			cx.spawn(async move |cx| {
				cx.open_window(options, open)
					.await
					.expect("the window opens");
				cx.update(|cx| cx.activate(true));
			})
			.detach();
		});
}

struct Shots<'a> {
	cx: HeadlessAppContext,
	window: WindowHandle<Example>,
	folder: &'a Path,
}

fn shots(folder: &Path) {
	std::fs::create_dir_all(folder).expect("the folder can be made");
	let mut cx = HeadlessAppContext::with_platform(
		gpui_platform::current_platform(true).text_system(),
		Arc::new(Assets),
		gpui_platform::current_headless_renderer,
	);
	cx.update(astreo_ui::init);
	let window = cx
		.open_window(size(px(SIZE.0), px(SIZE.1)), open)
		.expect("the window opens");
	let mut shots = Shots { cx, window, folder };
	shots.with(|_, window, _| window.activate_window());
	shots.take("empty");

	shots.keys("h o l a space");
	shots.write(
		"esto es un mensaje largo que no cabe en una sola línea, así que sigue en la de abajo",
	);
	shots.take("wrapped");
	shots.keys("shift-up shift-up");
	shots.take("selected");
	shots.press_all();
	shots.keys("backspace");

	shots.write("Mira @rec");
	shots.take("query");
	shots.keys("down enter");
	shots.write("y pásale /pl");
	shots.keys("enter");
	shots.write("cuando acabes, que esto también tiene que bajar de línea");
	shots.take("mentions");
	shots.press_all();
	shots.take("mentions-selected");
	shots.keys("backspace");

	// What design/LlamarBuscar.png has written.
	shots.with(|example, window, cx| {
		example.width = 660.;
		let bot = Mention::new("revisor", "@Revisor")
			.label("Revisor")
			.mark(15., |_| {
				bot("revisor", BotShape::Ball, BotColor(0xe08a5b), 15.)
			});
		let file = mention('@', "imprimir.css").detail("40 a 58");
		let text = |text: &str| FieldPiece::Text(text.to_owned());
		let pieces = [
			FieldPiece::Mention(bot),
			text(" mira si "),
			FieldPiece::Mention(file),
			text(" recorta las fotos grandes de "),
		];
		example
			.message
			.update(cx, |field, cx| field.set_pieces(pieces, window, cx));
	});
	shots.write("@foto");
	shots.take("drawn");
	shots.with(|example, window, cx| {
		let long = mention('@', &"a/very/long/path/".repeat(8));
		example
			.message
			.update(cx, |field, cx| field.insert_mention(long, window, cx));
	});
	shots.take("cut");
	shots.with(|example, window, cx| {
		example.width = 490.5;
		example
			.message
			.update(cx, |field, cx| field.clear(window, cx));
	});

	shots.write("かな");
	shots.compose("にほんご", 0..2);
	shots.take("composing");
	shots.with(|example, window, cx| {
		example
			.message
			.update(cx, |field, cx| field.clear(window, cx));
	});
	shots.write("עברית and English שלום 👨‍👩‍👧‍👦 🇪🇸 👍🏽 é");
	shots.keys("left left");
	shots.take("directions");
	shots.press_all();
	shots.take("directions-selected");
	shots.keys("backspace");

	let text = log(5_000);
	let start = Instant::now();
	shots.with(move |example, window, cx| {
		example
			.message
			.update(cx, |field, cx| field.insert_text(&text, window, cx));
	});
	println!("5,000 lines pasted and painted in {:?}", start.elapsed());
	for keys in ["x", "backspace", "shift-enter", "up", "shift-up"] {
		let start = Instant::now();
		shots.keys(keys);
		println!("{keys} with 5,000 lines: {:?}", start.elapsed());
	}
	shots.take("log");
	shots.with(|example, window, cx| {
		example
			.message
			.update(cx, |field, cx| field.clear(window, cx));
		window.focus(&example.about.focus_handle(cx), cx);
	});
	shots.take("form");
	shots.with(|example, window, cx| example.switch_theme(window, cx));
	shots.take("form-light");
	shots.with(|example, window, cx| window.focus(&example.message.focus_handle(cx), cx));
	shots.write("Mira @rec");
	shots.keys("enter");
	shots.write("y dime");
	shots.keys("alt-shift-left");
	shots.take("light");
}

impl Shots<'_> {
	fn with(&mut self, act: impl FnOnce(&mut Example, &mut Window, &mut Context<Example>)) {
		self.window
			.update(&mut self.cx, |example, window, cx| act(example, window, cx))
			.expect("the window is open");
		self.draw();
	}

	fn draw(&mut self) {
		self.cx.run_until_parked();
		let window: AnyWindowHandle = self.window.into();
		self.cx
			.update_window(window, |_, window, cx| {
				window.refresh();
				window.draw(cx).clear(cx);
			})
			.expect("the window is open");
	}

	fn keys(&mut self, keys: &'static str) {
		let window: AnyWindowHandle = self.window.into();
		for key in keys.split(' ') {
			let key = Keystroke::parse(key).expect("the key exists");
			self.cx
				.update_window(window, |_, window, cx| window.dispatch_keystroke(key, cx))
				.expect("the window is open");
			self.draw();
		}
	}

	fn press_all(&mut self) {
		self.keys(if cfg!(target_os = "macos") {
			"cmd-a"
		} else {
			"ctrl-a"
		});
	}

	fn write(&mut self, text: &str) {
		let text = text.to_owned();
		self.with(|example, window, cx| {
			example.message.update(cx, |field, cx| {
				field.replace_text_in_range(None, &text, window, cx);
			});
		});
	}

	fn compose(&mut self, text: &str, selected: std::ops::Range<usize>) {
		let text = text.to_owned();
		self.with(|example, window, cx| {
			example.message.update(cx, |field, cx| {
				field.replace_and_mark_text_in_range(None, &text, Some(selected), window, cx);
			});
		});
	}

	fn take(&mut self, name: &str) {
		self.draw();
		let picture = self
			.cx
			.capture_screenshot(self.window.into())
			.expect("there is a picture");
		let path = self.folder.join(format!("{name}.png"));
		picture.save(&path).expect("the picture is saved");
		println!("{}", path.display());
	}
}
