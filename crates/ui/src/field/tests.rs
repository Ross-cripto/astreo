//! A field in a window, with the keyboard, the mouse and the input methods. Every letter of the
//! tests' font is 6 px wide and an emoji 12, so 60 px are ten letters.

use std::{cell::RefCell, path::PathBuf, rc::Rc, time::Duration};

use gpui::{
	ClipboardEntry, ClipboardItem, Entity, EntityInputHandler, ExternalPaths, Image, ImageFormat,
	Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, ScrollDelta, ScrollEvent, TestAppContext,
	VisualTestContext, point,
};

use super::*;

const LEFT: f32 = 20.;
const TOP: f32 = 30.;
const ROW: f32 = 20.;
const LETTER: f32 = 6.;

struct Page {
	field: Entity<Field>,
	width: f32,
}

impl Render for Page {
	fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
		div().size_full().child(
			div()
				.absolute()
				.left(px(LEFT))
				.top(px(TOP))
				.w(px(self.width))
				.child(self.field.clone()),
		)
	}
}

/// A field with the focus, and what it said.
struct Desk<'a> {
	field: Entity<Field>,
	heard: Rc<RefCell<Vec<FieldEvent>>>,
	cx: &'a mut VisualTestContext,
}

fn open(cx: &mut TestAppContext, width: f32, make: impl FnOnce(Field) -> Field) -> Desk<'_> {
	cx.update(crate::init);
	let heard = Rc::new(RefCell::new(Vec::new()));
	let hears = heard.clone();
	let (page, cx) = cx.add_window_view(|window, cx| {
		let field = cx.new(|cx| make(Field::new(window, cx).type_size(10., ROW)));
		cx.subscribe(&field, move |_, _, event: &FieldEvent, _| {
			hears.borrow_mut().push(event.clone());
		})
		.detach();
		Page { field, width }
	});
	let field = page.read_with(cx, |page, _| page.field.clone());
	cx.update(|window, cx| {
		window.activate_window();
		window.focus(&field.focus_handle(cx), cx);
	});
	cx.run_until_parked();
	heard.borrow_mut().clear();
	Desk { field, heard, cx }
}

fn message(field: Field) -> Field {
	field.rows(1, 5).enter_sends().triggers("@/")
}

fn file() -> Mention {
	Mention::new("file:1", "@Recipe.tsx").label("Recipe.tsx")
}

