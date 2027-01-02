//! What a field holds and how it is edited, without anything of how it looks.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;
use zeroize::Zeroizing;

use super::content::{Content, MENTION};

/// Two byte offsets. They are the same when nothing is selected, and then it is where the caret is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Selection {
	/// The end that stays when the selection grows.
	pub anchor: usize,
	/// The end that moves.
	pub head: usize,
}

impl Selection {
	pub fn caret(at: usize) -> Self {
		Self {
			anchor: at,
			head: at,
		}
	}

	pub fn of(range: Range<usize>) -> Self {
		Self {
			anchor: range.start,
			head: range.end,
		}
	}

	pub fn range(&self) -> Range<usize> {
		self.anchor.min(self.head)..self.anchor.max(self.head)
	}

	pub fn is_caret(&self) -> bool {
		self.anchor == self.head
	}
}

/// How an edit was made, which decides what is undone with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EditKind {
	Typed,
	Erased,
	/// A paste, a cut, a mention: undone alone.
	Whole,
}

#[derive(Debug)]
struct Edit {
	at: usize,
	removed: Content,
	inserted: Content,
	before: Selection,
	after: Selection,
	kind: EditKind,
}

const MAX_UNDO: usize = 500;

#[derive(Debug, Default)]
struct History {
	undo: Vec<Edit>,
	redo: Vec<Edit>,
	/// Whether the next edit can join the last one.
	is_open: bool,
}

impl History {
	fn push(&mut self, edit: Edit) {
		self.redo.clear();
		if self.is_open
			&& let Some(last) = self.undo.last_mut()
			&& last.join(&edit)
		{
			return;
		}
		if self.undo.len() == MAX_UNDO {
			self.undo.remove(0);
		}
		self.is_open = edit.kind != EditKind::Whole;
		self.undo.push(edit);
	}
}

impl Edit {
	/// Takes in an edit that goes on with this one: more letters, or more deleting.
	fn join(&mut self, next: &Edit) -> bool {
		if self.kind != next.kind {
			return false;
		}
		match self.kind {
			EditKind::Typed => {
				let goes_on = next.removed.is_empty()
					&& next.at == self.at + self.inserted.len()
					&& !self.inserted.text().ends_with('\n');
				if goes_on {
					self.inserted.push(&next.inserted);
				}
				self.after = if goes_on { next.after } else { self.after };
				goes_on
			}
			EditKind::Erased => {
				if next.at + next.removed.len() == self.at {
					self.removed.splice(0..0, &next.removed);
					self.at = next.at;
				} else if next.at == self.at {
					self.removed.push(&next.removed);
				} else {
					return false;
				}
				self.after = next.after;
				true
			}
			EditKind::Whole => false,
		}
	}
}

/// Text an input method is still writing. It is not in the history until it is done.
#[derive(Debug)]
struct Composition {
	range: Range<usize>,
	replaced: Content,
	before: Selection,
}

/// A name being written after one of the characters that open a menu, such as `@rec`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Call {
	pub trigger: char,
	/// From the trigger to the caret.
	pub range: Range<usize>,
}

/// What is written in a field that doesn't show it. Each of its characters is a [`DOT`] in the content,
/// so nothing that reads the field can tell it, and it is not in the history either.
#[derive(Default)]
struct Hidden(Zeroizing<String>);

const DOT: char = '•';

impl std::fmt::Debug for Hidden {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str("Hidden")
	}
}

impl Hidden {
	/// Puts `new` where the dots of `range` are, and gives the dots for it.
	fn put(&mut self, range: &Range<usize>, new: &str) -> Content {
		let byte = |dots: usize| {
			let character = self.0.char_indices().nth(dots / DOT.len_utf8());
			character.map_or(self.0.len(), |(at, _)| at)
		};
		let (start, end) = (byte(range.start), byte(range.end));
		// In one of its size from the start: a string that grows leaves what it had where it was.
		let mut all = Zeroizing::new(String::with_capacity(self.0.len() + new.len()));
		for part in [&self.0[..start], new, &self.0[end..]] {
			all.push_str(part);
		}
		self.0 = all;
		Content::from_text(&DOT.to_string().repeat(new.chars().count()))
	}
}

