//! One file, only to read: as it is, only what changed in it, or with the task that wrote each line.

use std::{ops::Range, sync::Arc};

use astreo_engine::{
	Brought, CodeText, Command, Part, TaskId, Written,
	browse::{Author, CodeCommand, CodeFile, CodeOf, FileBlame, FileContent, Mark},
	project::Error,
};
use astreo_ui::{
	ActiveTheme, BarKind, CodeRow, CodeShape, CodeView, CodeViewEvent, Field, FieldEvent,
	HintAlign, HintSide, IconName, TextExt, agent_mark, field_area, float, hint, icon, icon_button,
	menu, menu_item, pill,
};
use gpui::{
	AnyElement, App, Context, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent, Render,
	SharedString, Subscription, Window, div, prelude::*, px,
};

use super::{
	diff::DiffView, picture::PictureView, quiet, send_button, starts::Starts, tree::typed,
};
use crate::{AppState, Changed, look, text::code as text};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FileMode {
	#[default]
	Whole,
	Changed,
	Authors,
}

pub enum FileViewEvent {
	/// The person wants to see the commit that wrote some lines.
	OpenCommit(String),
}

/// What is asked about some lines, under them.
struct Ask {
	/// None when no task is open: asking begins one.
	task: Option<TaskId>,
	/// The file as it was when they were chosen, and which ones they are in it.
	about: (Arc<CodeFile>, Range<usize>),
	field: Entity<Field>,
	_subscription: Subscription,
}

enum Shown {
	Nothing,
	Lines,
	Image(Entity<PictureView>),
	/// Words in the place of what can't be shown.
	Said(SharedString),
}

pub struct FileView {
	of: CodeOf,
	path: String,
	state: Entity<AppState>,
	file: Option<Arc<CodeFile>>,
	shown: Shown,
	mode: FileMode,
	code: Entity<CodeView>,
	diff: Option<Entity<DiffView>>,
	blame: Option<Result<Arc<FileBlame>, Error>>,
	ask: Option<Ask>,
	/// The line to bring to sight once the file is read.
	wanted: Option<u32>,
	_subscriptions: [Subscription; 2],
}

impl EventEmitter<FileViewEvent> for FileView {}

impl Focusable for FileView {
	fn focus_handle(&self, cx: &App) -> FocusHandle {
		match &self.diff {
			Some(diff) if self.mode == FileMode::Changed => diff.focus_handle(cx),
			_ => self.code.focus_handle(cx),
		}
	}
}

impl FileView {
	pub fn new(
		of: CodeOf,
		path: String,
		state: Entity<AppState>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let name = path.clone();
		let code = cx.new(|cx| CodeView::new(CodeShape::File, name, cx));
		let subscriptions = [
			cx.subscribe(&state, move |this, _, event, cx| {
				if *event == Changed::Code(of) {
					this.load(cx);
				} else if *event == Changed::World {
					this.follow_tasks(cx);
				}
			}),
			cx.subscribe_in(&code, window, |this, _, event, window, cx| {
				if let CodeViewEvent::Selected = event {
					this.follow_selection(window, cx);
				}
			}),
		];
		let this = Self {
			of,
			path,
			state,
			file: None,
			shown: Shown::Nothing,
			mode: FileMode::default(),
			code,
			diff: None,
			blame: None,
			ask: None,
			wanted: None,
			_subscriptions: subscriptions,
		};
		this.refresh(cx);
		this
	}

	/// Brings a line to sight, now or when the file comes.
	pub fn go_to(&mut self, line: u32, cx: &mut Context<Self>) {
		self.wanted = Some(line);
		self.reveal_wanted(cx);
	}

	fn reveal_wanted(&mut self, cx: &mut Context<Self>) {
		if !matches!(self.shown, Shown::Lines) {
			return;
		}
		if let Some(line) = self.wanted.take() {
			// With some lines over it.
			let row = line.saturating_sub(4) as usize;
			self.code.update(cx, |code, cx| code.reveal(row, cx));
		}
	}

