//! Some code in a window, with the mouse and the keys.

use std::time::Instant;

use gpui::{
	Entity, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, ScrollDelta, ScrollEvent,
	TestAppContext, VisualTestContext, point,
};

use super::*;

const LEFT: f32 = 20.;
const TOP: f32 = 30.;
const HEIGHT: f32 = 300.;
const ROW: f32 = 21.;

struct Page(Entity<CodeView>);

impl Render for Page {
	fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
		let code = div().absolute().left(px(LEFT)).top(px(TOP));
		let code = code.w(px(400.)).h(px(HEIGHT)).child(self.0.clone());
		div().size_full().child(code)
	}
}

struct Desk<'a> {
	view: Entity<CodeView>,
	cx: &'a mut VisualTestContext,
}

fn open(
	cx: &mut TestAppContext,
	count: usize,
	text: impl Fn(usize) -> String + 'static,
) -> Desk<'_> {
	cx.update(crate::init);
	let (page, cx) = cx.add_window_view(|_, cx| {
		Page(cx.new(|cx| {
			let mut view = CodeView::new(CodeShape::File, "code", cx);
			view.set_rows(count, rows(text), cx);
			view
		}))
	});
	let view = page.read_with(cx, |page, _| page.0.clone());
	cx.run_until_parked();
	Desk { view, cx }
}

fn rows(text: impl Fn(usize) -> String + 'static) -> impl Fn(usize) -> CodeRow + 'static {
	move |row| CodeRow {
		number: Some(row as u32 + 1),
		text: text(row).into(),
		..CodeRow::default()
	}
}

impl Desk<'_> {
	/// Just before a letter of a row in sight.
	fn place(&self, row: f32, letter: f32) -> Point<Pixels> {
		// The font of the tests has letters as wide as 0.6 of its size.
		let x = LEFT + 66. + letter * 13. * 0.6;
		point(px(x), px(TOP + 8. + (row + 0.5) * ROW))
	}

	fn click(&mut self, at: Point<Pixels>, count: usize, modifiers: Modifiers) {
		self.cx.simulate_event(MouseDownEvent {
			position: at,
			modifiers,
			button: MouseButton::Left,
			click_count: count,
			first_mouse: false,
		});
		self.cx.simulate_event(MouseUpEvent {
			position: at,
			modifiers,
			button: MouseButton::Left,
			click_count: count,
		});
	}

	fn drag(&mut self, from: Point<Pixels>, to: Point<Pixels>) {
		let none = Modifiers::none();
		self.cx.simulate_mouse_down(from, MouseButton::Left, none);
		self.cx.simulate_mouse_move(to, MouseButton::Left, none);
		self.cx.simulate_mouse_up(to, MouseButton::Left, none);
	}

	fn wheel(&mut self, x: f32, y: f32) {
		self.cx.simulate_event(ScrollEvent {
			position: self.place(1., 1.),
			delta: ScrollDelta::Pixels(point(px(x), px(y))),
			..Default::default()
		});
	}

	fn act<R>(&mut self, act: impl FnOnce(&mut CodeView, &mut Context<CodeView>) -> R) -> R {
		let done = self.view.update(self.cx, act);
		self.cx.run_until_parked();
		done
	}

	fn selected(&self) -> String {
		self.view.read_with(self.cx, |view, _| view.selected_text())
	}
}

#[gpui::test]
fn a_drag_takes_the_text_between_its_ends(cx: &mut TestAppContext) {
	let mut desk = open(cx, 3, |row| {
		["fn one()", "", "\tlet é = 2;"][row].to_owned()
	});
	let (from, to) = (desk.place(0., 3.), desk.place(2., 9.));
	desk.drag(from, to);
	assert_eq!(desk.selected(), "one()\n\n\tlet é");
	desk.drag(to, from);
	assert_eq!(desk.selected(), "one()\n\n\tlet é");
	// Past the last line there is nothing more to take.
	let below = desk.place(9., 0.);
	desk.drag(from, below);
	assert_eq!(desk.selected(), "one()\n\n\tlet é = 2;");
	desk.click(from, 1, Modifiers::none());
	assert_eq!(desk.selected(), "");
}

