//! What a task changed, file by file in one long page, with what the person writes on its lines. On
//! the whole screen it has the files at the side and can show what was there before.

mod answered;
mod draw;
mod files;
mod page;
mod search;
mod slide;
#[cfg(all(test, feature = "sample"))]
mod tests;
mod tree;

use std::{
	collections::{HashMap, HashSet},
	sync::Arc,
};

use astreo_engine::{
	Changes, Command, FileChange, LineChange, Note, NoteId, Numbers, Question, Review,
	ReviewCommand, Row, TaskDraft, TaskId,
};
use astreo_ui::{Field, FieldEvent, Markdown, button, code_height};
use gpui::{
	App, Context, Entity, EventEmitter, FocusHandle, Focusable, ListAlignment, ListOffset,
	ListState, Pixels, Subscription, Window, div, prelude::*, px,
};

use super::write;
use crate::{
	AppState, Changed,
	text::{reaching, review as text},
};

use page::{Item, Page, is_asked};
use search::Search;
use slide::Slide;

pub enum ChangesEvent {
	/// Back to the conversation.
	Smaller,
}

/// A line of the page, by its file and its row in it.
type Place = (usize, usize);

pub struct ChangesView {
	task: TaskId,
	state: Entity<AppState>,
	changes: Arc<Changes>,
	/// Of each row of each file.
	numbers: Vec<Vec<Numbers>>,
	review: Arc<Review>,
	question: Option<Question>,
	/// The files in the order they are read.
	order: Vec<usize>,
	items: Vec<Item>,
	list: ListState,
	room_below: Pixels,
	slide: Slide,
	wide: bool,
	/// On the whole screen, what was there before goes beside what is there now.
	split: bool,
	closed_folders: HashSet<String>,
	/// The line under the pointer or the keyboard.
	pointed: Option<Place>,
	picked: Option<Picked>,
	writing: Option<Writing>,
	/// What the agent answered to the notes.
	answered: HashMap<NoteId, Entity<Markdown>>,
	search: Option<Search>,
	focus: FocusHandle,
	_subscription: Subscription,
}

/// The lines the person is choosing, all of one file.
#[derive(Clone, Copy)]
struct Picked {
	file: usize,
	/// Where it started.
	from: usize,
	to: usize,
	/// With the pointer, until it lets go.
	dragging: bool,
}

/// What the person is writing on some lines.
struct Writing {
	note: Note,
	/// A note that there was already.
	old: Option<NoteId>,
	field: Entity<Field>,
	_subscription: Subscription,
}

impl EventEmitter<ChangesEvent> for ChangesView {}

impl Focusable for ChangesView {
	fn focus_handle(&self, _: &App) -> FocusHandle {
		self.focus.clone()
	}
}

impl ChangesView {
	pub fn new(
		task: TaskId,
		state: Entity<AppState>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let subscription =
			cx.subscribe_in(
				&state,
				window,
				move |this, _, event, window, cx| match event {
					Changed::Conversation(id)
					| Changed::Changes(id)
					| Changed::Review(id)
					| Changed::Pull(id)
						if *id == task =>
					{
						this.load(cx);
					}
					Changed::Start => this.resume(window, cx),
					// The lines have another height when the person chooses another size.
					Changed::Settings => this.list.remeasure(),
					_ => {}
				},
			);
		let list = ListState::new(0, ListAlignment::Top, px(400.));
		list.set_scroll_handler({
			let this = cx.weak_entity();
			move |_, _, cx| {
				// The bar on top names the file in sight.
				this.update(cx, |_, cx| cx.notify()).ok();
			}
		});
		let mut this = Self {
			task,
			state,
			changes: Arc::default(),
			numbers: Vec::new(),
			review: Arc::default(),
			question: None,
			order: Vec::new(),
			items: Vec::new(),
			list,
			room_below: px(0.),
			slide: Slide::default(),
			wide: false,
			split: true,
			closed_folders: HashSet::new(),
			pointed: None,
			picked: None,
			writing: None,
			answered: HashMap::new(),
			search: None,
			focus: cx.focus_handle(),
			_subscription: subscription,
		};
		this.load(cx);
		this.resume(window, cx);
		this
	}

	/// Goes on with the note that was being written when Astreo closed.
	fn resume(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		if self.writing.is_some() {
			return;
		}
		let state = self.state.read(cx);
		let draft = state.task_drafts(self.task).find_map(|draft| match draft {
			TaskDraft::Note(note) => Some(note.clone()),
			_ => None,
		});
		if let Some(mut note) = draft {
			note.follow(&self.changes);
			let old = (note.id != NoteId(0)).then_some(note.id);
			self.start_writing(note, old, window, cx);
			self.lay_out(cx);
		}
	}