impl Desk<'_> {
	fn write(&mut self, text: &str) {
		self.act(|field, window, cx| field.replace_text_in_range(None, text, window, cx));
	}

	fn act<R>(&mut self, act: impl FnOnce(&mut Field, &mut Window, &mut Context<Field>) -> R) -> R {
		let done = self
			.cx
			.update(|window, cx| self.field.update(cx, |field, cx| act(field, window, cx)));
		self.cx.run_until_parked();
		done
	}

	fn set(&mut self, text: &str) {
		self.act(|field, window, cx| field.set_text(text, window, cx));
		self.heard.borrow_mut().clear();
	}

	fn caret_to(&mut self, at: usize) {
		self.act(|field, window, cx| field.select(Selection::caret(at), window, cx));
	}

	/// The keys of each system.
	fn keys(&mut self, macos: &str, linux: &str) {
		let keys = if cfg!(target_os = "macos") {
			macos
		} else {
			linux
		};
		self.cx.simulate_keystrokes(keys);
	}

	fn text(&self) -> String {
		self.field.read_with(self.cx, |field, _| field.text())
	}

	/// The text with a `|` where the caret is and a `^` at the other end of what is selected.
	fn state(&self) -> String {
		self.field.read_with(self.cx, |field, _| {
			let Selection { anchor, head } = field.model.selection();
			let mut text = field.model.text().to_owned();
			if anchor == head {
				text.insert(head, '|');
			} else {
				text.insert(anchor.max(head), if head > anchor { '|' } else { '^' });
				text.insert(anchor.min(head), if head > anchor { '^' } else { '|' });
			}
			text
		})
	}

	fn heard(&self) -> String {
		let heard: Vec<_> = self
			.heard
			.borrow_mut()
			.drain(..)
			.map(|event| match event {
				FieldEvent::Pasted(entries) => format!("Pasted({})", entries.len()),
				event => format!("{event:?}"),
			})
			.collect();
		heard.join(" ")
	}

	/// The row and the letter where the caret is painted.
	fn caret(&self) -> (f32, f32) {
		self.field.read_with(self.cx, |field, _| {
			let head = field.model.selection().head;
			let bounds = field
				.bounds_of(head, field.is_at_row_end)
				.expect("it is painted");
			(
				(f32::from(bounds.top()) - TOP) / ROW,
				(f32::from(bounds.left()) - LEFT) / LETTER,
			)
		})
	}

	fn height(&self) -> f32 {
		self.field
			.read_with(self.cx, |field, _| f32::from(field.bounds.size.height))
	}

	fn first_row(&self) -> usize {
		self.field.read_with(self.cx, |field, _| {
			let layout = field.layout.as_ref().expect("it is painted");
			layout.seen(field.bounds.size.height)[0].0.line
		})
	}

	/// Presses at a letter of a row, and lets go.
	fn click(&mut self, row: f32, letter: f32, count: usize, modifiers: Modifiers) {
		let position = place(row, letter);
		self.cx.simulate_event(MouseDownEvent {
			position,
			modifiers,
			button: MouseButton::Left,
			click_count: count,
			first_mouse: false,
		});
		self.cx.simulate_event(MouseUpEvent {
			position,
			modifiers,
			button: MouseButton::Left,
			click_count: count,
		});
	}

	fn press(&mut self, row: f32, letter: f32) {
		self.cx
			.simulate_mouse_down(place(row, letter), MouseButton::Left, Modifiers::none());
	}

	fn drag(&mut self, row: f32, letter: f32) {
		self.cx
			.simulate_mouse_move(place(row, letter), MouseButton::Left, Modifiers::none());
	}

	fn release(&mut self, row: f32, letter: f32) {
		self.cx
			.simulate_mouse_up(place(row, letter), MouseButton::Left, Modifiers::none());
	}

	fn wait(&mut self, milliseconds: u64) {
		self.cx
			.executor()
			.advance_clock(Duration::from_millis(milliseconds));
		self.cx.run_until_parked();
	}
}

/// The middle of a row, `letter` letters from its start.
fn place(row: f32, letter: f32) -> Point<Pixels> {
	point(px(LEFT + letter * LETTER), px(TOP + (row + 0.5) * ROW))
}

#[gpui::test]
fn what_is_typed_is_written_and_told(cx: &mut TestAppContext) {
	let desk = open(cx, 300., |field| field);
	desk.cx.simulate_input("hey");
	assert_eq!(desk.state(), "hey|");
	assert_eq!(desk.heard(), "Changed Changed Changed");
	desk.cx.simulate_keystrokes("enter");
	assert_eq!(desk.heard(), "Sent");
	desk.cx.simulate_keystrokes("escape");
	assert_eq!(desk.heard(), "Cancelled");
	assert_eq!(desk.text(), "hey");
}

#[gpui::test]
fn enter_sends_or_breaks_the_line(cx: &mut TestAppContext) {
	let mut desk = open(cx, 300., message);
	desk.write("one");
	desk.cx.simulate_keystrokes("shift-enter");
	assert_eq!(desk.text(), "one\n");
	desk.heard();
	desk.cx.simulate_keystrokes("enter");
	assert_eq!(desk.heard(), "Sent");
	assert_eq!(desk.text(), "one\n");
}

#[gpui::test]
fn enter_breaks_the_line_when_nothing_is_sent(cx: &mut TestAppContext) {
	let mut desk = open(cx, 300., |field| field.rows(2, 4));
	desk.write("one");
	desk.cx.simulate_keystrokes("enter");
	assert_eq!(desk.state(), "one\n|");
	assert_eq!(desk.heard(), "Changed Changed");
	desk.keys("cmd-enter", "ctrl-enter");
	assert_eq!(desk.heard(), "Sent");
}