	pub fn path(&self) -> &str {
		&self.path
	}

	#[cfg(feature = "sample")]
	pub fn has_lines(&self) -> bool {
		matches!(self.shown, Shown::Lines)
	}

	#[cfg(feature = "sample")]
	pub fn code(&self) -> &Entity<CodeView> {
		&self.code
	}

	fn tell(&self, command: CodeCommand, cx: &App) {
		self.state.read(cx).send(Command::Code(self.of, command));
	}

	/// Asks for the file again, which may be other by now.
	pub fn refresh(&self, cx: &App) {
		let path = self.path.clone();
		self.tell(CodeCommand::File { path }, cx);
		if self.mode == FileMode::Authors {
			self.ask_authors(cx);
		}
	}

	fn ask_authors(&self, cx: &App) {
		let path = self.path.clone();
		self.tell(CodeCommand::Blame { path }, cx);
	}

	fn load(&mut self, cx: &mut Context<Self>) {
		let Some(known) = self.state.read(cx).code(self.of) else {
			return;
		};
		let file = known.file.clone().filter(|file| file.path == self.path);
		let blame = known.blame.clone().filter(|(path, _)| *path == self.path);
		if let Some(file) = file
			&& !self
				.file
				.as_ref()
				.is_some_and(|old| Arc::ptr_eq(old, &file))
		{
			self.set_file(file, cx);
		}
		if let Some((_, blame)) = blame
			&& self.blame.as_ref() != Some(&blame)
		{
			self.blame = Some(blame);
			self.show_authors(cx);
			cx.notify();
		}
	}

	fn set_file(&mut self, file: Arc<CodeFile>, cx: &mut Context<Self>) {
		let old = self.file.replace(file.clone());
		let count = file.lines().len();
		let is_empty = count == 0 || (count == 1 && file.lines()[0].text.is_empty());
		self.shown = match &file.content {
			Ok(FileContent::Image(bytes)) => {
				let same = old.is_some_and(|old| old.content == file.content);
				match std::mem::replace(&mut self.shown, Shown::Nothing) {
					Shown::Image(picture) if same => Shown::Image(picture),
					_ => Shown::Image(cx.new(|cx| PictureView::new(bytes.clone(), cx))),
				}
			}
			Ok(FileContent::Text { .. }) if !is_empty => Shown::Lines,
			Ok(content) => Shown::Said(text::instead(content, cx).into()),
			Err(error) => Shown::Said(text::say(error, cx).into()),
		};
		let lines = file.clone();
		self.code.update(cx, |code, cx| {
			code.set_rows(count, move |row| line(&lines, row), cx);
		});
		self.keep_asking(cx);
		match &self.diff {
			_ if file.rows.is_empty() => self.diff = None,
			Some(diff) => diff.update(cx, |diff, cx| diff.set_file(file, cx)),
			None => self.diff = Some(cx.new(|cx| DiffView::new(file, cx))),
		}
		if !self.modes(cx).contains(&self.mode) {
			self.set_mode(FileMode::Whole, cx);
		}
		self.reveal_wanted(cx);
		cx.notify();
	}
}

/// How it is read.
impl FileView {
	/// The ways there are to read this file.
	pub fn modes(&self, cx: &App) -> Vec<FileMode> {
		let files = self.state.read(cx).code(self.of);
		let has_git = files
			.and_then(|code| code.read_files())
			.is_some_and(|files| files.git);
		let mut modes = vec![FileMode::Whole];
		if self.diff.is_some() {
			modes.push(FileMode::Changed);
		}
		if has_git && matches!(self.shown, Shown::Lines) {
			modes.push(FileMode::Authors);
		}
		modes
	}