	fn load(&mut self, cx: &mut Context<Self>) {
		let state = self.state.read(cx);
		let changes = self.to_read(state);
		self.question = state.conversation(self.task).open_question().cloned();
		self.review = state.review(self.task);
		self.hear_answers(cx);
		if !Arc::ptr_eq(&changes, &self.changes) && changes != self.changes {
			// The rows are others.
			(self.pointed, self.picked) = (None, None);
			if let Some(writing) = &mut self.writing {
				writing.note.follow(&changes);
			}
			self.numbers = changes.files.iter().map(|file| file.numbers()).collect();
			self.changes = changes;
			let rows = self.changes.files.iter().flat_map(|file| &file.rows);
			self.slide.set_lines(rows.filter_map(|row| match row {
				Row::Line(line) => Some(&*line.code.text),
				Row::Fold { .. } => None,
			}));
			self.lay_out(cx);
			self.find(cx);
		} else {
			self.lay_out(cx);
		}
	}

	/// What the task changed. While the person decides what goes to a project of others, what goes.
	fn to_read(&self, state: &AppState) -> Arc<Changes> {
		let all = state.changes(self.task);
		let Some(offer) = &state.pull(self.task).offer else {
			return all;
		};
		let mut leaving = offer.changes().clone();
		for at in 0..leaving.files.len() {
			let file = &leaving.files[at];
			let known = all.files.iter().find(|known| known.path == file.path);
			if known.is_some_and(|known| known.read && known.version == file.version) {
				let files = &mut Arc::make_mut(&mut leaving).files;
				Arc::make_mut(&mut files[at]).read = true;
			}
		}
		leaving
	}

	fn is_split(&self) -> bool {
		self.wide && self.split
	}

	/// Makes the rows of the page again.
	fn lay_out(&mut self, cx: &mut Context<Self>) {
		self.order = if self.wide {
			tree::order(&self.changes)
		} else {
			(0..self.changes.files.len()).collect()
		};
		let draft = self
			.writing
			.as_ref()
			.filter(|writing| self.changed(writing).is_none());
		let page = Page {
			changes: &self.changes,
			order: &self.order,
			question: self.question.as_ref(),
			notes: &self.review.notes,
			draft: draft.map(|writing| &writing.note),
			split: self.is_split(),
		};
		let items = page.items();
		page::replace(&self.list, &self.items, &items);
		self.items = items;
		cx.notify();
	}

	pub fn is_wide(&self) -> bool {
		self.wide
	}

	pub fn set_wide(&mut self, wide: bool, cx: &mut Context<Self>) {
		if self.wide != wide {
			self.keep_file(|this| this.wide = wide, cx);
		}
	}

	pub fn set_split(&mut self, split: bool, cx: &mut Context<Self>) {
		self.keep_file(|this| this.split = split, cx);
	}

	/// Changes how the page is made without leaving the file in sight.
	fn keep_file(&mut self, change: impl FnOnce(&mut Self), cx: &mut Context<Self>) {
		let file = self.file_in_sight();
		change(self);
		self.items.clear();
		self.lay_out(cx);
		self.find(cx);
		self.go_to(file, cx);
	}

	/// Whether the open question is here, under the line it talks about.
	pub fn shows_question(&self) -> bool {
		self.items
			.iter()
			.any(|item| matches!(item, Item::Question { .. }))
	}

	/// The file whose lines are on top.
	fn file_in_sight(&self) -> usize {
		let top = self.list.logical_scroll_top().item_ix;
		let above = self.items.iter().take(top).rev();
		above
			.filter_map(|item| item.file())
			.next()
			.or_else(|| self.order.first().copied())
			.unwrap_or(0)
	}

	/// Under the last file there is what it lacks to be as high as the page.
	fn leave_room_below(&mut self) {
		let Some(Item::End) = self.items.last() else {
			return;
		};
		let is_head = |item: &Item| matches!(item, Item::Head { .. });
		let lines = self.items.iter().rev().take_while(|item| !is_head(item));
		let height = code_height(20.) * (lines.count() - 1) as f32;
		let room = (self.list.viewport_bounds().size.height - height).max(px(0.));
		if self.room_below != room {
			self.room_below = room;
			let end = self.items.len() - 1;
			self.list.splice(end..end + 1, 1);
		}
	}