#[derive(Debug, Default)]
pub(super) struct Model {
	content: Content,
	selection: Selection,
	composition: Option<Composition>,
	history: History,
	hidden: Option<Hidden>,
	/// Changes each time the content does.
	revision: u64,
}

impl Model {
	/// From now on it shows a dot for each character, whoever asks.
	pub fn hide(&mut self) {
		self.hidden = Some(Hidden::default());
		self.reset(Content::default());
	}

	pub fn is_hidden(&self) -> bool {
		self.hidden.is_some()
	}

	/// What is under the dots, and leaves it empty.
	pub fn take_hidden(&mut self) -> Zeroizing<String> {
		let hidden = self.hidden.as_mut().map(std::mem::take);
		self.reset(Content::default());
		hidden.unwrap_or_default().0
	}

	pub fn content(&self) -> &Content {
		&self.content
	}

	pub fn text(&self) -> &str {
		self.content.text()
	}

	pub fn selection(&self) -> Selection {
		self.selection
	}

	pub fn revision(&self) -> u64 {
		self.revision
	}

	/// What an input method is still writing.
	pub fn composing(&self) -> Option<Range<usize>> {
		self.composition
			.as_ref()
			.map(|composition| composition.range.clone())
	}

	/// Starts again with this content, and forgets how it was written.
	pub fn reset(&mut self, content: Content) {
		if self.hidden.is_some() {
			self.hidden = Some(Hidden::default());
			self.content = Content::default();
			self.put(0..0, content);
		} else {
			self.selection = Selection::caret(content.len());
			self.content = content;
		}
		self.composition = None;
		self.history = History::default();
		self.revision += 1;
	}

	/// Moves the caret or changes what is selected. What is typed next is undone apart.
	pub fn select(&mut self, selection: Selection) {
		self.finish_composing();
		self.history.is_open = false;
		self.selection = Selection {
			anchor: self.nearest_boundary(selection.anchor),
			head: self.nearest_boundary(selection.head),
		};
	}

	/// Puts `new` in the place of `range` and leaves the caret after it.
	pub fn replace(&mut self, range: Range<usize>, new: Content, kind: EditKind) -> bool {
		self.finish_composing();
		if range.is_empty() && new.is_empty() {
			return false;
		}
		let before = self.selection;
		let removed = self.content.slice(range.clone());
		if self.is_hidden() {
			self.put(range, new);
			return true;
		}
		self.put(range.clone(), new.clone());
		self.history.push(Edit {
			at: range.start,
			removed,
			inserted: new,
			before,
			after: self.selection,
			kind,
		});
		true
	}

	/// Gives where it ends.
	fn put(&mut self, range: Range<usize>, new: Content) -> usize {
		let shown = match &mut self.hidden {
			Some(hidden) => {
				let dots = hidden.put(&range, new.text());
				new.wipe();
				dots
			}
			None => new,
		};
		self.content.splice(range.clone(), &shown);
		let end = range.start + shown.len();
		self.selection = Selection::caret(end);
		self.revision += 1;
		end
	}

	/// What the keyboard or the input method writes. Without a range it goes where the input
	/// method was writing, or else over the selection.
	pub fn write(&mut self, range: Option<Range<usize>>, new: Content) -> bool {
		let Some(composition) = self.composition.take_if(|composition| {
			range
				.as_ref()
				.is_none_or(|range| *range == composition.range)
		}) else {
			let range = range.unwrap_or_else(|| self.selection.range());
			return self.replace(range, new, EditKind::Typed);
		};
		let start = composition.range.start;
		let end = self.put(composition.range.clone(), new);
		self.record(composition, self.content.slice(start..end));
		true
	}