	pub fn set_mode(&mut self, mode: FileMode, cx: &mut Context<Self>) {
		if self.mode == mode {
			return;
		}
		self.mode = mode;
		if mode == FileMode::Authors {
			self.ask_authors(cx);
			self.show_authors(cx);
		} else {
			self.code.update(cx, |code, cx| code.clear_aside(cx));
		}
		cx.notify();
	}

	/// The buttons to choose between them.
	pub fn tools(this: &Entity<Self>, cx: &App) -> Vec<AnyElement> {
		let view = this.read(cx);
		let modes = view.modes(cx);
		if modes.len() == 1 {
			return Vec::new();
		}
		let button = |mode: FileMode| {
			let (glyph, name, align) = match mode {
				FileMode::Whole => (IconName::Code, text::whole(cx), HintAlign::Center),
				FileMode::Changed => (IconName::Diff, text::changed(cx), HintAlign::Right),
				FileMode::Authors => (IconName::Person, text::authors(cx), HintAlign::Right),
			};
			let this = this.clone();
			icon_button(("file-mode", mode as usize), glyph, name)
				.size(28., 15.)
				.radius(6.)
				.selected(mode == view.mode)
				.hint(HintSide::Below, align)
				.on_click(move |_, _, cx| this.update(cx, |this, cx| this.set_mode(mode, cx)))
				.into_any_element()
		};
		modes.into_iter().map(button).collect()
	}

	/// Names who wrote each block of lines, beside them.
	fn show_authors(&mut self, cx: &mut Context<Self>) {
		let Some(Ok(blame)) = self.blame.clone() else {
			return;
		};
		if self.mode != FileMode::Authors {
			return;
		}
		// Where each block starts, and the end of the last one.
		let mut starts = vec![0];
		let lines = &blame.lines;
		starts.extend((1..lines.len()).filter(|line| lines[*line] != lines[*line - 1]));
		let starts: Arc<[usize]> = starts.into();
		let block = move |row: usize| -> Range<usize> {
			let after = starts.partition_point(|start| *start <= row);
			starts[after - 1]..starts.get(after).copied().unwrap_or(usize::MAX)
		};
		let count = self.file.as_ref().map_or(0, |file| file.lines().len());
		let block = move |row: usize| {
			let block = block(row);
			block.start..block.end.min(count).max(row + 1)
		};
		let this = cx.entity();
		let can_open = matches!(self.of, CodeOf::Project(_));
		let make = move |block: Range<usize>, _: &mut Window, cx: &mut App| {
			let part = blame.lines.get(block.start).copied().flatten();
			let part = part.and_then(|part| blame.parts.get(part as usize));
			let id = ("written", block.start);
			let Some(part) = part else {
				return written(&Author::default(), cx).into_any_element();
			};
			let (this, commit) = (this.clone(), part.commit.clone());
			let now = this.read(cx).state.read(cx).now;
			let about = format!(
				"{} · {}",
				part.summary,
				text::since_when(part.when, now, cx)
			);
			let name = written(&part.by, cx).id(id).when(can_open, |name| {
				let ink = cx.theme().text_1;
				name.role(gpui::Role::Button)
					.aria_label(SharedString::from(part.summary.clone()))
					.hover(move |style| style.text_color(ink))
					.on_click(move |_, _, cx| {
						let commit = commit.clone();
						this.update(cx, |_, cx| cx.emit(FileViewEvent::OpenCommit(commit)));
					})
			});
			hint(("commit", block.start), about)
				.align(HintAlign::Left)
				.child(name)
				.into_any_element()
		};
		self.code
			.update(cx, |code, cx| code.set_aside(190., block, make, cx));
	}
}

