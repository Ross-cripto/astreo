//! One commit: what it is, the files it changed and what changed in the one in sight.

use std::sync::Arc;

use astreo_engine::{
	BoardCommand, Command, TaskId, Written,
	browse::{CodeCommand, CodeFile, CodeOf, FileContent, Signed},
	project::{Error, FileStat},
};
use astreo_ui::{
	ActiveTheme, Field, FieldEvent, HintAlign, HintSide, IconName, TextExt, counts, field_area,
	icon_button,
};
use gpui::{
	AnyElement, App, Context, Entity, FocusHandle, Focusable, Render, Role, ScrollHandle,
	SharedString, Subscription, Window, div, prelude::*, px,
};

use super::{
	diff::DiffView,
	history::{author, author_mark},
	picture::PictureView,
	quiet, send_button,
	starts::Starts,
};
use crate::{AppState, Changed, Screen, text::code as text};

/// A commit can touch a whole project. These are as many as anyone goes through by hand.
const MOST_FILES: usize = 200;
/// What the box at the bottom covers, for the last lines to be read over it.
const BOX: f32 = 78.;

enum Shown {
	Nothing,
	Lines,
	Image(Entity<PictureView>),
	Said(SharedString),
}

pub struct CommitView {
	of: CodeOf,
	state: Entity<AppState>,
	/// The one that was asked for.
	asked: Option<String>,
	/// The one in sight, which is the one before until what was asked for arrives.
	signed: Option<Arc<Signed>>,
	failed: Option<Error>,
	path: Option<String>,
	file: Option<Arc<CodeFile>>,
	shown: Shown,
	diff: Option<Entity<DiffView>>,
	in_two: bool,
	files: ScrollHandle,
	field: Entity<Field>,
	focus: FocusHandle,
	_subscriptions: [Subscription; 2],
}

impl Focusable for CommitView {
	fn focus_handle(&self, cx: &App) -> FocusHandle {
		match &self.diff {
			Some(diff) => diff.focus_handle(cx),
			None => self.focus.clone(),
		}
	}
}

impl CommitView {
	pub fn new(
		of: CodeOf,
		state: Entity<AppState>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let field = cx.new(|cx| {
			Field::new(window, cx)
				.label(text::ask_commit(cx))
				.placeholder(text::ask_commit(cx))
				.type_size(14., 20.)
		});
		let subscriptions = [
			cx.subscribe(&state, move |this, _, event, cx| match event {
				Changed::Code(changed) if *changed == of => this.load(cx),
				// Which tasks and agents there are says whether the box is there.
				Changed::World | Changed::Start => {
					this.arrange(cx);
					cx.notify();
				}
				Changed::Time => cx.notify(),
				_ => {}
			}),
			cx.subscribe_in(&field, window, |this, _, event, window, cx| match event {
				FieldEvent::Sent => this.send(window, cx),
				FieldEvent::Cancelled => window.focus(&this.focus_handle(cx), cx),
				_ => {}
			}),
		];
		Self {
			of,
			state,
			asked: None,
			signed: None,
			failed: None,
			path: None,
			file: None,
			shown: Shown::Nothing,
			diff: None,
			in_two: false,
			files: ScrollHandle::new(),
			field,
			focus: cx.focus_handle(),
			_subscriptions: subscriptions,
		}
	}

	/// What the commit in sight is called.
	#[cfg(all(test, feature = "sample"))]
	pub fn title(&self) -> Option<String> {
		Some(self.signed.as_ref()?.commit.summary.clone())
	}

	fn tell(&self, command: CodeCommand, cx: &App) {
		self.state.read(cx).send(Command::Code(self.of, command));
	}

	pub fn show(&mut self, commit: &str, cx: &mut Context<Self>) {
		if self.asked.as_deref() == Some(commit) {
			return;
		}
		self.asked = Some(commit.to_owned());
		let commit = commit.to_owned();
		self.tell(CodeCommand::Commit { commit }, cx);
	}

