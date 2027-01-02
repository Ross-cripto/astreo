//! Between what a program prints and the grid: with a few bytes it could ask it to keep more than the
//! computer has, and Astreo would end with the terminals of every task.

use alacritty_terminal::{
	Term,
	event::EventListener,
	term::cell::Flags,
	vte::ansi::{self, Handler, Hyperlink},
};
use unicode_width::UnicodeWidthChar;

use super::links;

/// Over one letter. No language writes more, says Unicode, and a program can repeat one without end.
const MARKS: usize = 30;
/// Of a title, which can be kept thousands of times.
pub(super) const TITLE: usize = 256;

pub(super) struct Bounded<'a, T>(pub &'a mut Term<T>);

impl<T> Bounded<'_, T> {
	/// Whether the letter that a mark would go over has all that it can.
	fn is_full(&self) -> bool {
		let grid = self.0.grid();
		let mut at = grid.cursor.point;
		if !grid.cursor.input_needs_wrap {
			at.column.0 = at.column.saturating_sub(1);
		}
		if grid[at].flags.contains(Flags::WIDE_CHAR_SPACER) {
			at.column.0 = at.column.saturating_sub(1);
		}
		grid[at]
			.zerowidth()
			.is_some_and(|marks| marks.len() >= MARKS)
	}
}

/// What is not said here would be lost: a method that is missing does nothing.
macro_rules! as_they_are {
	($($name:ident($($given:ident: $kind:ty),*);)*) => {
		$(fn $name(&mut self, $($given: $kind),*) {
			self.0.$name($($given),*);
		})*
	};
}

impl<T: EventListener> Handler for Bounded<'_, T> {
	fn input(&mut self, c: char) {
		if c.is_ascii() || c.width() != Some(0) || !self.is_full() {
			self.0.input(c);
		}
	}

	fn set_title(&mut self, title: Option<String>) {
		let title = title.map(|title| title.chars().take(TITLE).collect());
		self.0.set_title(title);
	}

	/// Each cell that is seen takes one.
	fn set_hyperlink(&mut self, link: Option<Hyperlink>) {
		let link = link.filter(|link| link.uri.len() <= links::LONGEST);
		self.0.set_hyperlink(link);
	}

	as_they_are! {
		set_cursor_style(style: Option<ansi::CursorStyle>);
		set_cursor_shape(shape: ansi::CursorShape);
		goto(line: i32, column: usize);
		goto_line(line: i32);
		goto_col(column: usize);
		insert_blank(count: usize);
		move_up(count: usize);
		move_down(count: usize);
		identify_terminal(intermediate: Option<char>);
		device_status(asked: usize);
		move_forward(count: usize);
		move_backward(count: usize);
		move_down_and_cr(count: usize);
		move_up_and_cr(count: usize);
		put_tab(count: u16);
		backspace();
		carriage_return();
		linefeed();
		bell();
		substitute();
		newline();
		set_horizontal_tabstop();
		scroll_up(count: usize);
		scroll_down(count: usize);
		insert_blank_lines(count: usize);
		delete_lines(count: usize);
		erase_chars(count: usize);
		delete_chars(count: usize);
		move_backward_tabs(count: u16);
		move_forward_tabs(count: u16);
		save_cursor_position();
		restore_cursor_position();
		clear_line(mode: ansi::LineClearMode);
		clear_screen(mode: ansi::ClearMode);
		clear_tabs(mode: ansi::TabulationClearMode);
		set_tabs(interval: u16);
		reset_state();
		reverse_index();
		terminal_attribute(attribute: ansi::Attr);
		set_mode(mode: ansi::Mode);
		unset_mode(mode: ansi::Mode);
		report_mode(mode: ansi::Mode);
		set_private_mode(mode: ansi::PrivateMode);
		unset_private_mode(mode: ansi::PrivateMode);
		report_private_mode(mode: ansi::PrivateMode);
		set_scrolling_region(top: usize, bottom: Option<usize>);
		set_keypad_application_mode();
		unset_keypad_application_mode();
		set_active_charset(index: ansi::CharsetIndex);
		configure_charset(index: ansi::CharsetIndex, charset: ansi::StandardCharset);
		set_color(index: usize, color: ansi::Rgb);
		dynamic_color_sequence(prefix: String, index: usize, terminator: &str);
		reset_color(index: usize);
		clipboard_store(clipboard: u8, text: &[u8]);
		clipboard_load(clipboard: u8, terminator: &str);
		decaln();
		push_title();
		pop_title();
		text_area_size_pixels();
		text_area_size_chars();
		set_mouse_cursor_icon(icon: ansi::cursor_icon::CursorIcon);
		report_keyboard_mode();
		push_keyboard_mode(mode: ansi::KeyboardModes);
		pop_keyboard_modes(count: u16);
		set_keyboard_mode(mode: ansi::KeyboardModes, how: ansi::KeyboardModesApplyBehavior);
		set_modify_other_keys(mode: ansi::ModifyOtherKeys);
		report_modify_other_keys();
		set_scp(path: ansi::ScpCharPath, mode: ansi::ScpUpdateMode);
	}
}

#[cfg(test)]
mod tests {
	use std::sync::mpsc;

	use alacritty_terminal::{
		event::Event,
		term::{Config, test::TermSize},
		vte::ansi::Processor,
	};

	use super::*;

	struct Told(mpsc::Sender<Event>);

	impl EventListener for Told {
		fn send_event(&self, event: Event) {
			self.0.send(event).unwrap();
		}
	}

	#[test]
	fn a_few_bytes_do_not_take_the_memory() {
		let (tell, told) = mpsc::channel();
		let mut term = Term::new(Config::default(), &TermSize::new(20, 2), Told(tell));
		let mut parser: Processor = Processor::new();
		let mut print = |text: String| parser.advance(&mut Bounded(&mut term), text.as_bytes());

		let long = "x".repeat(5000);
		print(format!("\x1b]0;{long}\x07\x1b[22t\x1b[22t\x1b[23t"));
		// A letter and a wide one, each with a mark that is asked for again thousands of times.
		print("e\u{301}\x1b[60000b日\u{301}\x1b[60000b".into());
		print(format!("\x1b]8;;http://a/{long}\x07a"));
		// As they should be: a flag that is a letter with six marks, and a link.
		print("🏴\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}".into());
		print("\x1b]8;;http://a\x07b".into());

		let titles: Vec<usize> = told
			.try_iter()
			.filter_map(|event| match event {
				Event::Title(title) => Some(title.len()),
				_ => None,
			})
			.collect();
		assert_eq!(titles, [TITLE, TITLE]);
		let cells = &term.grid()[alacritty_terminal::index::Line(0)][..];
		let marks = |at: usize| cells[at].zerowidth().map_or(0, <[char]>::len);
		let link = |at: usize| cells[at].hyperlink().map(|link| link.uri().to_owned());
		assert_eq!([marks(0), marks(1), marks(4)], [MARKS, MARKS, 6]);
		assert_eq!([link(3), link(6)], [None, Some("http://a".into())]);
	}
}