/// Who wrote some lines: the task, or else the person or the agent.
fn written(by: &Author, cx: &App) -> gpui::Div {
	let theme = cx.theme();
	let name: SharedString = match by {
		Author {
			task: Some((_, title)),
			..
		} => title.clone().into(),
		_ if by.is_person => text::you(cx).into(),
		_ if by.name.is_empty() => text::not_committed(cx).into(),
		_ => by.name.clone().into(),
	};
	let mark = match by.agent {
		Some(agent) => Some(agent_mark(look::mark(agent), 13., false, cx).into_any_element()),
		None if by.name.is_empty() => None,
		None => Some(
			icon(IconName::Person)
				.size(13.)
				.color(theme.text_3)
				.into_any_element(),
		),
	};
	div()
		.flex()
		.items_center()
		.gap(px(7.))
		.h(CodeShape::File.line_height())
		.w(px(190.))
		.pl(px(14.))
		.sans()
		.type_size(12., 16.)
		.text_color(theme.text_3)
		.children(mark)
		.child(div().min_w_0().truncate().child(name))
}

/// What is asked about some lines.
impl FileView {
	/// The tasks that can be asked, with the one whose branch this is first.
	fn can_ask(&self, cx: &App) -> Vec<(TaskId, String)> {
		let state = self.state.read(cx);
		let world = &state.world;
		match self.of {
			CodeOf::Task(id) => world.task(id).map(|task| vec![(id, task.title.clone())]),
			CodeOf::Project(id) => world.project(id).map(|project| {
				let files = state.code(self.of).and_then(|code| code.read_files());
				let branch = files.and_then(|files| files.branch.clone());
				let tasks = project.tasks.iter();
				let mut tasks: Vec<_> = tasks
					.map(|task| (branch.is_none() || task.branch != branch, task))
					.collect();
				tasks.sort_by_key(|(other, _)| *other);
				let tasks = tasks.into_iter();
				tasks
					.map(|(_, task)| (task.id, task.title.clone()))
					.collect()
			}),
		}
		.unwrap_or_default()
	}

	/// The task that wrote a line, while its authors are in sight.
	fn wrote(&self, line: usize) -> Option<TaskId> {
		let Some(Ok(blame)) = &self.blame else {
			return None;
		};
		let part = blame.lines.get(line).copied().flatten()?;
		let part = blame.parts.get(part as usize)?;
		let (task, _) = part.by.task.as_ref()?;
		(self.mode == FileMode::Authors).then_some(*task)
	}

	/// The task that is begun about some lines, when there is none to ask.
	fn starts(&self, cx: &App) -> Option<Starts> {
		let state = self.state.read(cx);
		let files = state.code(self.of).and_then(|code| code.read_files());
		let branch = files.and_then(|files| files.branch.clone());
		Starts::find(state, self.of, branch)
	}

