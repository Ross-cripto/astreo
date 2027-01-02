//! What a page asks for and a browser would show in a window of its own: its questions, the options
//! of a list and a colour.

use std::time::{Duration, Instant};

use astreo_engine::browser::{Answer, Asks, Choice, List};
use astreo_ui::{
	ActiveTheme, ButtonKind, Cursor, Field, FieldEvent, TextExt, button, field_area, float,
};
use gpui::{
	AnyElement, App, Bounds, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, Hsla,
	KeyDownEvent, Pixels, Render, Role, ScrollStrategy, SharedString, Subscription,
	UniformListScrollHandle, Window, anchored, deferred, div, point, prelude::*, px, rgb,
	uniform_list,
};

use crate::{backgrounds::walk, text::browser as text};

/// Letters typed closer than this are of the same word.
const SAME_WORD: Duration = Duration::from_millis(900);
const ROW: f32 = 26.;
const MOST_ROWS: usize = 12;

const COLORS: [u32; 24] = [
	0x000000, 0x3f3f46, 0x71717a, 0xa1a1aa, 0xd4d4d8, 0xffffff, 0x7f1d1d, 0xdc2626, 0xea580c,
	0xf59e0b, 0xfacc15, 0xfef08a, 0x14532d, 0x16a34a, 0x84cc16, 0x0d9488, 0x06b6d4, 0x0284c7,
	0x1e3a8a, 0x2563eb, 0x4f46e5, 0x7c3aed, 0xc026d3, 0xdb2777,
];

/// The person answered.
pub(super) struct AskEvent(pub Answer);

pub(super) struct AskView {
	asks: Asks,
	/// Who asks.
	address: String,
	/// The field of the page whose options are shown, in the window.
	place: Option<Bounds<Pixels>>,
	focus: FocusHandle,
	field: Option<(Entity<Field>, Subscription)>,
	/// The rows of a list: its options and the names of their groups.
	rows: Vec<Row>,
	/// The row where the keyboard is.
	at: Cursor,
	scroll: UniformListScrollHandle,
	sought: (String, Option<Instant>),
}

#[derive(Clone)]
enum Row {
	Group(SharedString),
	Option {
		index: usize,
		text: SharedString,
		disabled: bool,
		grouped: bool,
	},
}

impl EventEmitter<AskEvent> for AskView {}

impl AskView {
	pub fn new(asks: Asks, address: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
		let focus = cx.focus_handle();
		let written = match &asks {
			Asks::Prompt { value, .. } | Asks::Color { value } => Some(value.clone()),
			_ => None,
		};
		let field = written.map(|value| {
			let label = match &asks {
				Asks::Color { .. } => text::color(cx),
				_ => text::answer(cx),
			};
			let field = cx.new(|cx| {
				let mut field = Field::new(window, cx)
					.label(label)
					.text_to_edit(&value)
					.enter_sends();
				field.select_all(window, cx);
				field
			});
			let subscription = cx.subscribe(&field, |this, _, event, cx| match event {
				FieldEvent::Sent => this.accept(cx),
				FieldEvent::Changed => cx.notify(),
				FieldEvent::Cancelled => this.refuse(cx),
				_ => {}
			});
			(field, subscription)
		});
		let (rows, at) = match &asks {
			Asks::List(list) => rows(list),
			_ => (Vec::new(), None),
		};
		let scroll = UniformListScrollHandle::new();
		let mut cursor = Cursor::default();
		cursor.go(at);
		if let Some(at) = at {
			scroll.scroll_to_item(at, ScrollStrategy::Center);
		}
		Self {
			asks,
			address,
			place: None,
			focus,
			field,
			rows,
			at: cursor,
			scroll,
			sought: Default::default(),
		}
	}

	pub fn take_keyboard(&self, window: &mut Window, cx: &mut Context<Self>) {
		let first = match &self.field {
			Some((field, _)) => field.focus_handle(cx),
			None => self.focus.clone(),
		};
		window.focus(&first, cx);
	}

	pub fn set_place(&mut self, place: Option<Bounds<Pixels>>) {
		self.place = place;
	}

	fn written(&self, cx: &App) -> Option<String> {
		Some(self.field.as_ref()?.0.read(cx).text())
	}

	fn accept(&mut self, cx: &mut Context<Self>) {
		let written = self.written(cx);
		if matches!(self.asks, Asks::Color { .. }) {
			let Some(color) = written.as_deref().and_then(read_color) else {
				return;
			};
			cx.emit(AskEvent(Answer::Yes(Some(format!("#{color:06x}")))));
			return;
		}
		cx.emit(AskEvent(Answer::Yes(written)));
	}

	fn refuse(&mut self, cx: &mut Context<Self>) {
		cx.emit(AskEvent(Answer::No));
	}

