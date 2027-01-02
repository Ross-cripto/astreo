//! The tasks of a project, the closed ones too.

use std::sync::Arc;

use astreo_engine::{
	Agent, BoardCommand, Command, Need, Project, ProjectId, Start, Task, TaskId, TaskState, forge,
	project::{ClosedTask, Closing, Lines, MissingKey, TasksPage},
	reach::Beside,
};
use astreo_ui::{
	ActiveTheme, ButtonKind, Field, FieldEvent, HintAlign, HintSide, IconName, TextExt, agent_mark,
	button, composer, counts, icon, icon_button, menu, menu_item, pane, pill, sheen,
};
use gpui::{
	AnyElement, App, ClickEvent, Context, Div, Entity, FocusHandle, Focusable, ListAlignment,
	ListState, Render, Role, SharedString, Stateful, Subscription, Window, div, list, prelude::*,
	px,
};

use super::project_bar;
use crate::{
	AppState, Changed, Screen,
	bring::{self, Bring},
	chrome::panes,
	look,
	screens::home::empty_project::EmptyProject,
	sidebar::task_note,
	state::{Layer, ProjectPage, SettingsPage},
	text::{common, project as text, task as task_text},
};

/// How many closed tasks are in sight until the person asks for all.
const CLOSED: usize = 6;
/// As wide as it reads well.
const WIDTH: f32 = 760.;

pub struct ProjectTasksScreen {
	project: ProjectId,
	state: Entity<AppState>,
	page: Arc<TasksPage>,
	rows: Vec<Row>,
	list: ListState,
	every_closed: bool,
	field: Entity<Field>,
	bring: Entity<Bring>,
	/// It goes as soon as what was pasted is there.
	is_going: bool,
	/// Who the next task is for, if the person chose.
	agent: Option<Agent>,
	/// What there is while it has no tasks.
	empty: Entity<EmptyProject>,
	_subscriptions: [Subscription; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Section {
	YourTurn,
	Working,
	Sent,
	Paused,
	Done,
	Closed,
}

/// One line of the page. A project can have many closed tasks, so only those in sight are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
	Head(Section, usize),
	Task(TaskId),
	Key(usize),
	Closed(usize, TaskId),
	/// What is between two sections.
	Gap,
}

impl Section {
	const OPEN: [Self; 5] = [
		Self::YourTurn,
		Self::Working,
		Self::Sent,
		Self::Paused,
		Self::Done,
	];

	fn of(state: &TaskState) -> Self {
		match state {
			TaskState::Waiting(_) => Self::YourTurn,
			TaskState::Working { .. } => Self::Working,
			TaskState::Sent => Self::Sent,
			TaskState::Paused => Self::Paused,
			TaskState::Done => Self::Done,
		}
	}

	fn name(self, cx: &App) -> &'static str {
		match self {
			Self::YourTurn => text::your_turn(cx),
			Self::Working => text::working(cx),
			Self::Sent => text::sent(cx),
			Self::Paused => text::paused(cx),
			Self::Done => text::done(cx),
			Self::Closed => text::closed(cx),
		}
	}
}

fn rows(tasks: &[Arc<Task>], page: &TasksPage, every_closed: bool) -> Vec<Row> {
	let mut rows = Vec::new();
	for section in Section::OPEN {
		let of_it = tasks
			.iter()
			.filter(|task| Section::of(&task.state) == section)
			.map(|task| Row::Task(task.id));
		let keys = if section == Section::YourTurn {
			page.missing_keys.len()
		} else {
			0
		};
		let of_it: Vec<Row> = of_it.chain((0..keys).map(Row::Key)).collect();
		if !of_it.is_empty() {
			rows.push(Row::Head(section, of_it.len()));
			rows.extend(of_it);
			rows.push(Row::Gap);
		}
	}
	if !page.closed.is_empty() {
		let shown = if every_closed { usize::MAX } else { CLOSED };
		rows.push(Row::Head(Section::Closed, page.closed.len()));
		let closed = page.closed.iter().enumerate().take(shown);
		rows.extend(closed.map(|(ix, task)| Row::Closed(ix, task.task)));
		rows.push(Row::Gap);
	}
	rows
}