	/// What an input method is writing and can still change. `selected` is counted from its start.
	pub fn compose(
		&mut self,
		range: Option<Range<usize>>,
		new: Content,
		selected: Option<Range<usize>>,
	) {
		if let (Some(range), Some(composing)) = (&range, self.composing())
			&& *range != composing
		{
			self.finish_composing();
		}
		let range = range
			.or_else(|| self.composing())
			.unwrap_or_else(|| self.selection.range());
		let (replaced, before) = match self.composition.take() {
			Some(composition) => (composition.replaced, composition.before),
			None => (self.content.slice(range.clone()), self.selection),
		};
		let end = self.put(range.clone(), new);
		let composition = Composition {
			range: range.start..end,
			replaced,
			before,
		};
		if end == range.start {
			self.record(composition, Content::default());
			return;
		}
		if let Some(selected) = selected.filter(|_| !self.is_hidden()) {
			self.selection = Selection {
				anchor: self.nearest_boundary(range.start + selected.start),
				head: self.nearest_boundary(range.start + selected.end),
			};
		}
		self.composition = Some(composition);
	}

	/// Takes what the input method was writing as written.
	pub fn finish_composing(&mut self) -> bool {
		let Some(composition) = self.composition.take() else {
			return false;
		};
		let written = self.content.slice(composition.range.clone());
		self.record(composition, written);
		true
	}

	fn record(&mut self, composition: Composition, written: Content) {
		if composition.replaced == written || self.is_hidden() {
			return;
		}
		self.history.push(Edit {
			at: composition.range.start,
			removed: composition.replaced,
			inserted: written,
			before: composition.before,
			after: self.selection,
			kind: EditKind::Typed,
		});
	}

	pub fn undo(&mut self) -> bool {
		self.finish_composing();
		self.history.is_open = false;
		let Some(edit) = self.history.undo.pop() else {
			return false;
		};
		self.put(edit.at..edit.at + edit.inserted.len(), edit.removed.clone());
		self.selection = edit.before;
		self.history.redo.push(edit);
		true
	}

	pub fn redo(&mut self) -> bool {
		self.finish_composing();
		self.history.is_open = false;
		let Some(edit) = self.history.redo.pop() else {
			return false;
		};
		self.put(edit.at..edit.at + edit.removed.len(), edit.inserted.clone());
		self.selection = edit.after;
		self.history.undo.push(edit);
		true
	}

	/// The line that holds `at`, without its newline. It can take several rows on screen.
	pub fn line(&self, at: usize) -> Range<usize> {
		let text = self.text();
		let start = text[..at].rfind('\n').map_or(0, |newline| newline + 1);
		let end = text[at..].find('\n').map_or(text.len(), |len| at + len);
		start..end
	}

	/// The offset where a person would see a character start, at `at` or before it.
	pub fn nearest_boundary(&self, at: usize) -> usize {
		let text = self.text();
		let at = text.floor_char_boundary(at);
		let line = self.line(at);
		if at == line.start || at == line.end {
			return at;
		}
		let mut cursor =
			unicode_segmentation::GraphemeCursor::new(at - line.start, line.len(), true);
		match cursor.is_boundary(&text[line.clone()], 0) {
			Ok(false) => self.before(at),
			_ => at,
		}
	}

	pub fn before(&self, at: usize) -> usize {
		let start = self.line(at).start;
		match self.text()[start..at].graphemes(true).next_back() {
			Some(grapheme) => at - grapheme.len(),
			None => start.saturating_sub(1),
		}
	}

	pub fn after(&self, at: usize) -> usize {
		let line = self.line(at);
		match self.text()[at..line.end].graphemes(true).next() {
			Some(grapheme) => at + grapheme.len(),
			None => (line.end + 1).min(self.text().len()),
		}
	}

	/// The start of the word before `at`.
	pub fn word_before(&self, mut at: usize) -> usize {
		loop {
			let start = self.line(at).start;
			let word = self.text()[start..at]
				.split_word_bound_indices()
				.rev()
				.find(|(_, piece)| is_word(piece));
			match word {
				Some((word, _)) => return start + word,
				None if start == 0 => return 0,
				None => at = start - 1,
			}
		}
	}

	/// The end of the word after `at`.
	pub fn word_after(&self, mut at: usize) -> usize {
		loop {
			let end = self.line(at).end;
			let word = self.text()[at..end]
				.split_word_bound_indices()
				.find(|(_, piece)| is_word(piece));
			match word {
				Some((word, piece)) => return at + word + piece.len(),
				None if end == self.text().len() => return end,
				None => at = end + 1,
			}
		}
	}