	fn go_to(&mut self, file: usize, cx: &mut Context<Self>) {
		let head = Item::Head { file };
		// The first file has no head of its own in the page: the bar is always there.
		let item_ix = match self.items.iter().position(|item| *item == head) {
			Some(position) => position + 1,
			None if self.order.first() == Some(&file) => 0,
			None => return,
		};
		self.list.scroll_to(ListOffset {
			item_ix,
			offset_in_item: px(0.),
		});
		self.slide.to(px(0.));
		cx.notify();
	}

	/// Goes to the file that is `step` files further.
	fn go_by(&mut self, step: isize, cx: &mut Context<Self>) {
		let file = self.file_in_sight();
		let Some(at) = self.order.iter().position(|other| *other == file) else {
			return;
		};
		let last = self.order.len() - 1;
		self.go_to(self.order[at.saturating_add_signed(step).min(last)], cx);
	}

	/// Goes to a file by its path.
	pub fn show(&mut self, path: &str, cx: &mut Context<Self>) {
		let file = self.changes.files.iter().position(|file| file.path == path);
		if let Some(file) = file {
			self.go_to(file, cx);
		}
	}

	/// The row of the page that is on top, by its file and the number of its line.
	#[cfg(all(test, feature = "sample"))]
	pub fn on_top(&self) -> (usize, Vec<u32>) {
		let top = self.list.logical_scroll_top().item_ix;
		let shown = self.items.iter().skip(top);
		let rows = shown.filter_map(|item| Some((item.file()?, item.rows().next()?)));
		let numbers = rows.take(8).map(|(file, row)| {
			let numbers = self.numbers[file][row];
			(file, numbers.new.or(numbers.old).unwrap_or(0))
		});
		let numbers: Vec<_> = numbers.collect();
		let file = numbers.first().map_or(0, |(file, _)| *file);
		(
			file,
			numbers.into_iter().map(|(_, number)| number).collect(),
		)
	}

	/// Goes to a line of a file, or to its head when the line is folded away.
	pub fn show_line(&mut self, path: &str, number: u32, cx: &mut Context<Self>) {
		let Some(file) = self.changes.files.iter().position(|file| file.path == path) else {
			return;
		};
		let rows = &self.changes.files[file].rows;
		let found = self.items.iter().position(|item| {
			item.file() == Some(file) && item.rows().any(|row| is_asked(&rows[row], number))
		});
		let Some(at) = found else {
			return self.go_to(file, cx);
		};
		self.list.scroll_to(ListOffset {
			// With some lines over it.
			item_ix: at.saturating_sub(3),
			offset_in_item: px(0.),
		});
		self.slide.to(px(0.));
		cx.notify();
	}

	fn toggle_read(&mut self, file: usize, cx: &mut Context<Self>) {
		if let Some(file) = self.changes.files.get(file) {
			self.state.read(cx).send(Command::MarkRead {
				task: self.task,
				path: file.path.clone(),
				read: !file.read,
			});
		}
	}

	fn send(&self, command: ReviewCommand, cx: &Context<Self>) {
		let command = Command::Review(self.task, command);
		self.state.read(cx).send(command);
	}

	fn row(&self, (file, row): Place) -> Option<&Row> {
		self.changes.files.get(file)?.rows.get(row)
	}

	/// The lines of a file that were picked. In two columns, those of the one it started in.
	fn picked_rows(&self) -> Option<(usize, Vec<usize>)> {
		let picked = self.picked?;
		let was_removed = |row: usize| matches!(self.row((picked.file, row)), Some(Row::Line(line)) if line.change == LineChange::Removed);
		let removed = was_removed(picked.from);
		let (first, last) = (picked.from.min(picked.to), picked.from.max(picked.to));
		let rows = (first..=last).filter(|row| !self.is_split() || was_removed(*row) == removed);
		Some((picked.file, rows.collect()))
	}

	fn pick(&mut self, (file, row): Place, dragging: bool, cx: &mut Context<Self>) {
		self.pointed = Some((file, row));
		self.picked = Some(Picked {
			file,
			from: row,
			to: row,
			dragging,
		});
		cx.notify();
	}

	/// Takes in the lines up to this one, which stop at a fold.
	fn pick_up_to(&mut self, (file, row): Place, cx: &mut Context<Self>) {
		let Some(picked) = self.picked.as_mut().filter(|picked| picked.file == file) else {
			return;
		};
		let rows = &self.changes.files[file].rows;
		let is_line = |row: &usize| matches!(rows.get(*row), Some(Row::Line(_)));
		let to = if row < picked.from {
			(row..picked.from).rev().take_while(is_line).last()
		} else {
			(picked.from..=row).take_while(is_line).last()
		};
		let to = to.unwrap_or(picked.from);
		if picked.to != to {
			picked.to = to;
			cx.notify();
		}
	}