impl ProjectTasksScreen {
	pub fn new(
		project: ProjectId,
		state: Entity<AppState>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let question = asks(&state, project, cx);
		let field = cx.new(|cx| {
			Field::new(window, cx)
				.placeholder(question.clone())
				.label(question)
				.type_size(14., 20.)
				.rows(1, 10)
				.enter_sends()
				.triggers("@/")
		});
		let beside = Beside::Project(project);
		let bring = cx.new(|cx| Bring::new(state.clone(), field.clone(), beside, window, cx));
		let subscriptions = [
			cx.subscribe(&state, |this: &mut Self, state, event, cx| match event {
				Changed::Screen => {
					if state.read(cx).screen == Screen::Project(this.project, ProjectPage::Tasks) {
						this.ask(cx);
					}
				}
				Changed::TasksPage(project) if *project == this.project => this.load(cx),
				Changed::World | Changed::Settings => {
					let question = asks(&state, this.project, cx);
					this.field
						.update(cx, |field, cx| field.set_placeholder(question, cx));
					this.load(cx);
				}
				Changed::Time => cx.notify(),
				_ => {}
			}),
			cx.subscribe_in(&field, window, |this, _, event, window, cx| match event {
				FieldEvent::Sent => this.start(window, cx),
				FieldEvent::Changed => cx.notify(),
				_ => {}
			}),
			cx.observe_in(&bring, window, |this: &mut Self, _, window, cx| {
				if std::mem::take(&mut this.is_going) {
					this.start(window, cx);
				}
				cx.notify();
			}),
		];
		let empty = cx.new(|cx| EmptyProject::new(project, state.clone(), window, cx));
		let mut this = Self {
			project,
			state,
			page: Arc::default(),
			rows: Vec::new(),
			list: ListState::new(0, ListAlignment::Top, px(400.)),
			every_closed: false,
			field,
			bring,
			is_going: false,
			agent: None,
			empty,
			_subscriptions: subscriptions,
		};
		this.load(cx);
		this.ask(cx);
		this
	}

	#[cfg(feature = "sample")]
	pub fn empty(&self) -> &Entity<EmptyProject> {
		&self.empty
	}

	fn ask(&self, cx: &App) {
		self.state.read(cx).send(Command::OpenTasks(self.project));
	}

	fn load(&mut self, cx: &mut Context<Self>) {
		let state = self.state.read(cx);
		self.page = state.tasks_page(self.project);
		let world = state.world.clone();
		let tasks = world
			.project(self.project)
			.map_or(&[][..], |project| &project.tasks);
		let rows = rows(tasks, &self.page, self.every_closed);
		// Only what is another is told to the list, so it stays where it was.
		let same = |one: &[Row], other: &[Row]| {
			one.iter()
				.zip(other)
				.take_while(|(one, other)| one == other)
				.count()
		};
		let start = same(&self.rows, &rows);
		let (mut before, mut after) = (self.rows[start..].to_vec(), rows[start..].to_vec());
		before.reverse();
		after.reverse();
		let end = same(&before, &after);
		self.list
			.splice(start..self.rows.len() - end, rows.len() - end - start);
		self.rows = rows;
		cx.notify();
	}

	fn see_every_closed(&mut self, every: bool, cx: &mut Context<Self>) {
		self.every_closed = every;
		self.load(cx);
	}

	/// The agent of the next task: the one the person chose or the last that worked.
	fn agent(&self) -> Agent {
		let models = &self.page.models;
		self.agent
			.filter(|agent| models.iter().any(|model| model.agent == *agent))
			.or(models.first().map(|model| model.agent))
			.unwrap_or_default()
	}

	fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let bring = self.bring.read(cx);
		if bring.is_waiting() {
			self.is_going = true;
			return;
		}
		let text = bring.written(cx);
		if text.is_empty() {
			return;
		}
		self.state.read(cx).send(Command::NewTask {
			project: self.project,
			text,
			agent: self.agent(),
			model: None,
			base: Start::DefaultBranch,
		});
		self.field.update(cx, |field, cx| field.clear(window, cx));
	}

	fn row(&mut self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
		let Some(row) = self.rows.get(ix).copied() else {
			return div().into_any_element();
		};
		let content = match row {
			Row::Gap => div().h(px(20.)),
			Row::Head(section, count) => self.head(section, count, cx),
			Row::Key(key) => match self.page.missing_keys.get(key) {
				Some(key) => self.missing_key(key, cx),
				None => div(),
			},
			Row::Closed(ix, _) => match self.page.closed.get(ix) {
				Some(task) => div().child(self.closed(task, cx)),
				None => div(),
			},
			Row::Task(id) => match self.state.read(cx).world.task(id).cloned() {
				Some(task) => self.task(&task, cx),
				None => div(),
			},
		};
		div()
			.w_full()
			.px(px(24.))
			.when(ix == 0, |row| row.pt(px(22.)))
			.flex()
			.justify_center()
			.child(content.w_full().max_w(px(WIDTH)))
			.into_any_element()
	}

	fn head(&self, section: Section, count: usize, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let name = section.name(cx);
		let more = (section == Section::Closed && count > CLOSED).then(|| {
			let every = !self.every_closed;
			let name = if every {
				text::see_all(cx)
			} else {
				text::see_fewer(cx)
			};
			div()
				.id("every-closed")
				.role(Role::Button)
				.aria_label(name)
				.tab_index(0)
				.cursor_pointer()
				.text_color(theme.text_2)
				.hover(|style| style.text_color(theme.accent_ink))
				.focus_visible(|style| style.text_color(theme.accent_ink))
				.child(name)
				.on_click(cx.listener(move |this, _, _, cx| this.see_every_closed(every, cx)))
		});
		let silent = self
			.page
			.no_forge
			.as_ref()
			.filter(|_| self.says_forge(section))
			.and_then(|error| text::forge_problem(error, cx))
			.map(|problem| {
				div()
					.min_w_0()
					.truncate()
					.small()
					.text_color(theme.text_3)
					.child(problem)
			});
		div()
			.flex()
			.items_center()
			.gap(px(8.))
			.h(px(34.))
			.child(
				div()
					.id(name)
					.role(Role::Heading)
					.aria_label(name)
					.flex_none()
					.weight(600.)
					.child(name),
			)
			.child(
				div()
					.flex_none()
					.text_color(theme.text_3)
					.child(text::grouped(count as u64, cx)),
			)
			.child(
				div()
					.ml_auto()
					.min_w_0()
					.flex()
					.children(silent)
					.children(more),
			)
	}

	/// What could not be read of GitHub is said once, over the first tasks that have something in it.
	fn says_forge(&self, section: Section) -> bool {
		let first = self.rows.iter().find_map(|row| match row {
			Row::Head(section @ (Section::Sent | Section::Done), _) => Some(*section),
			_ => None,
		});
		first == Some(section)
	}

	fn task(&self, task: &Task, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let id = task.id;
		let now = self.state.read(cx).now;
		let pull_request = self
			.page
			.pull_requests
			.iter()
			.find(|(known, _)| *known == id)
			.map(|(_, pull_request)| pull_request);
		let note = match &task.state {
			TaskState::Waiting(_) => task_note(&task.state, cx).map(|note| {
				div()
					.text_color(theme.warn_ink)
					.child(note)
					.into_any_element()
			}),
			TaskState::Working { doing } => {
				let doing = (!doing.is_empty()).then(|| doing.clone());
				doing.map(|doing| {
					sheen(div().truncate().text_color(theme.text_3).child(doing)).into_any_element()
				})
			}
			// The name of the section already says it.
			TaskState::Paused => None,
			TaskState::Sent | TaskState::Done => pull_request.map(|pull_request| {
				let keep = self.state.read(cx).settings.close_after_days;
				let (note, warns) = pull_request_note(pull_request, keep, now, cx);
				let color = if warns { theme.warn_ink } else { theme.text_3 };
				div().text_color(color).child(note).into_any_element()
			}),
		};
		let url = pull_request
			.map(|pull_request| pull_request.url.clone())
			.filter(|url| url.starts_with("https://"));
		let open = |label: &'static str| {
			button(("open", id.0 as u64), label).on_click(cx.listener(move |this, _, _, cx| {
				cx.stop_propagation();
				this.open(id, cx);
			}))
		};
		let act = match (&task.state, url) {
			(TaskState::Waiting(Need::Review { .. }), _) => Some(open(text::read_changes(cx))),
			(TaskState::Waiting(Need::Answer), _) => Some(open(text::answer(cx))),
			(TaskState::Waiting(Need::Plan), _) => Some(open(text::read_plan(cx))),
			(TaskState::Sent, Some(url)) => Some(
				button(("pull-request", id.0 as u64), text::see_pull_request(cx)).on_click(
					move |_, _, cx| {
						cx.stop_propagation();
						cx.open_url(&url);
					},
				),
			),
			(TaskState::Done, _) => Some(
				button(("close", id.0 as u64), text::close_it(cx))
					.kind(ButtonKind::Bare)
					.on_click(cx.listener(move |this, _, _, cx| {
						cx.stop_propagation();
						this.state.update(cx, |state, cx| state.close_task(id, cx));
					})),
			),
			_ => None,
		};
		let lines = self
			.page
			.changed
			.iter()
			.find(|(known, _)| *known == id)
			.map(|(_, lines)| *lines);
		let title: SharedString = task.title.clone().into();
		div().child(
			tall_row(cx)
				.id(("task", id.0 as u64))
				.group("task")
				.cursor_pointer()
				.on_click(cx.listener(move |this, _, _, cx| this.open(id, cx)))
				.child(
					div()
						.flex_none()
						.child(agent_mark(look::mark(task.agent), 18., false, cx)),
				)
				.child(
					div()
						.flex_1()
						.min_w_0()
						.child(
							row_title()
								.id(("title", id.0 as u64))
								.role(Role::Link)
								.aria_label(title.clone())
								.tab_index(0)
								.group_hover("task", |style| style.text_color(theme.accent_ink))
								.focus_visible(|style| style.text_color(theme.accent_ink))
								.child(title)
								.on_click(cx.listener(move |this, _, _, cx| {
									cx.stop_propagation();
									this.open(id, cx);
								})),
						)
						.children(note.map(|note| {
							div()
								.flex()
								.child(div().min_w_0().truncate().line_height(px(17.)).child(note))
						})),
				)
				.children(act)
				.child(lines_box(lines, cx))
				.child(time_box(common::ago(task.changed_at, now, cx), cx)),
		)
	}

	fn missing_key(&self, key: &MissingKey, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		tall_row(cx)
			.child(
				div()
					.flex_none()
					.flex()
					.justify_center()
					.w(px(18.))
					.child(icon(IconName::Key).size(16.).color(theme.warn_ink)),
			)
			.child(
				div()
					.flex_1()
					.min_w_0()
					.child(
						row_title()
							.flex()
							.items_center()
							.h(px(20.))
							.child(
								div()
									.flex_none()
									.child(format!("{} ", text::missing_key(cx))),
							)
							.child(
								div()
									.min_w_0()
									.truncate()
									.mono()
									.text_px(12.5)
									.weight(400.)
									.line_height(px(15.))
									.mt(px(1.))
									.py(px(1.))
									.px(px(5.))
									.rounded(px(5.))
									.bg(theme.line_1)
									.child(key.name.clone()),
							),
					)
					.child(
						div()
							.truncate()
							.line_height(px(17.))
							.text_color(theme.text_3)
							.child(key.why.clone()),
					),
			)
			.child(
				button("add-key", text::add_key(cx)).on_click(cx.listener(|this, _, _, cx| {
					let secrets = Layer::Settings(SettingsPage::Secrets);
					this.state
						.update(cx, |state, cx| state.show_layer(Some(secrets), cx));
				})),
			)
	}

	fn closed(&self, task: &ClosedTask, cx: &App) -> Stateful<Div> {
		let theme = cx.theme();
		let (id, title) = (task.task, SharedString::from(task.title.clone()));
		let state = self.state.downgrade();
		// It is among the open ones again when the engine tells the world with it.
		let reopen = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
			cx.stop_propagation();
			let reopen = Command::Board(BoardCommand::Reopen(id));
			state.read_with(cx, |state, _| state.send(reopen)).ok();
		};
		let now = self.state.read(cx).now;
		let how = match task.how {
			Closing::ByItself => text::closed_by_itself(cx),
			Closing::Discarded => text::was_discarded(cx),
			Closing::ByPerson => "",
		};
		div()
			.id(("closed", id.0 as u64))
			.group("closed")
			.cursor_pointer()
			.on_click(reopen.clone())
			.flex()
			.items_center()
			.gap(px(13.))
			.h(px(37.))
			.border_t_1()
			.border_color(theme.line_1)
			.child(
				div()
					.flex_none()
					.flex()
					.justify_center()
					.w(px(18.))
					.child(agent_mark(look::mark(task.agent), 14., true, cx)),
			)
			.child(
				div()
					.id(("closed-title", id.0 as u64))
					.role(Role::Link)
					.aria_label(title.clone())
					.tab_index(0)
					.min_w_0()
					.truncate()
					.text_color(theme.text_2)
					.group_hover("closed", |style| style.text_color(theme.accent_ink))
					.focus_visible(|style| style.text_color(theme.accent_ink))
					.child(title)
					.on_click(reopen),
			)
			.child(
				div()
					.flex_1()
					.flex_shrink_0()
					.whitespace_nowrap()
					.small()
					.text_color(theme.text_3)
					.child(how),
			)
			.child(lines_box(task.lines, cx))
			.child(time_box(text::closed_at(task.at, now, cx), cx))
	}

	fn open(&self, task: TaskId, cx: &mut App) {
		self.state
			.update(cx, |state, cx| state.open(Screen::Task(task), cx));
	}

	fn writer(&self, project: &Project, cx: &mut Context<Self>) -> AnyElement {
		let theme = cx.theme();
		if project.missing {
			return div()
				.flex()
				.justify_center()
				.py(px(18.))
				.text_color(theme.text_3)
				.child(text::no_project_folder(cx))
				.into_any_element();
		}
		let copies = self.page.copies.as_ref().map(|branch| {
			div()
				.min_w_0()
				.flex()
				.items_center()
				.gap(px(5.))
				.text_color(theme.text_2)
				.child(icon(IconName::Branch).size(13.).color(theme.text_3))
				.child(div().min_w_0().truncate().child(text::copy_of(branch, cx)))
		});
		composer(asks(&self.state, self.project, cx))
			.field(&self.field)
			.children(self.model(cx))
			.children(copies)
			.map(|composer| bring::actions(composer, &self.bring, cx))
			.action(
				icon_button("send", IconName::Enter, task_text::send(cx))
					.size(30., 14.)
					.radius(15.)
					.background(theme.fill_3)
					.color(theme.text_1)
					.hint(HintSide::Above, HintAlign::Right)
					.on_click(cx.listener(|this, _, window, cx| this.start(window, cx))),
			)
			.into_any_element()
	}

	/// Who the task is for, which is a choice only when there are several.
	fn model(&self, cx: &mut Context<Self>) -> Option<Div> {
		let models = &self.page.models;
		let agent = self.agent();
		let chosen = models.iter().find(|model| model.agent == agent)?;
		let name = |model: &astreo_engine::project::Model| -> SharedString {
			if model.name.is_empty() {
				look::agent_name(model.agent).into()
			} else {
				model.name.clone().into()
			}
		};
		let mark = |agent: Agent, cx: &App| {
			agent_mark(look::mark(agent), 13., false, cx).into_any_element()
		};
		let label = name(chosen);
		let trigger = pill("model", label, Some(mark(agent, cx)), cx);
		let this = cx.entity();
		let choices = models.iter().map(|model| {
			let (this, agent) = (this.clone(), model.agent);
			menu_item(name(model), move |_, cx| {
				this.update(cx, |this, cx| {
					this.agent = Some(agent);
					cx.notify();
				});
			})
			.start(mark(agent, cx))
			.chosen(model.agent == chosen.agent)
		});
		let choice = menu("models", text::who_does_it(cx), trigger)
			.place(HintSide::Above, HintAlign::Left)
			.items(choices);
		Some(div().flex_none().ml(px(-4.)).child(choice))
	}
}