#[gpui::test]
fn the_caret_moves_by_words_and_lines(cx: &mut TestAppContext) {
	let mut desk = open(cx, 300., message);
	desk.set("one two\nthree four");
	desk.keys("alt-left", "ctrl-left");
	assert_eq!(desk.state(), "one two\nthree |four");
	desk.keys("cmd-left", "home");
	assert_eq!(desk.state(), "one two\n|three four");
	desk.keys("alt-left alt-left", "ctrl-left ctrl-left");
	assert_eq!(desk.state(), "|one two\nthree four");
	desk.keys("alt-right", "ctrl-right");
	assert_eq!(desk.state(), "one| two\nthree four");
	desk.keys("cmd-right", "end");
	assert_eq!(desk.state(), "one two|\nthree four");
	desk.keys("alt-down alt-down", "ctrl-down ctrl-down");
	assert_eq!(desk.state(), "one two\nthree four|");
	desk.keys("cmd-up", "ctrl-home");
	assert_eq!(desk.state(), "|one two\nthree four");
	desk.keys("cmd-shift-down", "ctrl-shift-end");
	assert_eq!(desk.state(), "^one two\nthree four|");
	desk.cx.simulate_keystrokes("left");
	assert_eq!(desk.state(), "|one two\nthree four");
}

#[gpui::test]
fn a_selection_grows_and_shrinks(cx: &mut TestAppContext) {
	let mut desk = open(cx, 300., message);
	desk.set("one two three");
	desk.caret_to(4);
	desk.cx
		.simulate_keystrokes("shift-right shift-right shift-left");
	assert_eq!(desk.state(), "one ^t|wo three");
	desk.keys("alt-shift-right", "ctrl-shift-right");
	assert_eq!(desk.state(), "one ^two| three");
	desk.keys("cmd-shift-left", "shift-home");
	if cfg!(target_os = "macos") {
		assert_eq!(desk.state(), "|one two^ three");
	} else {
		assert_eq!(desk.state(), "|one ^two three");
	}
	desk.cx.simulate_keystrokes("right");
	desk.write("!");
	assert_eq!(desk.text().replace('!', ""), "one two three");
}

#[gpui::test]
fn deleting_takes_as_much_as_it_says(cx: &mut TestAppContext) {
	let mut desk = open(cx, 300., message);
	desk.set("one two 👩‍👩‍👧‍👦é");
	desk.cx.simulate_keystrokes("backspace backspace");
	assert_eq!(desk.state(), "one two |");
	desk.keys("alt-backspace", "ctrl-backspace");
	assert_eq!(desk.state(), "one |");
	desk.keys("cmd-z", "ctrl-z");
	assert_eq!(desk.text(), "one two 👩‍👩‍👧‍👦é");
	desk.set("one\ntwo three");
	desk.keys("cmd-backspace", "ctrl-shift-backspace");
	assert_eq!(desk.state(), "one\n|");
	desk.keys("cmd-backspace", "ctrl-shift-backspace");
	assert_eq!(desk.state(), "one|");
	desk.caret_to(0);
	desk.cx.simulate_keystrokes("delete");
	assert_eq!(desk.state(), "|ne");
}

#[cfg(target_os = "macos")]
#[gpui::test]
fn the_keys_of_emacs(cx: &mut TestAppContext) {
	let mut desk = open(cx, 300., message);
	desk.set("one two\nthree");
	desk.caret_to(3);
	desk.cx.simulate_keystrokes("ctrl-k");
	assert_eq!(desk.state(), "one|\nthree");
	desk.cx.simulate_keystrokes("ctrl-e ctrl-f ctrl-e ctrl-y");
	assert_eq!(desk.state(), "one\nthree two|");
	desk.cx.simulate_keystrokes("ctrl-t");
	assert_eq!(desk.state(), "one\nthree tow|");
	desk.cx.simulate_keystrokes("ctrl-a ctrl-f ctrl-t");
	assert_eq!(desk.state(), "one\nht|ree tow");
	desk.cx.simulate_keystrokes("ctrl-o");
	assert_eq!(desk.state(), "one\nht|\nree tow");
}

#[gpui::test]
fn undo_and_redo(cx: &mut TestAppContext) {
	let mut desk = open(cx, 300., message);
	desk.cx.simulate_input("one");
	desk.cx.simulate_keystrokes("left");
	desk.cx.simulate_input("xy");
	desk.keys("cmd-z", "ctrl-z");
	assert_eq!(desk.state(), "on|e");
	desk.keys("cmd-z", "ctrl-z");
	assert_eq!(desk.state(), "|");
	desk.keys("cmd-shift-z cmd-shift-z", "ctrl-shift-z ctrl-y");
	assert_eq!(desk.state(), "onxy|e");
}