	fn load(&mut self, cx: &mut Context<Self>) {
		let Some(asked) = self.asked.clone() else {
			return;
		};
		let Some(known) = self.state.read(cx).code(self.of) else {
			return;
		};
		let found = known.commit.clone().filter(|(commit, _)| *commit == asked);
		let file = known.commit_file.clone();
		match found {
			Some((_, Ok(signed))) => {
				let same = self.signed.as_ref();
				if !same.is_some_and(|old| Arc::ptr_eq(old, &signed)) {
					self.set_commit(signed, cx);
				}
			}
			Some((_, Err(error))) => {
				(self.failed, self.signed) = (Some(error), None);
				cx.notify();
			}
			None => {}
		}
		if let Some((_, file)) = file.filter(|(commit, _)| *commit == asked)
			&& self.path.as_ref() == Some(&file.path)
			&& !self
				.file
				.as_ref()
				.is_some_and(|old| Arc::ptr_eq(old, &file))
		{
			self.set_file(file, cx);
		}
	}

	fn set_commit(&mut self, signed: Arc<Signed>, cx: &mut Context<Self>) {
		let first = signed.commit.files.first().map(|file| file.path.clone());
		let other = self.signed.as_ref().map(|old| &old.commit.id) != Some(&signed.commit.id);
		(self.signed, self.failed) = (Some(signed), None);
		if other {
			self.files.set_offset(gpui::Point::default());
			match first {
				Some(path) => self.open(path, cx),
				None => {
					(self.path, self.file, self.diff) = (None, None, None);
					self.shown = Shown::Said(text::no_files_in_commit(cx).into());
				}
			}
		}
		cx.notify();
	}

	fn open(&mut self, path: String, cx: &mut Context<Self>) {
		self.path = Some(path.clone());
		if let Some(commit) = self.asked.clone() {
			self.tell(CodeCommand::CommitFile { commit, path }, cx);
		}
		cx.notify();
	}

	fn set_file(&mut self, file: Arc<CodeFile>, cx: &mut Context<Self>) {
		self.file = Some(file.clone());
		self.shown = match &file.content {
			_ if !file.rows.is_empty() => Shown::Lines,
			Ok(FileContent::Image(bytes)) => {
				Shown::Image(cx.new(|cx| PictureView::new(bytes.clone(), cx)))
			}
			Ok(FileContent::Text { .. }) => Shown::Said(text::no_lines(cx).into()),
			Ok(content) => Shown::Said(text::instead(content, cx).into()),
			Err(error) => Shown::Said(text::say(error, cx).into()),
		};
		if file.rows.is_empty() {
			self.diff = None;
		} else if let Some(diff) = &self.diff {
			// Two commits can have the same file, and each starts from its first line.
			diff.update(cx, |diff, cx| {
				diff.set_file(file, cx);
				diff.reset(cx);
			});
		} else {
			self.diff = Some(cx.new(|cx| DiffView::new(file, cx)));
		}
		self.arrange(cx);
		cx.notify();
	}

	fn arrange(&self, cx: &mut Context<Self>) {
		let below = if self.asks(cx) { BOX } else { 0. };
		if let Some(diff) = &self.diff {
			let in_two = self.in_two;
			diff.update(cx, |diff, cx| {
				diff.set_in_two(in_two, cx);
				diff.set_below(below, cx);
			});
		}
	}

	/// The task that made it, while it is open.
	fn task(&self, cx: &App) -> Option<TaskId> {
		let (task, _) = self.signed.as_ref()?.by.task.as_ref()?;
		let world = &self.state.read(cx).world;
		world.task(*task).map(|task| task.id)
	}

	/// The task that is begun about it, when it has none that is open.
	fn starts(&self, cx: &App) -> Option<Starts> {
		let state = self.state.read(cx);
		// The branch whose history it was found in has it.
		let history = state.code(self.of).and_then(|code| code.history.as_ref());
		let branch = history.and_then(|history| history.as_ref().ok()?.branch.clone());
		Starts::find(state, self.of, branch)
	}