impl Focusable for ProjectTasksScreen {
	fn focus_handle(&self, cx: &App) -> FocusHandle {
		if self.rows.is_empty() {
			self.empty.focus_handle(cx)
		} else {
			self.field.focus_handle(cx)
		}
	}
}

impl Render for ProjectTasksScreen {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let world = self.state.read(cx).world.clone();
		let writer = world
			.project(self.project)
			.map(|project| self.writer(project, cx));
		let rows = list(
			self.list.clone(),
			cx.processor(|this, ix, _, cx| this.row(ix, cx)),
		)
		.flex_1()
		.min_h_0();
		div()
			.size_full()
			.flex()
			.flex_col()
			.child(project_bar(
				&self.state,
				self.project,
				ProjectPage::Tasks,
				cx,
			))
			.child(if self.rows.is_empty() {
				panes().child(self.empty.clone())
			} else {
				let is_open = self.bring.read(cx).is_open();
				let column = || div().w_full().max_w(px(WIDTH));
				let menu = div()
					.flex_shrink_1()
					.min_h_0()
					.flex()
					.justify_center()
					.px(px(24.))
					.when(is_open, |menu| menu.pt(px(14.)))
					.child(
						column()
							.min_h_0()
							.flex()
							.flex_col()
							.child(self.bring.clone()),
					);
				let writer = bring::lit_by_files(column(), cx).children(writer);
				panes().child(
					bring::takes_files(pane(false, cx).flex_1(), &self.bring)
						.child(rows)
						.child(menu)
						.child(
							div()
								.flex_none()
								.flex()
								.justify_center()
								.px(px(24.))
								.pt(px(if is_open { 8. } else { 12. }))
								.pb(px(16.))
								.child(writer),
						),
				)
			})
	}
}