#[gpui::test]
fn clicks_take_words_and_lines(cx: &mut TestAppContext) {
	let mut desk = open(cx, 9, |row| format!("line_{row} of many"));
	let none = Modifiers::none();
	desk.click(desk.place(1., 2.), 2, none);
	assert_eq!(desk.selected(), "line_1");
	desk.click(desk.place(1., 2.), 3, none);
	assert_eq!(desk.selected(), "line_1 of many");
	let number = |desk: &Desk, row| desk.place(row, -6.);
	desk.click(number(&desk, 2.), 1, none);
	assert_eq!(desk.selected(), "line_2 of many");
	desk.click(number(&desk, 4.), 1, Modifiers::shift());
	assert_eq!(
		desk.view.read_with(desk.cx, |view, _| view.selected_rows()),
		Some(2..5)
	);
}

#[gpui::test]
fn what_is_selected_is_copied(cx: &mut TestAppContext) {
	let desk = open(cx, 2, |row| format!("line {row}"));
	desk.cx.update(|window, cx| {
		cx.bind_keys([gpui::KeyBinding::new("a", SelectAll, Some(CODE))]);
		cx.bind_keys([gpui::KeyBinding::new("c", Copy, Some(CODE))]);
		window.focus(&desk.view.focus_handle(cx), cx);
	});
	desk.cx.simulate_keystrokes("a c");
	let copied = desk.cx.read_from_clipboard().and_then(|item| item.text());
	assert_eq!(copied.as_deref(), Some("line 0\nline 1"));
}

#[gpui::test]
fn only_what_is_in_sight_is_read(cx: &mut TestAppContext) {
	let read = Rc::new(RefCell::new(0));
	let reads = read.clone();
	let mut desk = open(cx, 5_000_000, move |row| {
		*reads.borrow_mut() += 1;
		format!("line {row}")
	});
	desk.act(|view, cx| view.turn(f64::MAX, cx));
	desk.click(desk.place(0., 2.), 3, Modifiers::none());
	let first = desk
		.view
		.read_with(desk.cx, |view, _| view.rows_in_sight().start);
	assert!(desk.selected().starts_with("line 49999"), "{first}");
	assert!(*read.borrow() < 400, "{}", read.borrow());
}

#[gpui::test]
fn a_long_line_is_reached_at_its_end(cx: &mut TestAppContext) {
	let mut desk = open(cx, 2, |row| match row {
		0 => "0123456789".repeat(100_000),
		_ => "short".to_owned(),
	});
	// Each time it goes as far as what it has measured of the line.
	for _ in 0..1200 {
		desk.wheel(-9000., 0.);
	}
	let end = desk.view.read_with(desk.cx, |view, _| view.scroll_x + 334.);
	let wide = 1_000_000. * 0.6 * f64::from(CodeShape::File.size());
	assert!((end - (wide + 24.)).abs() < 1., "{end}");
	let (from, to) = (desk.place(0., 20.), desk.place(0., 41.));
	desk.drag(from, to);
	let taken = desk.selected();
	assert!(
		"0123456789".repeat(4).contains(&taken) && taken.len() > 15,
		"{taken}"
	);
}

#[gpui::test]
fn what_is_under_a_line_pushes_the_next(cx: &mut TestAppContext) {
	let mut desk = open(cx, 9, |row| format!("line {row}"));
	desk.act(|view, cx| {
		view.set_under(Some(1), |_, _| div().h(px(100.)).into_any_element(), cx);
	});
	let below = desk.place(2., 0.) + point(px(0.), px(100.));
	desk.click(below, 3, Modifiers::none());
	assert_eq!(desk.selected(), "line 2");
}