	fn choose(&mut self, row: usize, cx: &mut Context<Self>) {
		if let Some(Row::Option {
			index,
			disabled: false,
			..
		}) = self.rows.get(row)
		{
			cx.emit(AskEvent(Answer::Choice(*index)));
		}
	}

	fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
		let keystroke = &event.keystroke;
		let modifiers = keystroke.modifiers;
		if modifiers.platform || modifiers.control {
			return;
		}
		if !matches!(self.asks, Asks::List(_)) {
			// Without a field, the keyboard is on the whole question.
			if keystroke.key == "enter" && self.focus.is_focused(window) {
				cx.stop_propagation();
				self.accept(cx);
			} else if keystroke.key == "tab" {
				walk(&self.focus, event, window, cx);
			}
			return;
		}
		let free = |row: &usize| {
			matches!(
				self.rows[*row],
				Row::Option {
					disabled: false,
					..
				}
			)
		};
		let count = self.rows.len();
		let rows = (0..count).filter(free);
		let mut cursor = self.at;
		let at = cursor.at().unwrap_or(0);
		match keystroke.key.as_str() {
			"down" => cursor.next(rows),
			"up" => cursor.previous(rows),
			"home" => cursor.first(rows),
			"end" => cursor.last(rows),
			"pagedown" => {
				if let Some(to) = ((at + MOST_ROWS).min(count - 1)..count).find(free) {
					cursor.go(to);
				}
			}
			"pageup" => {
				if let Some(to) = (0..=at.saturating_sub(MOST_ROWS)).rev().find(free) {
					cursor.go(to);
				}
			}
			"enter" | "space" if self.sought.0.is_empty() || keystroke.key == "enter" => {
				cx.stop_propagation();
				return self.choose(at, cx);
			}
			"tab" => {
				cx.stop_propagation();
				return self.choose(at, cx);
			}
			_ => match keystroke.key_char.clone() {
				Some(letters) => {
					if let Some(to) = self.seek(&letters) {
						cursor.go(to);
					}
				}
				None => return,
			},
		}
		cx.stop_propagation();
		self.at = cursor;
		if let Some(to) = cursor.at() {
			self.scroll.scroll_to_item(to, ScrollStrategy::Nearest);
			cx.notify();
		}
	}

	/// The next option that starts with what is being typed.
	fn seek(&mut self, letters: &str) -> Option<usize> {
		let now = Instant::now();
		let (sought, when) = &mut self.sought;
		if when.is_none_or(|when| now - when > SAME_WORD) {
			sought.clear();
		}
		*when = Some(now);
		sought.push_str(&letters.to_lowercase());
		let from = self.at.at().unwrap_or(0) + usize::from(sought.chars().count() == 1);
		let count = self.rows.len();
		(from..count)
			.chain(0..from.min(count))
			.find(|row| match &self.rows[*row] {
				Row::Option {
					text,
					disabled: false,
					..
				} => text.to_lowercase().starts_with(sought.as_str()),
				_ => false,
			})
	}

	fn list(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
		let place = self.place?;
		let theme = cx.theme();
		let at = self.at.at();
		let rows = self.rows.clone();
		let view = cx.entity();
		let shown = self.rows.len().clamp(1, MOST_ROWS);
		let list = uniform_list("options", rows.len(), move |range, _, cx| {
			let theme = cx.theme();
			range
				.map(|ix| {
					let row = div()
						.id(ix)
						.w_full()
						.flex()
						.items_center()
						.h(px(ROW))
						.px(px(9.))
						.rounded(px(6.))
						.whitespace_nowrap();
					match &rows[ix] {
						Row::Group(name) => row
							.type_size(12., 16.)
							.text_color(theme.text_3)
							.child(name.clone()),
						Row::Option {
							text,
							disabled,
							grouped,
							..
						} => {
							let (over, press) = (view.clone(), view.clone());
							row.role(Role::ListBoxOption)
								.aria_label(text.clone())
								.when(*grouped, |row| row.pl(px(18.)))
								.when(*disabled, |row| row.text_color(theme.text_3))
								.when(at == Some(ix), |row| row.bg(theme.fill_2))
								.when(!*disabled, |row| {
									row.on_mouse_move(move |_, _, cx| {
										over.update(cx, |view, cx| {
											if view.at.at() != Some(ix) {
												view.at.go(ix);
												cx.notify();
											}
										});
									})
									.on_click(
										move |_, _, cx| {
											press.update(cx, |view, cx| view.choose(ix, cx));
										},
									)
								})
								.child(div().min_w_0().truncate().child(text.clone()))
						}
					}
				})
				.collect()
		})
		.track_scroll(&self.scroll)
		.w_full()
		.h(px(ROW * shown as f32));
		let longest = self
			.rows
			.iter()
			.map(|row| match row {
				Row::Group(text) | Row::Option { text, .. } => text.chars().count(),
			})
			.max()
			.unwrap_or(0);
		// A list that is laid out row by row doesn't know how wide the others are.
		let wide = (longest as f32 * 7.2 + 40.).clamp(f32::from(place.size.width).max(120.), 480.);
		let gap = px(4.);
		let height = px(ROW * shown as f32 + 10.);
		let below = place.bottom() + gap;
		let top = if below + height > window.viewport_size().height - px(8.) {
			place.top() - gap - height
		} else {
			below
		};
		let list = float(cx)
			.id("list")
			.role(Role::ListBox)
			.track_focus(&self.focus)
			.occlude()
			.w(px(wide))
			.p(px(5.))
			.rounded(px(10.))
			.sans()
			.type_size(13., 16.)
			.text_color(theme.text_1)
			.child(list)
			.on_key_down(cx.listener(Self::key_down))
			.on_mouse_down_out(cx.listener(|view, _, _, cx| view.refuse(cx)));
		Some(
			deferred(
				anchored()
					.position(point(place.left(), top))
					.snap_to_window_with_margin(px(8.))
					.child(list),
			)
			.with_priority(2)
			.into_any_element(),
		)
	}

	fn question(&self, cx: &mut Context<Self>) -> AnyElement {
		let theme = cx.theme();
		let (words, accept, refuse) = match &self.asks {
			Asks::Alert { text: words } => (words.clone(), text::understood(cx), None),
			Asks::Confirm { text: words } | Asks::Prompt { text: words, .. } => {
				(words.clone(), text::accept(cx), Some(text::cancel(cx)))
			}
			Asks::Leave => (
				text::unsaved(cx).to_owned(),
				text::leave(cx),
				Some(text::stay(cx)),
			),
			Asks::Color { .. } => (String::new(), text::accept(cx), Some(text::cancel(cx))),
			Asks::List(_) | Asks::Files { .. } => return div().into_any_element(),
		};
		// What a page says is told from what Astreo says by who it comes from.
		let who = match &self.asks {
			Asks::Leave | Asks::Color { .. } => None,
			_ => Some(host(&self.address)),
		};
		let colors = matches!(self.asks, Asks::Color { .. }).then(|| self.colors(cx));
		let field = self.field.as_ref().map(|(field, _)| {
			field_area(field, cx)
				.flex()
				.items_center()
				.mt(px(10.))
				.h(px(32.))
				.px(px(10.))
				.rounded(px(8.))
				.bg(theme.fill_1)
				.shadow(vec![
					gpui::BoxShadow::new(px(0.), px(0.), theme.line_2)
						.spread_radius(px(1.))
						.inset(),
				])
				.child(field.clone())
		});
		div()
			.absolute()
			.inset_0()
			.occlude()
			.bg(gpui::black().opacity(0.4))
			.flex()
			.flex_col()
			.items_center()
			.pt(px(28.))
			.px(px(16.))
			.child(
				float(cx)
					.id("question")
					.role(Role::AlertDialog)
					.aria_label(SharedString::from(words.clone()))
					.track_focus(&self.focus)
					.on_key_down(cx.listener(Self::key_down))
					.w(px(360.))
					.max_w_full()
					.pt(px(14.))
					.px(px(16.))
					.pb(px(12.))
					.rounded(px(14.))
					.sans()
					.type_size(14., 20.)
					.text_color(theme.text_1)
					.children(who.map(|who| {
						div()
							.type_size(12., 16.)
							.mb(px(3.))
							.truncate()
							.text_color(theme.text_3)
							.child(who)
					}))
					.when(!words.is_empty(), |question| {
						question.child(
							div()
								.id("words")
								.max_h(px(240.))
								.overflow_y_scroll()
								.child(words),
						)
					})
					.children(colors)
					.children(field)
					.child(
						div()
							.flex()
							.justify_end()
							.gap(px(8.))
							.mt(px(14.))
							.children(refuse.map(|name| {
								button("refuse", name)
									.height(28.)
									.on_click(cx.listener(|view, _, _, cx| view.refuse(cx)))
							}))
							.child(
								button("accept", accept)
									.kind(ButtonKind::Main)
									.height(28.)
									.on_click(cx.listener(|view, _, _, cx| view.accept(cx))),
							),
					),
			)
			.into_any_element()
	}

	fn colors(&self, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let now = self.written(cx).as_deref().and_then(read_color);
		let ring = |color: Hsla, width: f32| {
			vec![gpui::BoxShadow::new(px(0.), px(0.), color).spread_radius(px(width))]
		};
		div()
			.grid()
			.grid_cols(12)
			.gap(px(7.))
			.children(COLORS.iter().enumerate().map(|(ix, color)| {
				let color = *color;
				let on = now == Some(color);
				div()
					.id(("color", ix))
					.role(Role::Button)
					.aria_label(SharedString::from(format!("#{color:06x}")))
					.tab_index(0)
					.size(px(20.))
					.rounded(px(5.))
					.focus_visible(|style| style.shadow(ring(theme.accent, 2.)))
					.bg(rgb(color))
					.shadow(if on {
						ring(theme.accent, 2.)
					} else {
						ring(theme.line_2, 1.)
					})
					.on_click(cx.listener(move |view, _, window, cx| {
						if let Some((field, _)) = &view.field {
							field.update(cx, |field, cx| {
								field.set_text(&format!("#{color:06x}"), window, cx);
							});
						}
						cx.notify();
					}))
			}))
	}
}

