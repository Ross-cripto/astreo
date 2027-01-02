//! What the agent answered to a note, right under it, and writing again about it.

use astreo_engine::{Note, NoteId};
use astreo_ui::Markdown;
use gpui::{Context, Div, FontWeight, Window, div, prelude::*, px};

use super::ChangesView;
use crate::{look, text::task as text};

impl ChangesView {
	/// Keeps a view of each answer there is, which holds what is selected in it.
	pub(super) fn hear_answers(&mut self, cx: &mut Context<Self>) {
		let notes = &self.review.notes;
		self.answered.retain(|id, _| {
			notes
				.iter()
				.any(|note| note.id == *id && note.answer.is_some())
		});
		for note in notes {
			let Some(answer) = &note.answer else {
				continue;
			};
			let view = self.answered.entry(note.id).or_insert_with(|| {
				cx.new(|cx| Markdown::new(text::copy_code(cx), cx).colors(look::answer_colors))
			});
			view.update(cx, |view, cx| view.set_text(answer, cx));
		}
	}

	/// With the name of the agent, as its questions.
	pub(super) fn answer(&self, note: NoteId, cx: &Context<Self>) -> Option<Div> {
		let view = self.answered.get(&note)?;
		let world = &self.state.read(cx).world;
		let agent = world
			.task(self.task)
			.map(|task| task.agent)
			.unwrap_or_default();
		let name = div()
			.flex_none()
			.font_weight(FontWeight::SEMIBOLD)
			.child(look::agent_name(agent));
		let said = div().flex_1().min_w_0().text_pretty().child(view.clone());
		Some(div().flex().gap(px(7.)).mt(px(6.)).child(name).child(said))
	}

	/// Writes a new note on the lines of one that was answered, which goes with what was said.
	pub(super) fn write_back(&mut self, note: NoteId, window: &mut Window, cx: &mut Context<Self>) {
		let found = self.review.notes.iter().find(|other| other.id == note);
		let Some(reply) = found.map(|found| Note::reply(found)) else {
			return;
		};
		// What was being written waits as it is.
		if self.writing.is_some() {
			self.keep_writing(window, cx);
		}
		self.write(reply, None, window, cx);
	}
}
