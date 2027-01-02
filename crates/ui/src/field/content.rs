use std::{borrow::Cow, ops::Range, rc::Rc};

use gpui::{AnyElement, App, IntoElement, Pixels, SharedString, px};
use zeroize::Zeroize;

/// The character that stands for a mention in the text of a field.
pub(super) const MENTION: char = '\u{FFFC}';

/// Something named in a text that is one thing, such as a file or a command: the caret jumps over
/// it, and it is deleted and copied whole.
#[derive(Clone)]
pub struct Mention {
	/// Whatever the screen needs to know what this is. The field only keeps it.
	pub id: SharedString,
	/// What it is when copied as plain text, or read aloud.
	pub text: SharedString,
	/// What shows.
	pub label: SharedString,
	/// What shows after the label, dimmer.
	pub detail: Option<SharedString>,
	pub(super) mark: Option<Mark>,
}

#[derive(Clone)]
pub(super) struct Mark {
	pub size: Pixels,
	pub render: Rc<dyn Fn(&App) -> AnyElement>,
}

impl Mention {
	/// It shows its own text until [`Mention::label`] says otherwise.
	pub fn new(id: impl Into<SharedString>, text: impl Into<SharedString>) -> Self {
		let text = text.into();
		Self {
			id: id.into(),
			label: text.clone(),
			text,
			detail: None,
			mark: None,
		}
	}

	pub fn label(mut self, label: impl Into<SharedString>) -> Self {
		self.label = label.into();
		self
	}

	pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
		self.detail = Some(detail.into());
		self
	}

	/// What goes before the label, in a square of this size: an icon, a bot.
	pub fn mark<E: IntoElement>(mut self, size: f32, render: impl Fn(&App) -> E + 'static) -> Self {
		self.mark = Some(Mark {
			size: px(size),
			render: Rc::new(move |cx| render(cx).into_any_element()),
		});
		self
	}
}

impl PartialEq for Mention {
	fn eq(&self, other: &Self) -> bool {
		self.id == other.id
			&& self.text == other.text
			&& self.label == other.label
			&& self.detail == other.detail
	}
}

impl std::fmt::Debug for Mention {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		write!(f, "Mention({}, {})", self.id, self.text)
	}
}

/// A piece of what a field holds.
#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
	Text(String),
	Mention(Mention),
}

/// Text with mentions in it. Each mention is a [`MENTION`] in `text`, and `mentions` says which
/// one, by its byte offset and in order.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Content {
	text: String,
	mentions: Vec<(usize, Mention)>,
}

impl Content {
	/// Text as it is kept: lines end in `\n`, and nothing the person can't see or that could be
	/// taken for a mention.
	pub fn from_text(text: &str) -> Self {
		Self {
			text: clean(text).into_owned(),
			mentions: Vec::new(),
		}
	}

	/// Leaves nothing of it in the memory.
	pub fn wipe(mut self) {
		self.text.zeroize();
	}

	pub fn from_pieces(pieces: impl IntoIterator<Item = Piece>) -> Self {
		let mut content = Self::default();
		for piece in pieces {
			match piece {
				Piece::Text(text) => content.text.push_str(&clean(&text)),
				Piece::Mention(mention) => {
					content.mentions.push((content.text.len(), mention));
					content.text.push(MENTION);
				}
			}
		}
		content
	}

	pub fn pieces(&self) -> Vec<Piece> {
		let mut pieces = Vec::new();
		let mut start = 0;
		for (at, mention) in &self.mentions {
			if start < *at {
				pieces.push(Piece::Text(self.text[start..*at].to_owned()));
			}
			pieces.push(Piece::Mention(mention.clone()));
			start = at + MENTION.len_utf8();
		}
		if start < self.text.len() {
			pieces.push(Piece::Text(self.text[start..].to_owned()));
		}
		pieces
	}

	/// The text, with a [`MENTION`] where each mention is.
	pub fn text(&self) -> &str {
		&self.text
	}

	pub fn mentions(&self) -> &[(usize, Mention)] {
		&self.mentions
	}

	pub fn len(&self) -> usize {
		self.text.len()
	}

	pub fn is_empty(&self) -> bool {
		self.text.is_empty()
	}

	/// The text with each mention written out.
	pub fn plain(&self) -> String {
		self.plain_in(0..self.len())
	}

	pub fn plain_in(&self, range: Range<usize>) -> String {
		let mut plain = String::with_capacity(range.len());
		let mut start = range.start;
		for (at, mention) in self.mentions_in(&range) {
			plain.push_str(&self.text[start..*at]);
			plain.push_str(&mention.text);
			start = at + MENTION.len_utf8();
		}
		plain.push_str(&self.text[start..range.end]);
		plain
	}