impl Focusable for AskView {
	fn focus_handle(&self, _: &App) -> FocusHandle {
		self.focus.clone()
	}
}

impl Render for AskView {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		match self.asks {
			Asks::List(_) => self.list(window, cx),
			_ => Some(self.question(cx)),
		}
		.unwrap_or_else(|| div().into_any_element())
	}
}

fn rows(list: &List) -> (Vec<Row>, Option<usize>) {
	let mut rows = Vec::with_capacity(list.options.len());
	let (mut at, mut group) = (None, None);
	for (
		index,
		Choice {
			text,
			group: of,
			disabled,
		},
	) in list.options.iter().enumerate()
	{
		if *of != group {
			group.clone_from(of);
			rows.extend(of.clone().map(|name| Row::Group(name.into())));
		}
		if list.chosen == Some(index) {
			at = Some(rows.len());
		}
		rows.push(Row::Option {
			index,
			// A row is one line.
			text: text.split_whitespace().collect::<Vec<_>>().join(" ").into(),
			disabled: *disabled,
			grouped: of.is_some(),
		});
	}
	(rows, at)
}

/// A colour as a page writes it: `#1a2b3c`, or `1a2b3c`, or `#abc`.
fn read_color(text: &str) -> Option<u32> {
	let digits = text.trim().trim_start_matches('#');
	if !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
		return None;
	}
	let number = u32::from_str_radix(digits, 16).ok()?;
	match digits.len() {
		6 => Some(number),
		3 => Some(((number & 0xf00) << 8 | (number & 0xf0) << 4 | number & 0xf) * 0x11),
		_ => None,
	}
}