#[gpui::test]
fn text_wraps_and_the_field_grows_with_it(cx: &mut TestAppContext) {
	let mut desk = open(cx, 60., message);
	assert_eq!(desk.height(), ROW);
	desk.write("hello big world");
	assert_eq!(desk.height(), 2. * ROW);
	assert_eq!(desk.caret(), (1., 5.));
	// The space at the end of a row doesn't take it down, nor does it break the word.
	desk.set("0123456789 a");
	assert_eq!(desk.height(), 2. * ROW);
	assert_eq!(desk.caret(), (1., 1.));
	desk.set("0123456789abc");
	assert_eq!(desk.caret(), (1., 3.));
	desk.set("a\nb\nc\nd\ne\nf\ng");
	assert_eq!(desk.height(), 5. * ROW);
	assert_eq!(desk.first_row(), 2);
	assert_eq!(desk.caret(), (4., 1.));
	desk.set("");
	assert_eq!(desk.height(), ROW);
}

#[gpui::test]
fn the_caret_can_be_at_the_end_of_a_row_that_wraps(cx: &mut TestAppContext) {
	let mut desk = open(cx, 60., message);
	desk.set("hello big world");
	desk.caret_to(2);
	desk.keys("cmd-right", "end");
	assert_eq!(desk.state(), "hello big |world");
	assert_eq!(desk.caret(), (0., 10.));
	desk.keys("cmd-right", "end");
	assert_eq!(desk.caret(), (0., 10.));
	desk.cx.simulate_keystrokes("down");
	assert_eq!(desk.caret(), (1., 5.));
	desk.caret_to(10);
	assert_eq!(desk.caret(), (1., 0.));
	desk.keys("cmd-right", "end");
	assert_eq!(desk.state(), "hello big world|");
}

#[gpui::test]
fn up_and_down_keep_the_column(cx: &mut TestAppContext) {
	let mut desk = open(cx, 300., message);
	desk.set("a long line\nab\nanother long");
	desk.caret_to(9);
	desk.cx.simulate_keystrokes("down");
	assert_eq!(desk.caret(), (1., 2.));
	desk.cx.simulate_keystrokes("down");
	assert_eq!(desk.caret(), (2., 9.));
	desk.cx.simulate_keystrokes("up up");
	assert_eq!(desk.caret(), (0., 9.));
	desk.cx.simulate_keystrokes("up");
	let edge = if cfg!(target_os = "macos") { 0. } else { 9. };
	assert_eq!(desk.caret(), (0., edge));
	desk.cx.simulate_keystrokes("down");
	assert_eq!(desk.caret(), (1., 2.));
}

#[gpui::test]
fn clicks_select_letters_words_and_lines(cx: &mut TestAppContext) {
	let mut desk = open(cx, 300., message);
	desk.set("one two\nthree four");
	desk.click(0., 2.2, 1, Modifiers::none());
	assert_eq!(desk.state(), "on|e two\nthree four");
	desk.click(0., 2.8, 1, Modifiers::none());
	assert_eq!(desk.state(), "one| two\nthree four");
	desk.click(1., 8., 1, Modifiers::shift());
	assert_eq!(desk.state(), "one^ two\nthree fo|ur");
	desk.click(0., 5., 2, Modifiers::none());
	assert_eq!(desk.state(), "one ^two|\nthree four");
	desk.click(0., 5., 3, Modifiers::none());
	assert_eq!(desk.state(), "^one two\n|three four");
	desk.click(1., 40., 1, Modifiers::none());
	assert_eq!(desk.state(), "one two\nthree four|");
}