	/// Whole lines are chosen to talk about them, and a few letters to copy them.
	fn follow_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let rows = self.chosen_lines(cx);
		let (Some(rows), Some(file)) = (rows, self.file.clone()) else {
			// Without lines it may be half written, and what is asked waits for them.
			let waits = !matches!(self.shown, Shown::Lines) && self.is_asking(cx);
			if !waits {
				self.close_ask(cx);
			}
			return;
		};
		let about = (file, rows.clone());
		if let Some(ask) = &mut self.ask {
			ask.about = about;
		} else {
			let tasks = self.can_ask(cx);
			// With who wrote them in sight, that task is asked if it can be.
			let wrote = self.wrote(rows.start);
			let task = (tasks.iter().find(|(id, _)| Some(*id) == wrote))
				.or(tasks.first())
				.map(|(id, _)| *id);
			if task.is_none() && self.starts(cx).is_none() {
				return;
			}
			let field = cx.new(|cx| {
				Field::new(window, cx)
					.label(text::ask_lines(cx))
					.placeholder(text::ask_lines(cx))
					.type_size(14., 20.)
					.rows(1, 6)
					.enter_sends()
			});
			let heard = cx.subscribe_in(&field, window, |this, _, event, window, cx| match event {
				FieldEvent::Sent => this.send(window, cx),
				FieldEvent::Cancelled => {
					this.code.update(cx, |code, cx| {
						window.focus(&code.focus_handle(cx), cx);
						code.clear_selection(cx);
					});
				}
				_ => {}
			});
			self.ask = Some(Ask {
				task,
				about,
				field,
				_subscription: heard,
			});
		}
		let this = cx.weak_entity();
		self.code.update(cx, |code, cx| {
			let make = move |_: &mut Window, cx: &mut App| {
				let made = this.update(cx, |this, cx| this.ask_box(cx));
				made.unwrap_or_else(|_| div().into_any_element())
			};
			code.set_under(Some(rows.end - 1), make, cx);
		});
	}

	fn chosen_lines(&self, cx: &App) -> Option<Range<usize>> {
		let code = self.code.read(cx);
		let rows = code.selected_rows()?;
		// What is in many lines is not put together only to see how long it is.
		if rows.len() > 1 {
			return Some(rows);
		}
		let line = &self.file.as_ref()?.lines().get(rows.start)?.text;
		(!line.is_empty() && code.selected_text().len() >= line.len()).then_some(rows)
	}

	fn is_asking(&self, cx: &App) -> bool {
		let ask = self.ask.as_ref();
		ask.is_some_and(|ask| !ask.field.read(cx).is_empty())
	}

	/// What the person is asking goes with its lines when the file changes under it.
	fn keep_asking(&mut self, cx: &mut Context<Self>) {
		let (Some(ask), Some(file)) = (&self.ask, &self.file) else {
			return;
		};
		if self.is_asking(cx) && matches!(self.shown, Shown::Lines) {
			let (before, rows) = &ask.about;
			let rows = same_lines(before.lines(), rows, file.lines());
			self.code.update(cx, |code, cx| code.select_rows(rows, cx));
		}
	}

	/// One that was closed can't be asked.
	fn follow_tasks(&mut self, cx: &mut Context<Self>) {
		let tasks = self.can_ask(cx);
		if let Some(ask) = &mut self.ask
			&& !tasks.iter().any(|(id, _)| Some(*id) == ask.task)
		{
			ask.task = tasks.first().map(|(id, _)| *id);
			cx.notify();
		}
	}

	fn close_ask(&mut self, cx: &mut Context<Self>) {
		if self.ask.take().is_some() {
			self.code.update(cx, |code, cx| code.clear_under(cx));
			cx.notify();
		}
	}

	/// Writes in the box under the chosen lines, if it is open.
	#[cfg(feature = "sample")]
	pub fn write(&self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
		if let Some(ask) = &self.ask {
			ask.field
				.update(cx, |field, cx| field.set_text(text, window, cx));
		}
	}

	fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let (Some(ask), Some(rows)) = (&self.ask, self.chosen_lines(cx)) else {
			return;
		};
		let asked = ask.field.read(cx).text();
		if asked.trim().is_empty() {
			return;
		}
		let lines = Brought::Lines {
			path: self.path.clone(),
			first: rows.start as u32 + 1,
			last: rows.end as u32,
		};
		let text = Written::new([
			Part::Brought(lines),
			Part::Text(format!("\n{}", asked.trim())),
		]);
		let command = match ask.task {
			Some(task) => Command::Say { task, text },
			None => match self.starts(cx) {
				Some(starts) => starts.command(text),
				None => return,
			},
		};
		self.state.read(cx).send(command);
		self.code.update(cx, |code, cx| {
			window.focus(&code.focus_handle(cx), cx);
			code.clear_selection(cx);
		});
	}

	/// What is typed with some lines chosen is about them.
	fn typed(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
		let (Some(ask), Some(typed)) = (&self.ask, typed(event)) else {
			return;
		};
		if self.code.focus_handle(cx).is_focused(window) {
			cx.stop_propagation();
			ask.field.update(cx, |field, cx| {
				field.insert_text(typed, window, cx);
				window.focus(&field.focus_handle(cx), cx);
			});
		}
	}

	fn ask_box(&mut self, cx: &mut Context<Self>) -> AnyElement {
		let Some(ask) = &self.ask else {
			return div().into_any_element();
		};
		let theme = cx.theme();
		let tasks = self.can_ask(cx);
		let chosen = ask.task;
		let title = tasks.iter().find(|(id, _)| Some(*id) == chosen);
		let title = title.map_or_else(String::new, |(_, title)| title.clone());
		let world = self.state.read(cx).world.clone();
		let mark = |task: TaskId| {
			let agent = world.task(task).map(|task| task.agent);
			agent.map(|agent| agent_mark(look::mark(agent), 13., false, cx).into_any_element())
		};
		// In its own panel there is no other task to ask.
		let whom = chosen.filter(|_| matches!(self.of, CodeOf::Project(_)));
		let whom = whom.map(|chosen| {
			let trigger = pill("whom", title, mark(chosen), cx).ml(px(-4.));
			let items = tasks.into_iter().map(|(id, title)| {
				let this = cx.weak_entity();
				let item = menu_item(title, move |_, cx| {
					_ = this.update(cx, |this, cx| {
						if let Some(ask) = &mut this.ask {
							ask.task = Some(id);
							cx.notify();
						}
					});
				});
				let item = item.chosen(id == chosen);
				match mark(id) {
					Some(mark) => item.start(mark),
					None => item,
				}
			});
			menu("ask-whom", text::which_task(cx), trigger).items(items)
		});
		let field = ask.field.clone();
		let send = send_button("send-lines", cx)
			.background(theme.accent_fill)
			.over(theme.accent_fill.opacity(0.9))
			.color(gpui::white())
			.on_click(cx.listener(|this, _, window, cx| this.send(window, cx)));
		let (_, code) = match self.of {
			CodeOf::Project(_) => (0., 66.),
			// The panel is narrow.
			CodeOf::Task(_) => (0., 16.),
		};
		div()
			.pt(px(8.))
			.pr(px(16.))
			.pb(px(10.))
			.pl(px(code))
			.child(
				float(cx)
					.occlude()
					.max_w(px(520.))
					.pt(px(11.))
					.pr(px(9.))
					.pb(px(9.))
					.pl(px(14.))
					.rounded(px(14.))
					.sans()
					.child(field_area(&field, cx).py(px(1.)).child(field))
					.child(
						div()
							.flex()
							.items_center()
							.mt(px(9.))
							.children(whom)
							.child(div().ml_auto().child(send)),
					),
			)
			.into_any_element()
	}
}

