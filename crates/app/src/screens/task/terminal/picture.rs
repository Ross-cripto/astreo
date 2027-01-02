//! Between a terminal of the engine and the view that paints it.

use std::sync::Arc;

use astreo_engine::terminal::{
	Color, CursorShape, Key, Mouse, MouseAction, MouseButton, Place, Screen, Select, SelectBy,
	Size, Terminal, Wheel,
};
use astreo_ui::{
	TermColor, TermCursor, TermCursorShape, TermLink, TermMouseAction, TermRun, TermSelectBy,
	TermSelection, TerminalInput, TerminalPicture,
};
use gpui::{App, ClipboardItem};

/// A screen of the engine as the view reads it, without copying it.
pub struct Picture(pub Arc<Screen>);

impl TerminalPicture for Picture {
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
		// Nothing reads what is written in one that ended.
		let cursor = self.0.cursor.filter(|_| self.0.exit.is_none())?;
		Some(TermCursor {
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
		let spans = link.spans.iter();
		Some(TermLink {
			url: link.url.to_string(),
			spans: spans.map(|span| (span.row, span.start, span.end)).collect(),
		})
	}

	fn wants_mouse(&self) -> bool {
		self.0.mouse
	}
}

fn color(color: Color) -> TermColor {
	match color {
		Color::Default => TermColor::Default,
		Color::Named(index) => TermColor::Named(index),
		Color::Indexed(index) => TermColor::Indexed(index),
		Color::Rgb(r, g, b) => TermColor::Rgb(r, g, b),
	}
}

/// Does in a terminal what the person did on its view.
pub fn pass_on(terminal: &Terminal, input: TerminalInput, cx: &mut App) {
	match input {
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
			if let Some(text) = terminal.selected_text() {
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
				Some(gpui::MouseButton::Left) => Some(MouseButton::Left),
				Some(gpui::MouseButton::Middle) => Some(MouseButton::Middle),
				Some(gpui::MouseButton::Right) => Some(MouseButton::Right),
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
			let by = |by| match by {
				TermSelectBy::Cell => SelectBy::Cell,
				TermSelectBy::Word => SelectBy::Word,
				TermSelectBy::Line => SelectBy::Line,
				TermSelectBy::Block => SelectBy::Block,
			};
			terminal.select(match start {
				Some(start) => Select::Start(place, by(start)),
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
		// The view only gives addresses of the web and of mail.
		TerminalInput::OpenLink(url) => cx.open_url(&url),
	}
}