#[gpui::test]
fn dragging_selects(cx: &mut TestAppContext) {
	let mut desk = open(cx, 300., message);
	desk.set("one two\nthree four");
	desk.press(0., 1.);
	desk.drag(1., 2.);
	assert_eq!(desk.state(), "o^ne two\nth|ree four");
	desk.drag(0., 0.);
	assert_eq!(desk.state(), "|o^ne two\nthree four");
	desk.release(0., 0.);
	desk.drag(1., 2.);
	assert_eq!(desk.state(), "|o^ne two\nthree four");

	// From a double click it goes on by words.
	desk.cx.simulate_event(MouseDownEvent {
		position: place(0., 5.),
		click_count: 2,
		..MouseDownEvent::default()
	});
	desk.drag(1., 1.);
	assert_eq!(desk.state(), "one ^two\nthree| four");
	desk.drag(0., 1.);
	assert_eq!(desk.state(), "|one two^\nthree four");
}

#[gpui::test]
fn dragging_past_the_edge_scrolls(cx: &mut TestAppContext) {
	let mut desk = open(cx, 300., message);
	let lines: Vec<_> = (10..40).map(|line| line.to_string()).collect();
	desk.set(&lines.join("\n"));
	desk.cx.simulate_keystrokes("pageup pageup pageup");
	desk.act(|field, _, cx| {
		field.layout().expect("it is painted").scroll_to_start();
		cx.notify();
	});
	assert_eq!(desk.first_row(), 0);
	desk.press(0., 0.);
	desk.drag(8., 1.);
	for _ in 0..50 {
		desk.wait(16);
	}
	let scrolled = desk.first_row();
	assert!(scrolled > 5, "it only went to {scrolled}");
	assert!(desk.state().starts_with("^10\n"));
	desk.drag(2., 1.);
	let stopped = desk.first_row();
	for _ in 0..10 {
		desk.wait(16);
	}
	assert_eq!(desk.first_row(), stopped);
	desk.release(2., 1.);
	assert_eq!(desk.first_row(), stopped);
}

#[gpui::test]
fn the_wheel_scrolls_up_to_the_ends(cx: &mut TestAppContext) {
	let mut desk = open(cx, 300., message);
	desk.set("0\n1\n2\n3\n4\n5\n6\n7\n8\n9");
	assert_eq!(desk.first_row(), 5);
	let wheel = |desk: &mut Desk, lines: f32| {
		desk.cx.simulate_event(ScrollEvent {
			position: place(1., 1.),
			delta: ScrollDelta::Lines(point(0., lines)),
			..ScrollEvent::default()
		});
		desk.first_row()
	};
	assert_eq!(wheel(&mut desk, 2.), 3);
	assert_eq!(wheel(&mut desk, 20.), 0);
	assert_eq!(wheel(&mut desk, -20.), 5);
	assert_eq!(wheel(&mut desk, 4.), 1);
	// Writing goes back to where the caret is.
	desk.write("x");
	assert_eq!(desk.first_row(), 5);
}

#[gpui::test]
fn a_long_text_in_one_line_follows_the_caret(cx: &mut TestAppContext) {
	let mut desk = open(cx, 60., |field| field);
	desk.write("0123456789abcdefghij");
	assert_eq!(desk.height(), ROW);
	let (_, letter) = desk.caret();
	assert!((9. ..=10.).contains(&letter), "the caret is at {letter}");
	desk.keys("cmd-left", "home");
	assert_eq!(desk.caret(), (0., 0.));
	desk.click(0., 4., 1, Modifiers::none());
	assert_eq!(desk.state(), "0123|456789abcdefghij");
	desk.press(0., 4.);
	desk.drag(0., 14.);
	for _ in 0..50 {
		desk.wait(16);
	}
	assert_eq!(desk.state(), "0123^456789abcdefghij|");
}

#[gpui::test]
fn pasting_takes_any_text(cx: &mut TestAppContext) {
	let mut desk = open(cx, 300., message);
	desk.cx
		.write_to_clipboard(ClipboardItem::new_string("a\r\nb\rc".to_owned()));
	desk.keys("cmd-v", "ctrl-v");
	assert_eq!(desk.state(), "a\nb\nc|");
	desk.keys("cmd-z", "ctrl-z");
	assert_eq!(desk.text(), "");
}

#[gpui::test]
fn one_line_takes_what_is_pasted_in_one(cx: &mut TestAppContext) {
	let mut desk = open(cx, 300., |field| field);
	desk.cx
		.write_to_clipboard(ClipboardItem::new_string("a\r\nb\n".to_owned()));
	desk.keys("cmd-v", "ctrl-v");
	assert_eq!(desk.state(), "a b|");
}