	/// The pointer lets go of the lines it was choosing, which are written on.
	fn let_go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		if let Some(picked) = self.picked.as_mut().filter(|picked| picked.dragging) {
			picked.dragging = false;
			self.comment(window, cx);
		}
	}

	/// The pointer is over a line.
	fn point(&mut self, place: Place, cx: &mut Context<Self>) {
		if self.pointed != Some(place) {
			self.pointed = Some(place);
			cx.notify();
		}
		if self.picked.is_some_and(|picked| picked.dragging) {
			self.pick_up_to(place, cx);
		}
	}

	/// Moves to another line with the keyboard, taking it in with the ones picked or not.
	fn step(&mut self, down: bool, picking: bool, cx: &mut Context<Self>) {
		// Of two columns, the line as it is now.
		let line_at = |index: usize| {
			let item = self.items[index];
			let place = item.file().zip(item.rows().last())?;
			matches!(self.row(place), Some(Row::Line(_))).then_some((index, place))
		};
		let holds = |item: &Item, (file, row): Place| {
			item.file() == Some(file) && item.rows().any(|other| other == row)
		};
		let at = self
			.pointed
			.and_then(|pointed| self.items.iter().position(|item| holds(item, pointed)));
		let next = match at {
			Some(at) if down => (at + 1..self.items.len()).find_map(line_at),
			Some(at) => (0..at).rev().find_map(line_at),
			// The first time, the first line in sight.
			None => {
				let top = self.list.logical_scroll_top().item_ix;
				(top..self.items.len()).find_map(line_at)
			}
		};
		let Some((index, place)) = next else {
			return;
		};
		if picking {
			if self.picked.is_none() {
				self.pick(self.pointed.unwrap_or(place), false, cx);
			}
			self.pick_up_to(place, cx);
		} else {
			self.picked = None;
		}
		self.pointed = Some(place);
		self.list.scroll_to_reveal_item(index);
		cx.notify();
	}

	/// Starts a note on the lines picked or, without them, on the one pointed at.
	fn comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		if self.picked.is_none() {
			let Some(place) = self.pointed else {
				return;
			};
			self.pick(place, false, cx);
		}
		let Some((file, rows)) = self.picked_rows() else {
			return;
		};
		if self
			.writing
			.as_ref()
			.is_some_and(|writing| writing.old.is_some())
		{
			self.keep_writing(window, cx);
		}
		self.picked = None;
		// What was written and not added goes to the lines picked now.
		let text = match self.writing.take() {
			Some(writing) if writing.old.is_none() => writing.field.read(cx).text().to_owned(),
			_ => String::new(),
		};
		if let Some(note) = Note::new(&self.changes.files[file], rows, text) {
			self.write(note, None, window, cx);
		}
	}

	pub(super) fn change(&mut self, note: NoteId, window: &mut Window, cx: &mut Context<Self>) {
		let found = self.review.notes.iter().find(|other| other.id == note);
		if let Some(found) = found.cloned() {
			// What was being written waits as it is.
			self.keep_writing(window, cx);
			self.write(Arc::unwrap_or_clone(found), Some(note), window, cx);
		}
	}

	/// The note that what is written would change, while it is there.
	fn changed(&self, writing: &Writing) -> Option<NoteId> {
		let mut notes = self.review.notes.iter();
		(writing.old).filter(|old| notes.any(|note| note.id == *old))
	}

	fn write(
		&mut self,
		note: Note,
		old: Option<NoteId>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		let field = self.start_writing(note, old, window, cx);
		field.focus_handle(cx).focus(window, cx);
		self.keep_draft(cx);
		self.lay_out(cx);
		let written = self.items.iter().position(|item| match item {
			Item::Draft { .. } => old.is_none(),
			Item::Note { note, .. } => old == Some(*note),
			_ => false,
		});
		if let Some(index) = written {
			self.list.scroll_to_reveal_item(index);
		}
	}

	fn start_writing(
		&mut self,
		note: Note,
		old: Option<NoteId>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Entity<Field> {
		let (first, last) = note.span();
		let placeholder = if first == last {
			text::note_about_line(first, cx)
		} else {
			text::note_about_lines(first, last, cx)
		};
		let field = write::field(placeholder, window, cx);
		field.update(cx, |field, cx| field.set_text(&note.text, window, cx));
		let subscription =
			cx.subscribe_in(&field, window, |this, _, event, window, cx| match event {
				FieldEvent::Sent => this.keep_writing(window, cx),
				FieldEvent::Cancelled => this.stop_writing(window, cx),
				FieldEvent::Changed => this.keep_draft(cx),
				_ => {}
			});
		self.writing = Some(Writing {
			note,
			old,
			field: field.clone(),
			_subscription: subscription,
		});
		field
	}

	fn keep_draft(&self, cx: &mut Context<Self>) {
		if let Some(writing) = &self.writing {
			let mut note = writing.note.clone();
			note.text = writing.field.read(cx).text();
			self.set_draft(note, cx);
		}
	}

	fn set_draft(&self, note: Note, cx: &mut Context<Self>) {
		let task = self.task;
		self.state.update(cx, |state, _| {
			state.set_task_draft(task, TaskDraft::Note(note));
		});
	}

	/// Keeps what is written as a note that waits to be sent.
	pub(super) fn keep_writing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let Some(writing) = &self.writing else {
			return;
		};
		let text = writing.field.read(cx).text().trim().to_owned();
		if text.is_empty() {
			return;
		}
		let command = match self.changed(writing) {
			Some(note) => ReviewCommand::ChangeNote { note, text },
			None => {
				let mut note = writing.note.clone();
				note.text = text;
				ReviewCommand::AddNote(note)
			}
		};
		self.send(command, cx);
		self.stop_writing(window, cx);
	}

	fn stop_writing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		if let Some(Writing { mut note, .. }) = self.writing.take() {
			note.text.clear();
			self.set_draft(note, cx);
		}
		self.focus.focus(window, cx);
		self.lay_out(cx);
	}

	/// How many notes the agent does not have.
	fn to_send(&self) -> usize {
		self.review.notes.iter().filter(|note| !note.sent).count()
	}

	fn send_notes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		if self.to_send() > 0 {
			self.send_from_here(ReviewCommand::SendNotes, window, cx);
		}
	}

	/// What was pressed goes away with this, so the keys go back to the page.
	fn send_from_here(&self, command: ReviewCommand, window: &mut Window, cx: &mut Context<Self>) {
		self.focus.focus(window, cx);
		self.send(command, cx);
	}

	/// What Escape leaves, from the nearest to the farthest. False when there is nothing.
	fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
		if self.search.take().is_some() {
			self.focus.focus(window, cx);
		} else if self.picked.take().is_none() {
			if !self.wide {
				return false;
			}
			cx.emit(ChangesEvent::Smaller);
		}
		cx.notify();
		true
	}

	/// Whether a note, the question or the person is on this line.
	fn is_lit(&self, (file, row): Place, change: &FileChange) -> bool {
		let Row::Line(line) = &change.rows[row] else {
			return false;
		};
		let about = self
			.question
			.as_ref()
			.and_then(|question| question.about.as_ref());
		let asked = about.is_some_and(|about| {
			about.path == change.path && is_asked(&change.rows[row], about.number)
		});
		let written = self.writing.iter().map(|writing| &writing.note);
		let mut notes = self.review.notes.iter().map(|note| &**note).chain(written);
		asked
			|| notes.any(|note| note.path == change.path && note.is_about(line.number, line.change))
			|| self
				.picked_rows()
				.is_some_and(|(picked, rows)| picked == file && rows.contains(&row))
	}

	/// Leaves the page as in the drawing: with this line on top of the keyboard.
	#[cfg(feature = "sample")]
	pub fn point_at(&mut self, path: &str, number: u32, cx: &mut Context<Self>) {
		let file = self.changes.files.iter().position(|file| file.path == path);
		let row = file.and_then(|file| {
			let mut rows = self.changes.files[file].rows.iter();
			rows.position(|row| is_asked(row, number))
		});
		self.pointed = file.zip(row);
		cx.notify();
	}
}

/// The options of a question, which answer it.
pub fn answers(
	task: TaskId,
	question: &Question,
	state: &Entity<AppState>,
	cx: &App,
) -> impl IntoElement + use<> {
	let id = question.id;
	let state = state.clone();
	let options = question.options.iter().enumerate();
	let options: Vec<_> = options
		.map(|(index, option)| {
			let (state, answer) = (state.clone(), option.clone());
			let option = reaching::option(option, question.reaching.as_ref(), cx);
			button(("answer", index), option).on_click(move |_, _, cx| {
				state.read(cx).send(Command::Answer {
					task,
					question: id,
					text: answer.clone(),
				});
			})
		})
		.collect();
	let answers = div().flex().flex_wrap().gap(px(6.)).children(options);
	answers.debug_selector(|| "answers".into())
}