	/// What a double click selects.
	pub fn word_at(&self, at: usize) -> Range<usize> {
		let line = self.line(at);
		if self.is_hidden() {
			return line;
		}
		self.text()[line.clone()]
			.split_word_bound_indices()
			.map(|(start, piece)| line.start + start..line.start + start + piece.len())
			.take_while(|word| word.start <= at)
			.last()
			.unwrap_or(line)
	}

	/// The line with its newline, which is what a triple click selects.
	pub fn whole_line(&self, at: usize) -> Range<usize> {
		let line = self.line(at);
		line.start..(line.end + 1).min(self.text().len())
	}

	/// The name being written where the caret is, if one of `triggers` started it.
	pub fn call(&self, triggers: &str) -> Option<Call> {
		if triggers.is_empty() || !self.selection.is_caret() && self.composition.is_none() {
			return None;
		}
		let caret = self.selection.head;
		let line = self.line(caret);
		let written = &self.text()[line.start..caret];
		for (at, c) in written.char_indices().rev() {
			if c.is_whitespace() || c == MENTION {
				return None;
			}
			let starts_word = written[..at].chars().next_back().is_none_or(|c| {
				c.is_whitespace() || matches!(c, MENTION | '(' | '[' | '"' | '¿' | '¡')
			});
			if starts_word {
				let is_call = triggers.contains(c) && !written[at + c.len_utf8()..].contains(c);
				return is_call.then(|| Call {
					trigger: c,
					range: line.start + at..caret,
				});
			}
		}
		None
	}

	/// The same call with all that is written after it in its line, whatever it is.
	pub fn call_from(&self, call: &Call) -> Option<Call> {
		let caret = self.selection.head;
		let start = call.range.start;
		let written = self.text().get(start..caret)?;
		let is_there = written.starts_with(call.trigger)
			&& !written.contains(['\n', MENTION])
			&& (self.selection.is_caret() || self.composition.is_some());
		is_there.then_some(Call {
			trigger: call.trigger,
			range: start..caret,
		})
	}
}

fn is_word(piece: &str) -> bool {
	piece
		.chars()
		.any(|c| c.is_alphanumeric() || matches!(c, '_' | MENTION) || c >= '\u{1F000}')
}

#[cfg(test)]
mod tests {
	use super::super::content::{Mention, Piece};
	use super::*;

	fn model(text: &str) -> Model {
		let mut model = Model::default();
		model.reset(Content::from_text(text));
		model
	}

	fn type_in(model: &mut Model, text: &str) {
		for c in text.chars() {
			model.write(None, Content::from_text(c.encode_utf8(&mut [0; 4])));
		}
	}

	fn erase(model: &mut Model, count: usize) {
		for _ in 0..count {
			let caret = model.selection().head;
			model.replace(
				model.before(caret)..caret,
				Content::default(),
				EditKind::Erased,
			);
		}
	}

	#[test]
	fn the_caret_jumps_over_whole_characters() {
		for character in [
			"é",
			"e\u{301}",
			"👍🏽",
			"👩‍👩‍👧‍👦",
			"🇪🇸",
			"🏴󠁧󠁢󠁳󠁣󠁴󠁿",
			"语",
			"שׁ",
			"한",
			"☀️",
			"1️⃣",
		] {
			let model = model(&format!("a{character}b"));
			let end = 1 + character.len();
			assert_eq!(model.after(1), end, "after {character}");
			assert_eq!(model.before(end), 1, "before {character}");
			for inside in 2..end {
				assert_eq!(model.nearest_boundary(inside), 1, "inside {character}");
			}
		}
		let flags = model("🇪🇸🇫🇷🇵🇹");
		assert_eq!(flags.before(24), 16);
		assert_eq!(flags.before(16), 8);
	}

	#[test]
	fn the_caret_goes_from_line_to_line() {
		let model = model("ab\n\ncd");
		assert_eq!(model.after(2), 3);
		assert_eq!(model.after(3), 4);
		assert_eq!(model.before(4), 3);
		assert_eq!(model.before(3), 2);
		assert_eq!(model.before(0), 0);
		assert_eq!(model.after(6), 6);
	}