	pub fn mentions_in(&self, range: &Range<usize>) -> &[(usize, Mention)] {
		let start = self.mentions.partition_point(|(at, _)| *at < range.start);
		let end = self.mentions.partition_point(|(at, _)| *at < range.end);
		&self.mentions[start..end]
	}

	pub fn slice(&self, range: Range<usize>) -> Self {
		Self {
			text: self.text[range.clone()].to_owned(),
			mentions: self
				.mentions_in(&range)
				.iter()
				.map(|(at, mention)| (at - range.start, mention.clone()))
				.collect(),
		}
	}

	pub fn push(&mut self, other: &Self) {
		let end = self.len();
		self.splice(end..end, other);
	}

	pub fn splice(&mut self, range: Range<usize>, new: &Self) {
		self.text.replace_range(range.clone(), &new.text);
		let start = self.mentions.partition_point(|(at, _)| *at < range.start);
		let end = self.mentions.partition_point(|(at, _)| *at < range.end);
		for (at, _) in &mut self.mentions[end..] {
			*at = *at - range.len() + new.len();
		}
		self.mentions.splice(
			start..end,
			new.mentions
				.iter()
				.map(|(at, mention)| (range.start + at, mention.clone())),
		);
	}

	/// The same in one line and without mentions, for a field that has only one.
	pub fn into_one_line(self) -> Self {
		let plain = if self.mentions.is_empty() {
			self.text
		} else {
			self.plain()
		};
		let text = match plain.trim_end_matches('\n') {
			text if text.contains('\n') => text.replace('\n', " "),
			text => text.to_owned(),
		};
		Self {
			text,
			mentions: Vec::new(),
		}
	}
}

fn clean(text: &str) -> Cow<'_, str> {
	let is_line_end = |c| matches!(c, '\r' | '\u{85}' | '\u{2028}' | '\u{2029}');
	let is_dropped = |c: char| c == MENTION || (c.is_control() && c != '\n' && c != '\t');
	if !text.contains(|c| is_line_end(c) || is_dropped(c)) {
		return Cow::Borrowed(text);
	}
	let mut clean = String::with_capacity(text.len());
	let mut chars = text.chars().peekable();
	while let Some(c) = chars.next() {
		if is_line_end(c) {
			if c == '\r' {
				chars.next_if_eq(&'\n');
			}
			clean.push('\n');
		} else if !is_dropped(c) {
			clean.push(c);
		}
	}
	Cow::Owned(clean)
}

#[cfg(test)]
mod tests {
	use super::*;

	fn file() -> Mention {
		Mention::new("file:1", "@Receta.tsx").label("Receta.tsx")
	}

	fn sample() -> Content {
		Content::from_pieces([
			Piece::Text("mira ".into()),
			Piece::Mention(file()),
			Piece::Text(" y ".into()),
			Piece::Mention(Mention::new("plan", "/plan")),
		])
	}

	#[test]
	fn any_line_ending_becomes_a_newline() {
		let content = Content::from_text("a\r\nb\rc\nd\u{2028}e\u{2029}\r\n\r\nf");
		assert_eq!(content.text(), "a\nb\nc\nd\ne\n\n\nf");
	}

	#[test]
	fn what_cannot_be_seen_is_dropped() {
		let content = Content::from_text("\u{1b}[31mred\u{0}\t\u{FFFC}ok");
		assert_eq!(content.text(), "[31mred\tok");
		assert!(content.mentions().is_empty());
	}

	#[test]
	fn pieces_come_back_in_order() {
		let content = sample();
		assert_eq!(Content::from_pieces(content.pieces()), content);
		assert_eq!(content.plain(), "mira @Receta.tsx y /plan");
	}

	#[test]
	fn mentions_follow_the_text_around_them() {
		let mut content = sample();
		content.splice(0..4, &Content::from_text("¡eh!, mira bien"));
		assert_eq!(content.plain(), "¡eh!, mira bien @Receta.tsx y /plan");

		let at = content.mentions()[0].0;
		content.splice(at - 1..at + MENTION.len_utf8(), &Content::default());
		assert_eq!(content.plain(), "¡eh!, mira bien y /plan");
		assert_eq!(content.mentions().len(), 1);

		let copy = content.slice("¡eh!,".len()..content.len());
		content.splice(0..0, &copy);
		assert_eq!(content.plain(), " mira bien y /plan¡eh!, mira bien y /plan");
		assert_eq!(content.mentions().len(), 2);
	}

	#[test]
	fn one_line_has_no_newlines_nor_mentions() {
		let mut content = sample();
		content.push(&Content::from_text("\notra\n"));
		let line = content.into_one_line();
		assert_eq!(line.text(), "mira @Receta.tsx y /plan otra");
		assert!(line.mentions().is_empty());
	}
}