/// What the field asks, with the name of the project.
fn asks(state: &Entity<AppState>, project: ProjectId, cx: &App) -> String {
	let world = &state.read(cx).world;
	let name = world.project(project).map_or("", |known| &known.name);
	text::what_now(name, cx)
}

/// How a pull request is doing, and whether it asks for something.
fn pull_request_note(
	pull_request: &forge::PullRequest,
	close_after_days: u32,
	now: std::time::SystemTime,
	cx: &App,
) -> (String, bool) {
	use forge::{CheckState, Decision, Merging, State};
	let plain = |note: &str| (note.to_owned(), false);
	let warns = |note: &str| (note.to_owned(), true);
	match pull_request.state {
		State::Merged { at } => {
			let closes = forge::closes_at(at, close_after_days);
			if closes > now {
				(
					text::merged_closes(&text::closes_on(closes, now, cx), cx),
					false,
				)
			} else {
				plain(text::merged(cx))
			}
		}
		State::Closed => warns(text::pr_closed(cx)),
		State::Open | State::Draft => {
			let failing = pull_request
				.checks
				.iter()
				.filter(|check| check.state == CheckState::Failed)
				.count();
			if failing > 0 {
				return (text::pr_failing(failing, cx), true);
			}
			if pull_request.merging == Merging::Conflicts {
				return warns(text::pr_conflicts(cx));
			}
			if !pull_request.to_answer.is_empty() {
				return (text::pr_to_answer(pull_request.to_answer.len(), cx), true);
			}
			match pull_request.decision {
				Some(Decision::ChangesRequested) => warns(text::pr_changes(cx)),
				_ if pull_request.state == State::Draft => plain(text::pr_draft(cx)),
				Some(Decision::Approved) => plain(text::pr_approved(cx)),
				_ => plain(text::pr_open(cx)),
			}
		}
	}
}

fn tall_row(cx: &App) -> Div {
	div()
		.flex()
		.items_center()
		.gap(px(13.))
		.h(px(55.))
		.border_t_1()
		.border_color(cx.theme().line_1)
}

fn row_title() -> Div {
	div().truncate().type_size(14., 19.).weight(500.)
}

fn lines_box(lines: Option<Lines>, cx: &App) -> Div {
	let lines = lines.filter(|lines| lines.added + lines.removed > 0);
	div()
		.flex_none()
		.flex()
		.justify_end()
		.w(px(76.))
		// The line of these small figures stands half a point lower than the one of the time.
		.pt(px(1.))
		.children(lines.map(|lines| counts(lines.added as usize, lines.removed as usize, cx)))
}

fn time_box(time: String, cx: &App) -> Div {
	div()
		.flex_none()
		.flex()
		.justify_end()
		.w(px(56.))
		.tabular()
		.small()
		.whitespace_nowrap()
		.text_color(cx.theme().text_3)
		.child(time)
}