/// Where some lines are in the file as it is now: the nearest that say the same, or else what is in
/// their place.
fn same_lines(before: &[CodeText], rows: &Range<usize>, now: &[CodeText]) -> Range<usize> {
	let before = &before[rows.clone()];
	let says_the_same = |lines: &[CodeText]| {
		let mut both = lines.iter().zip(before);
		both.all(|(line, before)| line.text == before.text)
	};
	let places = now.windows(rows.len()).enumerate();
	let same = places.filter(|(_, lines)| says_the_same(lines));
	if let Some((at, _)) = same.min_by_key(|(at, _)| at.abs_diff(rows.start)) {
		return at..at + rows.len();
	}
	let end = rows.end.min(now.len());
	let start = end.saturating_sub(rows.len());
	// An empty line can't be chosen alone.
	let mut over = (0..=start).rev();
	let start = over.find(|row| !now[*row].text.is_empty()).unwrap_or(start);
	start..end
}

fn line(file: &CodeFile, row: usize) -> CodeRow {
	let Some(code) = file.lines().get(row) else {
		return CodeRow::default();
	};
	let number = row as u32 + 1;
	let bar = file.bars.binary_search_by_key(&number, |(line, _)| *line);
	let (text, tokens) = look::code(code);
	CodeRow {
		number: Some(number),
		text,
		tokens,
		bar: bar.ok().map(|at| match file.bars[at].1 {
			Mark::New => BarKind::New,
			Mark::Changed => BarKind::Changed,
		}),
		..CodeRow::default()
	}
}