#[gpui::test]
fn folds_take_their_height_and_are_not_copied(cx: &mut TestAppContext) {
	let mut desk = open(cx, 9, |row| format!("line {row}"));
	desk.act(|view, cx| {
		view.set_folds(vec![1], 32., |_, _, _| div().into_any_element(), cx);
	});
	let below = desk.place(2., 9.) + point(px(0.), px(11.));
	desk.drag(desk.place(0., 0.), below);
	assert_eq!(desk.selected(), "line 0\nline 2");
}

#[gpui::test]
fn the_same_text_stays_selected(cx: &mut TestAppContext) {
	let mut desk = open(cx, 9, |row| format!("line {row}"));
	desk.act(|view, cx| view.select_rows(1..3, cx));
	desk.act(|view, cx| view.set_rows(4, rows(|row| format!("line {row}")), cx));
	assert_eq!(desk.selected(), "line 1\nline 2");
	desk.act(|view, cx| view.set_rows(4, rows(|row| format!("other {row}")), cx));
	assert_eq!(desk.selected(), "");
}

/// Lines that are long in every way there is, all of them changed from end to end.
fn hostile_lines() -> Vec<CodeRow> {
	let texts = [
		"a".repeat(1 << 20),
		"\t".repeat(200_000),
		"一".repeat(300_000),
		"\u{202e}\u{7}".repeat(100_000),
		format!("e{}", "\u{301}".repeat(300_000)),
		"שלום مرحبا 🙂 ".repeat(20_000),
	];
	let row = |text: String| {
		let starts: Vec<_> = text.char_indices().map(|(at, _)| at).collect();
		let pairs = starts.as_chunks::<2>().0.iter();
		let ranges: Vec<_> = pairs.map(|[start, end]| *start..*end).collect();
		CodeRow {
			number: Some(1),
			tokens: ranges.iter().map(|at| (at.clone(), Token::Type)).collect(),
			words: ranges,
			text: text.into(),
			change: LineChange::Added,
			..CodeRow::default()
		}
	};
	texts.map(row).into()
}

#[gpui::test]
fn hostile_lines_are_quick_to_read(cx: &mut TestAppContext) {
	let mut desk = open(cx, 0, |_| String::new());
	let lines = hostile_lines();
	let count = lines.len();
	desk.act(|view, cx| view.set_rows(count, move |row| lines[row].clone(), cx));
	let start = Instant::now();
	for _ in 0..20 {
		desk.wheel(-9000., 0.);
	}
	for row in 0..count {
		let row = row as f32;
		desk.drag(desk.place(row, 2.), desk.place(row, 9.));
		desk.click(desk.place(row, 5.), 2, Modifiers::none());
		desk.cx.simulate_keystrokes("shift-right shift-left");
		desk.selected();
	}
	desk.act(|view, cx| view.select_rows(0..count, cx));
	let took = start.elapsed();
	assert!(took < Duration::from_secs(5), "{took:?}");
}

struct Lines(Vec<CodeRow>);

impl Render for Lines {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let inline = |row: &CodeRow| crate::inline_code(row.text.clone(), 12., cx);
		let line = |row: &CodeRow| {
			crate::code_line(1, row.text.clone(), row.tokens.clone())
				.change(row.change, row.words.clone())
				.slid(px(50_000.))
		};
		div()
			.w(px(600.))
			.children(self.0.iter().map(line))
			.children(self.0.iter().map(inline))
	}
}

#[gpui::test]
fn hostile_lines_are_quick_to_paint(cx: &mut TestAppContext) {
	let lines = hostile_lines();
	let start = Instant::now();
	let (view, cx) = cx.add_window_view(|_, _| Lines(lines));
	for _ in 0..5 {
		view.update(cx, |_, cx| cx.notify());
		cx.run_until_parked();
	}
	let took = start.elapsed();
	assert!(took < Duration::from_secs(5), "{took:?}");
}