	#[test]
	fn words() {
		let text = "¿Qué tal, mundo_1?\n  otra línea";
		let model = model(text);
		let ends: Vec<_> = std::iter::successors(Some(0), |at| Some(model.word_after(*at)))
			.skip(1)
			.take(5)
			.map(|at| &text[..at])
			.collect();
		assert_eq!(
			ends,
			[
				"¿Qué",
				"¿Qué tal",
				"¿Qué tal, mundo_1",
				"¿Qué tal, mundo_1?\n  otra",
				text
			]
		);
		let starts: Vec<_> =
			std::iter::successors(Some(text.len()), |at| Some(model.word_before(*at)))
				.skip(1)
				.take(6)
				.map(|at| &text[at..])
				.collect();
		assert_eq!(
			starts,
			[
				"línea",
				"otra línea",
				"mundo_1?\n  otra línea",
				"tal, mundo_1?\n  otra línea",
				"Qué tal, mundo_1?\n  otra línea",
				text
			]
		);
		assert_eq!(&text[model.word_at(text.find("und").unwrap())], "mundo_1");
		assert_eq!(&text[model.word_at(text.len())], "línea");
	}

	#[test]
	fn what_is_typed_together_is_undone_together() {
		let mut model = model("");
		type_in(&mut model, "hola mundo");
		erase(&mut model, 3);
		type_in(&mut model, "s");
		assert_eq!(model.text(), "hola mus");
		assert!(model.undo());
		assert_eq!(model.text(), "hola mu");
		assert!(model.undo());
		assert_eq!(model.text(), "hola mundo");
		assert!(model.undo());
		assert_eq!(model.text(), "");
		assert!(!model.undo());
		for text in ["hola mundo", "hola mu", "hola mus"] {
			assert!(model.redo());
			assert_eq!(model.text(), text);
		}
		assert!(!model.redo());
	}

	#[test]
	fn moving_the_caret_or_a_newline_starts_another_undo() {
		let mut model = model("");
		type_in(&mut model, "uno\ndos");
		model.select(Selection::caret(0));
		type_in(&mut model, "x");
		assert_eq!(model.text(), "xuno\ndos");
		model.undo();
		assert_eq!(model.text(), "uno\ndos");
		assert_eq!(model.selection(), Selection::caret(0));
		model.undo();
		assert_eq!(model.text(), "uno\n");
		model.undo();
		assert_eq!(model.text(), "");
	}

	#[test]
	fn undo_gives_back_what_was_selected() {
		let mut model = model("uno dos tres");
		model.select(Selection { anchor: 7, head: 4 });
		type_in(&mut model, "2 y");
		assert_eq!(model.text(), "uno 2 y tres");
		model.undo();
		assert_eq!(model.text(), "uno dos tres");
		assert_eq!(model.selection(), Selection { anchor: 7, head: 4 });
		model.redo();
		assert_eq!(model.text(), "uno 2 y tres");
		assert_eq!(model.selection(), Selection::caret(7));
	}

	#[test]
	fn deleting_forwards_is_undone_together() {
		let mut model = model("abcdef");
		model.select(Selection::caret(1));
		for _ in 0..3 {
			model.replace(1..2, Content::default(), EditKind::Erased);
		}
		assert_eq!(model.text(), "aef");
		model.undo();
		assert_eq!(model.text(), "abcdef");
	}

	#[test]
	fn a_dead_key_is_one_letter_of_what_is_typed() {
		let mut model = model("");
		type_in(&mut model, "canci");
		model.compose(None, Content::from_text("´"), Some(0..2));
		assert_eq!(model.text(), "canci´");
		assert_eq!(model.composing(), Some(5..7));
		model.write(None, Content::from_text("ó"));
		type_in(&mut model, "n");
		assert_eq!(model.text(), "canción");
		assert_eq!(model.composing(), None);
		model.undo();
		assert_eq!(model.text(), "");
		model.redo();
		assert_eq!(model.text(), "canción");
	}