	/// There is someone to ask about the commit in sight.
	fn asks(&self, cx: &App) -> bool {
		self.task(cx).is_some() || self.starts(cx).is_some()
	}

	fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let Some(signed) = &self.signed else {
			return;
		};
		let asked = self.field.read(cx).text();
		if asked.trim().is_empty() {
			return;
		}
		let commit = &signed.commit;
		let short = commit.id.get(..10).unwrap_or(&commit.id);
		let about = format!("`{short}` {}", commit.summary);
		let command = match (self.task(cx), self.starts(cx)) {
			(Some(task), _) => Command::Say {
				task,
				text: format!("{about}\n\n{}", asked.trim()).into(),
			},
			// A new task takes its name from how it begins: what is asked.
			(None, Some(starts)) => {
				starts.command(Written::from(format!("{}\n\n{about}", asked.trim())))
			}
			(None, None) => return,
		};
		self.state.read(cx).send(command);
		self.field.update(cx, |field, cx| field.clear(window, cx));
	}

	fn head(&self, signed: &Signed, cx: &mut Context<Self>) -> impl IntoElement + use<> {
		let theme = cx.theme();
		let now = self.state.read(cx).now;
		let by = author(&signed.by, cx);
		let who = match signed.by.task.as_ref().map(|(task, _)| *task) {
			Some(task) => {
				let ink = theme.text_1;
				let open = cx.listener(move |this: &mut Self, _, _, cx| {
					let is_open = this.task(cx) == Some(task);
					this.state.update(cx, |state, cx| {
						if is_open {
							state.open(Screen::Task(task), cx);
						} else {
							// As the list of the tasks of the project does with a closed one.
							state.send(Command::Board(BoardCommand::Reopen(task)));
						}
					});
				});
				div()
					.id("task")
					.role(Role::Link)
					.aria_label(by.clone())
					.tab_index(0)
					.hover(move |style| style.text_color(ink))
					.focus_visible(move |style| style.text_color(ink))
					.on_click(open)
					.child(by)
					.into_any_element()
			}
			None => by.into_any_element(),
		};
		div()
			.flex_none()
			.pt(px(16.))
			.px(px(16.))
			.pb(px(14.))
			.child(
				div()
					.id("title")
					.role(Role::Heading)
					.type_size(16., 22.)
					.weight(600.)
					.line_clamp(3)
					.child(SharedString::from(signed.commit.summary.clone())),
			)
			.child(
				div()
					.flex()
					.items_center()
					.gap(px(7.))
					.mt(px(6.))
					.text_color(theme.text_3)
					.child(author_mark(&signed.by, 15., cx))
					.child(
						div()
							.min_w_0()
							.truncate()
							.text_color(theme.text_2)
							.child(who),
					)
					.child(
						div()
							.flex_none()
							.child(text::since_when(signed.commit.when, now, cx)),
					),
			)
	}

	fn file(&self, at: usize, file: &FileStat, cx: &mut Context<Self>) -> AnyElement {
		let theme = cx.theme();
		let is_open = self.path.as_ref() == Some(&file.path);
		let name = file
			.path
			.rsplit('/')
			.next()
			.unwrap_or(&file.path)
			.to_owned();
		let path = file.path.clone();
		// A file that is not text, or that was only moved, has no lines to count.
		let (added, removed) = (file.added.unwrap_or(0), file.removed.unwrap_or(0));
		let counted = added + removed > 0;
		div()
			.id(("file", at))
			.role(Role::Tab)
			.aria_label(SharedString::from(file.path.clone()))
			.aria_selected(is_open)
			.tab_index(0)
			.flex_none()
			.flex()
			.items_center()
			.gap(px(7.))
			.h(px(26.))
			.px(px(9.))
			.rounded(px(6.))
			.map(|tab| {
				if is_open {
					tab.bg(theme.fill_3).text_color(theme.text_1)
				} else {
					let over = theme.fill_1;
					tab.text_color(theme.text_2)
						.hover(move |style| style.bg(over))
						.focus_visible(move |style| style.bg(over))
				}
			})
			.child(div().max_w(px(240.)).truncate().child(name))
			.when(counted, |tab| {
				tab.child(counts(added as usize, removed as usize, cx))
			})
			.on_click(cx.listener(move |this, _, _, cx| {
				this.files.scroll_to_item(at);
				this.open(path.clone(), cx);
			}))
			.into_any_element()
	}

	fn files(&self, signed: &Signed, cx: &mut Context<Self>) -> impl IntoElement + use<> {
		let theme = cx.theme();
		let files = &signed.commit.files;
		let shown = files.iter().take(MOST_FILES).enumerate();
		let tabs: Vec<_> = shown.map(|(at, file)| self.file(at, file, cx)).collect();
		let rest = files.len().saturating_sub(MOST_FILES);
		let (glyph, name) = if self.in_two {
			(IconName::Columns, text::one_column(cx))
		} else {
			(IconName::SingleColumn, text::two_columns(cx))
		};
		div()
			.flex_none()
			.flex()
			.items_center()
			.gap(px(2.))
			.h(px(38.))
			.px(px(8.))
			.border_t_1()
			.border_b_1()
			.border_color(theme.line_1)
			.child(
				div()
					.id("files")
					.role(Role::TabList)
					.flex_1()
					.min_w_0()
					.flex()
					.gap(px(2.))
					.overflow_x_scroll()
					.track_scroll(&self.files)
					.children(tabs)
					.when(rest > 0, |tabs| {
						tabs.child(
							div()
								.flex_none()
								.px(px(9.))
								.type_size(12., 26.)
								.text_color(theme.text_3)
								.child(text::more_files(rest, cx)),
						)
					}),
			)
			.when(self.diff.is_some(), |bar| {
				bar.child(
					icon_button("columns", glyph, name)
						.size(26., 14.)
						.radius(6.)
						.hint(HintSide::Below, HintAlign::Right)
						.on_click(cx.listener(|this, _, _, cx| {
							this.in_two = !this.in_two;
							this.arrange(cx);
							cx.notify();
						})),
				)
			})
	}

	fn ask(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
		let theme = cx.theme();
		let send = send_button("send-commit", cx)
			.background(theme.fill_3)
			.color(theme.text_1)
			.on_click(cx.listener(|this, _, window, cx| this.send(window, cx)));
		div()
			.absolute()
			.bottom(px(16.))
			.left_0()
			.right_0()
			.px(px(16.))
			.flex()
			.justify_center()
			.child(
				field_area(&self.field, cx)
					.occlude()
					.bg(theme.float)
					.shadow(theme.shadow.to_vec())
					.rounded(px(23.))
					.w_full()
					.max_w(px(560.))
					.flex()
					.items_center()
					.h(px(46.))
					.pr(px(8.))
					.pl(px(18.))
					.child(div().flex_1().min_w_0().child(self.field.clone()))
					.child(send),
			)
	}
}

impl Render for CommitView {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let all = div().relative().size_full().min_h_0().flex().flex_col();
		let Some(signed) = self.signed.clone() else {
			let failed = self.failed.as_ref().map(|error| text::say(error, cx));
			return all.children(failed.map(|said| quiet(said, cx)));
		};
		let shown = match (&self.shown, &self.diff) {
			(Shown::Lines, Some(diff)) => diff.clone().into_any_element(),
			(Shown::Said(said), _) => quiet(said.clone(), cx).into_any_element(),
			(Shown::Image(picture), _) => picture.clone().into_any_element(),
			_ => div().into_any_element(),
		};
		let asks = self.asks(cx);
		all.track_focus(&self.focus)
			.child(self.head(&signed, cx))
			.child(self.files(&signed, cx))
			.child(div().flex_1().min_h_0().child(shown))
			.when(asks, |all| all.child(self.ask(cx)))
	}
}