#[gpui::test]
fn a_secret_is_pasted_and_never_given(cx: &mut TestAppContext) {
	let mut desk = open(cx, 300., Field::secret);
	let paste = |desk: &mut Desk, text: &str| {
		let item = ClipboardItem::new_string(text.to_owned());
		desk.cx.write_to_clipboard(item);
		desk.keys("cmd-v", "ctrl-v");
	};
	paste(&mut desk, "sk\nlive");
	assert_eq!(desk.state(), "•••••••|");
	desk.keys("cmd-a cmd-c cmd-x", "ctrl-a ctrl-c ctrl-x");
	assert_eq!(desk.text(), "•••••••");
	let copied = desk.cx.read_from_clipboard().and_then(|item| item.text());
	assert_eq!(copied.as_deref(), Some("sk\nlive"), "nothing was copied");
	desk.keys("right cmd-z", "right ctrl-z");
	desk.keys("ctrl-t ctrl-a ctrl-k ctrl-y", "home");
	paste(&mut desk, "1");
	assert!(!desk.heard().contains("live"));
	let asked = desk.act(|field, window, cx| field.text_for_range(0..3, &mut None, window, cx));
	assert!(asked.unwrap().starts_with('•'));
	desk.keys("cmd-a enter", "ctrl-a enter");
	let secret = desk.act(Field::take_secret);
	let expected = if cfg!(target_os = "macos") {
		"1"
	} else {
		"1sk\nlive"
	};
	assert_eq!(*secret, expected);
	assert_eq!(desk.text(), "");
	assert!(desk.act(Field::take_secret).is_empty());
}

#[gpui::test]
fn files_and_images_go_out(cx: &mut TestAppContext) {
	let mut desk = open(cx, 300., message);
	let image = Image::from_bytes(ImageFormat::Png, vec![1, 2, 3]);
	desk.cx.write_to_clipboard(ClipboardItem::new_image(&image));
	desk.keys("cmd-v", "ctrl-v");
	assert_eq!(desk.heard(), "Pasted(1)");
	let paths = ExternalPaths(vec![PathBuf::from("/a/b.png")].into());
	let mut item = ClipboardItem::new_string("b.png".to_owned());
	item.entries.push(ClipboardEntry::ExternalPaths(paths));
	desk.cx.write_to_clipboard(item);
	desk.keys("cmd-v", "ctrl-v");
	assert_eq!(desk.heard(), "Pasted(1)");
	assert_eq!(desk.text(), "");
}

#[gpui::test]
fn a_mention_is_copied_as_its_text_and_pasted_whole(cx: &mut TestAppContext) {
	let mut desk = open(cx, 300., message);
	desk.write("see ");
	desk.act(|field, window, cx| field.insert_mention(file(), window, cx));
	desk.keys("cmd-a cmd-c", "ctrl-a ctrl-c");
	let copied = desk.cx.read_from_clipboard().and_then(|item| item.text());
	assert_eq!(copied.as_deref(), Some("see @Recipe.tsx "));
	desk.keys("cmd-x", "ctrl-x");
	assert_eq!(desk.text(), "");
	desk.keys("cmd-v", "ctrl-v");
	let pieces = [
		Piece::Text("see ".into()),
		Piece::Mention(file()),
		Piece::Text(" ".into()),
	];
	desk.act(|field, _, _| assert_eq!(field.pieces(), pieces));
	desk.cx.simulate_keystrokes("backspace backspace");
	assert_eq!(desk.text(), "see ");
}

#[gpui::test]
fn a_menu_takes_the_keys_while_a_name_is_written(cx: &mut TestAppContext) {
	let mut desk = open(cx, 300., message);
	desk.write("see ");
	desk.heard();
	desk.cx.simulate_input("@re");
	assert_eq!(
		desk.heard(),
		"Changed Queried Changed Queried Changed Queried"
	);
	let query = desk.act(|field, _, _| field.query()).expect("there is one");
	assert_eq!((query.trigger, query.text.as_str()), ('@', "re"));
	assert_eq!(query.bounds.origin, point(px(LEFT + 4. * LETTER), px(TOP)));

	desk.act(|field, _, _| field.set_menu_open(true));
	desk.cx.simulate_keystrokes("down up tab enter");
	assert_eq!(desk.heard(), "Menu(Down) Menu(Up) Menu(Tab) Menu(Enter)");
	desk.act(|field, window, cx| field.insert_mention(file(), window, cx));
	assert_eq!(desk.text(), "see @Recipe.tsx ");
	assert_eq!(desk.heard(), "Changed Queried");
	desk.act(|field, _, _| {
		assert_eq!(field.query(), None);
		field.set_menu_open(false);
	});
	desk.cx.simulate_keystrokes("enter");
	assert_eq!(desk.heard(), "Sent");
}