	#[test]
	fn an_input_method_can_change_its_mind() {
		let mut model = model("ab");
		model.select(Selection::of(0..2));
		model.compose(None, Content::from_text("に"), None);
		model.compose(None, Content::from_text("にほん"), Some(9..9));
		model.compose(None, Content::from_text("日本"), Some(0..6));
		assert_eq!(model.selection(), Selection::of(0..6));
		model.compose(None, Content::default(), None);
		assert_eq!(model.text(), "");
		assert_eq!(model.composing(), None);
		model.undo();
		assert_eq!(model.text(), "ab");

		model.compose(Some(1..2), Content::from_text("か"), None);
		assert!(model.finish_composing());
		assert_eq!(model.text(), "aか");
		model.undo();
		assert_eq!(model.text(), "ab");
	}

	#[test]
	fn an_accent_chosen_from_the_popup_replaces_its_letter() {
		let mut model = model("");
		type_in(&mut model, "cafe");
		model.write(Some(3..4), Content::from_text("é"));
		assert_eq!(model.text(), "café");
		assert_eq!(model.selection(), Selection::caret(5));
	}

	#[test]
	fn what_is_hidden_is_only_in_one_place() {
		let mut model = Model::default();
		model.hide();
		type_in(&mut model, "sk_ñ1");
		model.replace(3..3, Content::from_text("X\nY"), EditKind::Whole);
		assert_eq!(model.text(), "••••••••");
		assert_eq!(model.selection(), Selection::caret(12));
		model.select(Selection::of(0..3));
		model.compose(None, Content::from_text("´"), Some(0..2));
		assert_eq!(model.composing(), Some(0..3));
		model.write(None, Content::from_text("á"));
		assert!(!model.undo());
		assert_eq!(model.text(), "••••••••");
		assert_eq!(model.word_before(model.text().len()), 0);
		assert!(!format!("{model:?}").contains("sk"));
		assert_eq!(*model.take_hidden(), "áX\nYk_ñ1");
		assert_eq!(model.text(), "");
		assert!(model.take_hidden().is_empty());
		model.reset(Content::from_text("other"));
		assert_eq!(model.text(), "•••••");
		assert_eq!(*model.take_hidden(), "other");
	}

	#[test]
	fn a_mention_is_one_character() {
		let mut model = model("ve ");
		let mention = Mention::new("1", "@Receta.tsx");
		let end = model.text().len();
		model.replace(
			end..end,
			Content::from_pieces([Piece::Mention(mention), Piece::Text(" ".into())]),
			EditKind::Whole,
		);
		assert_eq!(model.content().plain(), "ve @Receta.tsx ");
		assert_eq!(model.word_before(model.text().len()), 3);
		erase(&mut model, 2);
		assert_eq!(model.content().plain(), "ve ");
		model.undo();
		assert_eq!(model.content().plain(), "ve @Receta.tsx ");
	}

	#[test]
	fn a_name_is_called_after_a_trigger() {
		let call = |text: &str| {
			model(text)
				.call("@/")
				.map(|call| text[call.range].to_owned())
		};
		assert_eq!(call("@"), Some("@".into()));
		assert_eq!(call("mira @rec"), Some("@rec".into()));
		assert_eq!(call("(@rec"), Some("@rec".into()));
		assert_eq!(call("@src/ui/fi"), Some("@src/ui/fi".into()));
		assert_eq!(call("una\n/pl"), Some("/pl".into()));
		assert_eq!(call("mira @rec "), None);
		assert_eq!(call("correo@ejemplo"), None);
		assert_eq!(call("y/o"), None);
		assert_eq!(call("/usr/bin"), None);
		assert_eq!(call("hola"), None);
		assert_eq!(call(""), None);
	}

	#[test]
	fn a_call_that_takes_spaces_ends_with_its_line() {
		let mut model = model("see @how to");
		let call = Call {
			trigger: '@',
			range: 4..8,
		};
		assert_eq!(model.call_from(&call).unwrap().range, 4..11);
		type_in(&mut model, " cook");
		assert_eq!(model.call_from(&call).unwrap().range, 4..16);
		type_in(&mut model, "\n");
		assert_eq!(model.call_from(&call), None);
		model.select(Selection::caret(2));
		assert_eq!(model.call_from(&call), None);
	}
}