/// Where a page comes from, in few words.
fn host(address: &str) -> String {
	address_in_two(address).0
}

/// Where a page comes from and, apart, what is asked there.
pub(crate) fn address_in_two(address: &str) -> (String, String) {
	let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
	let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
	let (host, path) = rest.split_at(end);
	let path = if path == "/" { "" } else { path };
	(host.to_owned(), path.to_owned())
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_colour_is_read_as_pages_write_it() {
		assert_eq!(read_color("#1a2b3c"), Some(0x1a2b3c));
		assert_eq!(read_color(" FFF "), Some(0xffffff));
		assert_eq!(read_color("#a1c"), Some(0xaa11cc));
		for other in ["", "#12", "#12345g", "+12345", "rebeccapurple"] {
			assert_eq!(read_color(other), None, "{other}");
		}
	}

	#[test]
	fn an_address_says_first_where_it_is() {
		let two = |address| {
			let (host, path) = address_in_two(address);
			[host, path]
		};
		assert_eq!(two("http://127.0.0.1:5173/"), ["127.0.0.1:5173", ""]);
		assert_eq!(
			two("https://shop.example/cart?a=/b"),
			["shop.example", "/cart?a=/b"]
		);
		assert_eq!(
			two("https://shop.example?a://b"),
			["shop.example", "?a://b"]
		);
		assert_eq!(two("about:blank"), ["about:blank", ""]);
	}

	#[test]
	fn the_options_of_a_list_go_under_the_name_of_their_group() {
		let option = |text: &str, group: Option<&str>| Choice {
			text: text.into(),
			group: group.map(Into::into),
			disabled: false,
		};
		let list = List {
			place: Default::default(),
			options: vec![
				option("none", None),
				option("red", Some("warm")),
				option("orange", Some("warm")),
				option("blue", Some("cold")),
			],
			chosen: Some(3),
		};
		let (rows, at) = rows(&list);
		let names: Vec<_> = rows
			.iter()
			.map(|row| match row {
				Row::Group(text) => format!("[{text}]"),
				Row::Option { text, .. } => text.to_string(),
			})
			.collect();
		assert_eq!(names, ["none", "[warm]", "red", "orange", "[cold]", "blue"]);
		assert_eq!(at, Some(5));
	}
}