#[gpui::test]
fn escape_closes_the_menu_for_that_name(cx: &mut TestAppContext) {
	let mut desk = open(cx, 300., message);
	desk.cx.simulate_input("@r");
	desk.act(|field, _, _| field.set_menu_open(true));
	desk.heard();
	desk.cx.simulate_keystrokes("escape");
	assert_eq!(desk.heard(), "Menu(Escape) Queried");
	desk.act(|field, _, _| field.set_menu_open(false));
	desk.cx.simulate_input("e");
	desk.act(|field, _, _| assert_eq!(field.query(), None));
	desk.cx.simulate_keystrokes("space");
	desk.cx.simulate_input("/p");
	desk.act(|field, _, _| assert_eq!(field.query().map(|query| query.trigger), Some('/')));
}

#[gpui::test]
fn an_input_method_writes_over_what_it_was_writing(cx: &mut TestAppContext) {
	let mut desk = open(cx, 300., message);
	desk.write("👍 ");
	desk.act(|field, window, cx| {
		field.replace_and_mark_text_in_range(None, "に", Some(1..1), window, cx);
		field.replace_and_mark_text_in_range(None, "にほん", Some(3..3), window, cx);
		// It counts in UTF-16: the emoji is two.
		assert_eq!(field.marked_text_range(window, cx), Some(3..6));
		let selection = field
			.selected_text_range(true, window, cx)
			.expect("there is one");
		assert_eq!(selection.range, 6..6);
		let bounds = field.bounds_for_range(3..6, Bounds::default(), window, cx);
		let bounds = bounds.expect("it is painted");
		assert_eq!(bounds.left(), px(LEFT + 3. * LETTER));
		assert_eq!(bounds.size.width, px(3. * LETTER));
	});
	desk.write("日本");
	assert_eq!(desk.state(), "👍 日本|");
	desk.act(|field, window, cx| {
		assert_eq!(field.marked_text_range(window, cx), None);
		// An accent of the window that holding a key opens takes the place of its letter.
		field.replace_text_in_range(Some(0..2), "é", window, cx);
	});
	assert_eq!(desk.state(), "é| 日本");
}

#[gpui::test]
fn enter_accepts_what_an_input_method_was_writing(cx: &mut TestAppContext) {
	let mut desk = open(cx, 300., message);
	desk.act(|field, window, cx| {
		field.replace_and_mark_text_in_range(None, "か", None, window, cx);
	});
	desk.heard();
	desk.cx.simulate_keystrokes("enter");
	assert_eq!(desk.heard(), "");
	assert_eq!(desk.text(), "か");
	desk.cx.simulate_keystrokes("enter");
	assert_eq!(desk.heard(), "Sent");
}

#[gpui::test]
fn a_read_only_field_can_only_be_copied(cx: &mut TestAppContext) {
	let mut desk = open(cx, 300., |field| {
		field.text_to_edit("fixed").read_only(true)
	});
	desk.cx.simulate_input("x");
	desk.cx.simulate_keystrokes("backspace");
	desk.keys("cmd-a cmd-x cmd-v", "ctrl-a ctrl-x ctrl-v");
	assert_eq!(desk.text(), "fixed");
	let copied = desk.cx.read_from_clipboard().and_then(|item| item.text());
	assert_eq!(copied.as_deref(), Some("fixed"));
}

#[gpui::test]
fn a_disabled_field_takes_nothing(cx: &mut TestAppContext) {
	let mut desk = open(cx, 300., |field| field.text_to_edit("off"));
	desk.act(|field, window, cx| field.set_disabled(true, window, cx));
	assert_eq!(desk.heard(), "Blurred");
	desk.click(0., 1., 1, Modifiers::none());
	desk.cx.simulate_input("x");
	assert_eq!(desk.text(), "off");
	assert_eq!(desk.heard(), "");
}