impl Render for FileView {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let shown = match (&self.shown, &self.diff) {
			(_, Some(diff)) if self.mode == FileMode::Changed => diff.clone().into_any_element(),
			(Shown::Nothing, _) => div().into_any_element(),
			(Shown::Lines, _) => self.code.clone().into_any_element(),
			(Shown::Said(said), _) => quiet(said.clone(), cx).into_any_element(),
			(Shown::Image(picture), _) => picture.clone().into_any_element(),
		};
		div()
			.size_full()
			.on_key_down(cx.listener(Self::typed))
			.child(shown)
	}
}

#[cfg(test)]
mod tests {
	use std::time::SystemTime;

	use astreo_engine::{Engine, ProjectId, Update, sample};
	use gpui::{TestAppContext, VisualTestContext};

	use super::*;

	fn lines(text: &str) -> Vec<CodeText> {
		let line = |text: &str| CodeText {
			text: text.into(),
			..CodeText::default()
		};
		text.split(' ').map(line).collect()
	}

	#[test]
	fn some_lines_are_found_again_when_the_file_changes() {
		let before = lines("a b c d b c");
		let now = |rows: Range<usize>, text: &str| same_lines(&before, &rows, &lines(text));
		assert_eq!(now(1..3, "new a b c d b c"), 2..4);
		assert_eq!(now(4..6, "new a b c d b c"), 5..7);
		// Somebody wrote over them.
		assert_eq!(now(1..3, "a x y d e f"), 1..3);
		assert_eq!(now(4..6, "a x y"), 1..3);
		assert_eq!(now(3..4, "a x  "), 1..4);
		assert_eq!(now(0..6, "a"), 0..1);
	}

	#[gpui::test]
	fn what_is_being_asked_stays_when_the_file_changes(cx: &mut TestAppContext) {
		cx.update(crate::prepare);
		let data = sample::data(SystemTime::now());
		let world = Arc::new(data.world.clone());
		// What the engine says of a file that is not there is not heard.
		let (engine, _updates) = Engine::start(data);
		let state = cx.new(|cx| AppState::new(engine, cx));
		state.update(cx, |state, cx| state.apply(Update::World(world), cx));
		let of_window = state.clone();
		let (view, cx) = cx.add_window_view(|window, cx| {
			let of = CodeOf::Project(ProjectId(1));
			FileView::new(of, "a.txt".into(), of_window, window, cx)
		});
		let change = |text: &str, cx: &mut VisualTestContext| {
			let file = CodeFile {
				path: "a.txt".into(),
				content: Ok(FileContent::Text {
					lines: match text {
						"" => Arc::default(),
						_ => lines(text).into(),
					},
					encoding: Default::default(),
				}),
				rows: Vec::new(),
				bars: Vec::new(),
			};
			view.update(cx, |view, cx| view.set_file(Arc::new(file), cx));
			cx.run_until_parked();
			view.read_with(cx, |view, cx| {
				let ask = view.ask.as_ref().map(|ask| ask.field.read(cx).text());
				(ask, view.chosen_lines(cx))
			})
		};
		change("one two three four", cx);
		view.update(cx, |view, cx| {
			view.code.update(cx, |code, cx| code.select_rows(1..3, cx));
		});
		cx.run_until_parked();
		view.update_in(cx, |view, window, cx| {
			let field = view.ask.as_ref().expect("it asks").field.clone();
			field.update(cx, |field, cx| field.set_text("why?", window, cx));
		});
		let asked = Some(String::from("why?"));
		// While it is written there may be nothing in it.
		assert_eq!(change("", cx), (asked.clone(), None));
		assert_eq!(change("zero one two three four", cx), (asked, Some(2..4)));
	}
}