#[gpui::test]
fn the_caret_blinks_only_with_the_focus(cx: &mut TestAppContext) {
	let mut desk = open(cx, 300., message);
	desk.cx.simulate_input("a");
	let is_on = |desk: &mut Desk| desk.act(|field, _, _| field.caret_is_on);
	let blink = system::BLINK.as_millis() as u64;
	assert!(is_on(&mut desk));
	desk.wait(blink + 10);
	assert!(!is_on(&mut desk));
	desk.wait(blink);
	assert!(is_on(&mut desk));
	// Writing leaves it on for a whole turn.
	desk.wait(blink - 50);
	desk.cx.simulate_input("b");
	desk.wait(100);
	assert!(is_on(&mut desk));

	desk.cx.deactivate_window();
	assert!(desk.act(|field, _, _| field.blink.is_none() && !field.caret_is_on));
	assert_eq!(desk.heard(), "Changed Changed");
	desk.cx.update(|window, _| window.activate_window());
	desk.cx.run_until_parked();
	assert!(desk.act(|field, _, _| field.blink.is_some()));
	desk.cx.update(|window, cx| window.blur(cx));
	desk.cx.run_until_parked();
	assert!(desk.act(|field, _, _| field.blink.is_none() && !field.caret_is_on));
	assert_eq!(desk.heard(), "Blurred");
}

#[gpui::test]
fn a_long_text_lays_out_only_what_is_seen(cx: &mut TestAppContext) {
	let mut desk = open(cx, 300., message);
	let text: String = (0..5_000)
		.map(|line| format!("line {line} of a log\n"))
		.collect();
	desk.act(|field, window, cx| field.insert_text(&text, window, cx));
	let laid_out = |desk: &mut Desk| {
		desk.act(|field, _, _| field.layout().expect("it is painted").count_laid_out())
	};
	let count = laid_out(&mut desk);
	assert!(count < 20, "{count} lines were laid out");
	desk.cx.simulate_input("x");
	desk.cx.simulate_keystrokes("up up");
	desk.cx.simulate_input("y");
	desk.keys("cmd-up", "ctrl-home");
	assert_eq!(desk.caret(), (0., 0.));
	let count = laid_out(&mut desk);
	assert!(count < 30, "{count} lines were laid out");
	desk.keys("cmd-down", "ctrl-end");
	assert_eq!(desk.caret(), (4., 1.));
}

#[gpui::test]
fn a_mention_wider_than_the_field_is_cut(cx: &mut TestAppContext) {
	let mut desk = open(cx, 60., message);
	desk.write("a");
	let long = Mention::new("1", "@a/very/long/path/to/a/file.rs");
	desk.act(|field, window, cx| field.insert_mention(long, window, cx));
	// With mentions the rows are higher, and the space after one hangs out of its row.
	assert_eq!(desk.caret(), (26. / ROW, 11.));
	desk.cx.simulate_keystrokes("left left");
	assert_eq!(desk.state(), "a|\u{FFFC} ");
}

#[gpui::test]
fn a_screen_reader_reads_and_moves_the_caret(cx: &mut TestAppContext) {
	let mut desk = open(cx, 60., |field| message(field).label("Message"));
	desk.cx.simulate_accessibility_activation();
	desk.write("hello big world\nbye");
	let tree = desk
		.cx
		.update(|window, _| window.debug_a11y_tree_json())
		.expect("there is a tree");
	for told in [
		"Message",
		"hello big ",
		"world\\n",
		"bye",
		"MultilineTextInput",
	] {
		assert!(tree.contains(told), "{told} isn't in {tree}");
	}
	desk.act(|field, window, cx| {
		let spoken = field.spoken.borrow();
		let values: Vec<_> = spoken.runs_read().collect();
		assert_eq!(values, ["hello big ", "world\n", "bye"]);
		drop(spoken);
		let text = ActionData::Value("new".into());
		field.on_spoken_value(&text, window, cx);
	});
	assert_eq!(desk.text(), "new");
}
