//! The column of projects, with their tasks, and the pinned bots.

mod nothing;
mod notices;
mod project;
mod rows;

use std::{collections::HashSet, sync::Arc, time::SystemTime};

use astreo_engine::{
	BoardCommand, Bot, BotState, Command, Need, Origin, ProjectId, Task, TaskId, TaskState, World,
};
use astreo_ui::{
	ActiveTheme, HintAlign, HintSide, IconName, MenuHandle, TextExt, agent_mark, dot, edge, focus,
	icon, icon_button, kbd, row_label, segmented, sheen,
};
use gpui::{
	AnyElement, App, ClickEvent, Context, Div, ElementId, Entity, FocusHandle, KeyDownEvent,
	ListAlignment, ListState, Pixels, Render, Role, ScrollHandle, SharedString, Stateful,
	Subscription, Window, canvas, div, list, prelude::*, px,
};

pub use self::notices::{silence, use_own};
use self::{
	project::{Dragged, Renaming},
	rows::{Line, Row},
};
use crate::{
	AppState, Changed, Layer, Screen,
	actions::{NewTask, OpenSettings, Search, ToggleSidebar},
	chrome::{title_bar, window_buttons},
	keys, look,
	marks::{self, Mark},
	screens::bots::make_new_bot,
	state::{ProjectPage, Side},
	text::project::closes_on,
	text::{common, sidebar as text},
};

/// Which tasks and bots show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
	#[default]
	All,
	YourTurn,
	Working,
}

impl Filter {
	pub fn takes_task(self, task: &Task) -> bool {
		match self {
			Self::All => true,
			Self::YourTurn => matches!(task.state, TaskState::Waiting(_)),
			Self::Working => matches!(task.state, TaskState::Working { .. }),
		}
	}

	pub fn takes_bot(self, bot: &Bot) -> bool {
		match self {
			Self::All => true,
			Self::YourTurn => bot.state == BotState::Waiting,
			Self::Working => bot.state == BotState::Working,
		}
	}
}

pub struct Sidebar {
	state: Entity<AppState>,
	filter: Filter,
	folded: HashSet<ProjectId>,
	/// What the rows are of.
	world: Arc<World>,
	lines: Vec<Line>,
	list: ListState,
	/// How much of its height each label over the projects gives, so that nothing has to scroll.
	given: Pixels,
	/// The row the keyboard is on.
	cursor: Option<usize>,
	focus: FocusHandle,
	menu: MenuHandle,
	/// The project the menu is about.
	menu_of: Option<ProjectId>,
	renaming: Option<Renaming>,
	drag: Drag,
	drawn: Drawn,
	/// Of the rows when they are not in the list.
	scroll: ScrollHandle,
	_subscriptions: [Subscription; 3],
}

/// Where a project that is being dragged would go.
#[derive(Default)]
struct Drag {
	/// Before this project, or last in its part of the list.
	target: Option<(ProjectId, Option<ProjectId>)>,
	pointer: Pixels,
	scrolls: bool,
}

/// What only the drawings say, because nothing tells it yet.
#[derive(Default)]
struct Drawn {
	/// The bar over the column is not there.
	bare: bool,
	/// Only the filters and the rows, in the box of a drawing.
	section: bool,
	/// The task the pointer is over.
	hovered: Option<TaskId>,
}

impl Sidebar {
	pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
		let focus = cx.focus_handle();
		let subscriptions = [
			cx.subscribe_in(&state, window, |this, _, event, _, cx| match event {
				Changed::World => this.follow(cx),
				Changed::Screen => this.reveal_open(cx),
				// Which of the tasks side by side is in focus is on the board.
				Changed::Time | Changed::Failure | Changed::Release | Changed::Board => cx.notify(),
				Changed::Background | Changed::There | Changed::Pull(_) => cx.notify(),
				_ => {}
			}),
			cx.on_focus_in(&focus, window, |this, window, cx| this.enter(window, cx)),
			cx.on_focus_out(&focus, window, |_, _, _, cx| cx.notify()),
		];
		let mut this = Self {
			state,
			filter: Filter::default(),
			folded: HashSet::new(),
			world: Arc::default(),
			lines: Vec::new(),
			list: ListState::new(0, ListAlignment::Top, px(200.)),
			given: px(0.),
			cursor: None,
			focus,
			menu: MenuHandle::new(cx),
			menu_of: None,
			renaming: None,
			drag: Drag::default(),
			drawn: Drawn::default(),
			scroll: ScrollHandle::new(),
			_subscriptions: subscriptions,
		};
		this.follow(cx);
		this
	}

	pub fn set_filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
		self.filter = filter;
		self.follow(cx);
	}

	/// Shows what there is now, touching only the rows that are other ones.
	fn follow(&mut self, cx: &mut Context<Self>) {
		self.world = self.state.read(cx).world.clone();
		if self.world.tasks().next().is_none() {
			self.filter = Filter::All;
		}
		let lines = rows::lines(&self.world, self.filter, &self.folded);
		let same = |(a, b): &(&Line, &Line)| a.is_same(b);
		let start = self.lines.iter().zip(&lines).take_while(same).count();
		let end = (self.lines[start..].iter().rev())
			.zip(lines[start..].iter().rev())
			.take_while(same)
			.count();
		let (old, new) = (self.lines.len() - end, lines.len() - end);
		if start < old || start < new {
			self.list.splice(start..old, new - start);
		}
		self.cursor = self.cursor.and_then(|at| {
			let row = &self.lines[at].row;
			let kept = lines.iter().position(|line| line.row.is_same(row));
			// When its row is gone, the one that took its place.
			kept.or_else(|| {
				let after = (at..lines.len()).find(|ix| lines[*ix].row.is_stop());
				after.or_else(|| lines.iter().rposition(|line| line.row.is_stop()))
			})
		});
		self.lines = lines;
		if self
			.renaming
			.as_ref()
			.is_some_and(|renaming| self.world.project(renaming.project).is_none())
		{
			self.renaming = None;
		}
		cx.notify();
	}

	fn reveal_open(&mut self, cx: &mut Context<Self>) {
		let screen = self.in_view(cx);
		let open = self.lines.iter().position(|line| line.row.leads_to(screen));
		if let Some(open) = open {
			self.cursor = Some(open);
			self.reveal(open);
		}
		cx.notify();
	}

	fn reveal(&self, ix: usize) {
		self.scroll.scroll_to_item(ix);
		// Before it is drawn there is no height to know what is in sight.
		if self.list.viewport_bounds().size.height > px(0.) {
			self.list.scroll_to_reveal_item(ix);
		}
	}

	fn set_folded(&mut self, project: ProjectId, folded: bool, cx: &mut Context<Self>) {
		if folded {
			self.folded.insert(project);
		} else {
			self.folded.remove(&project);
		}
		self.follow(cx);
	}

	/// The keyboard comes to the list.
	fn enter(&mut self, _: &mut Window, cx: &mut Context<Self>) {
		if self.cursor.is_none() {
			let screen = self.state.read(cx).screen;
			let open = self.lines.iter().position(|line| line.row.leads_to(screen));
			self.cursor = open.or_else(|| self.lines.iter().position(|line| line.row.is_stop()));
		}
		cx.notify();
	}

	fn go_to(&mut self, ix: usize, cx: &mut Context<Self>) {
		self.cursor = Some(ix);
		self.reveal(ix);
		cx.notify();
	}

	/// A task can go beside the others that are open.
	fn open_row(&mut self, ix: usize, beside: bool, cx: &mut Context<Self>) {
		let Some(line) = self.lines.get(ix) else {
			return;
		};
		let screen = match &line.row {
			Row::Bot(bot) => Screen::Bot(bot.id),
			Row::Project(project) => Screen::Project(project.id, ProjectPage::first_of(project)),
			Row::Task(task) if beside => {
				let command = Command::Board(BoardCommand::ShowBeside(task.id));
				self.state.read(cx).send(command);
				Screen::Tasks
			}
			Row::Task(task) => Screen::Task(task.id),
			Row::OtherBots => {
				self.state.update(cx, |state, cx| {
					state.show_side(Side::Bots, cx);
					state.open(Screen::Today, cx);
				});
				return;
			}
			Row::AddFirst => {
				self.state.update(cx, |state, cx| state.add_project(cx));
				return;
			}
			_ => return,
		};
		self.cursor = Some(ix);
		self.state.update(cx, |state, cx| state.open(screen, cx));
	}

	fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
		// The buttons inside the list and the field of a name have their own keys.
		if !self.focus.is_focused(window) {
			return;
		}
		let keys = event.keystroke.modifiers;
		let key = event.keystroke.key.as_str();
		let Some(at) = self.cursor else { return };
		let row = self.lines[at].row.clone();
		let stop = |ix: &usize| self.lines[*ix].row.is_stop();
		let count = self.lines.len();
		match (key, &row) {
			("up" | "down", Row::Project(project)) if keys.alt => {
				self.move_one(project.id, key == "up", cx);
			}
			("f10", Row::Project(project)) if keys.shift => self.open_menu(project.id, window, cx),
			("enter", Row::Task(_)) if keys.secondary(cx) => self.open_row(at, true, cx),
			_ if keys.modified() => return,
			("down", _) => {
				if let Some(next) = (at + 1..count).find(stop) {
					self.go_to(next, cx);
				}
			}
			("up", _) => {
				if let Some(before) = (0..at).rev().find(stop) {
					self.go_to(before, cx);
				}
				// The label over the first row comes in sight with it.
				if self.cursor.is_none_or(|at| at <= 1) {
					self.reveal(0);
				}
			}
			("home", _) => {
				if let Some(first) = (0..count).find(stop) {
					self.go_to(first, cx);
					self.reveal(0);
				}
			}
			("end", _) => {
				if let Some(last) = (0..count).rev().find(stop) {
					self.go_to(last, cx);
				}
			}
			("right", Row::Project(project)) => self.set_folded(project.id, false, cx),
			("left", Row::Project(project)) => self.set_folded(project.id, true, cx),
			("left", Row::Task(_)) => {
				let project = |ix: &usize| matches!(self.lines[*ix].row, Row::Project(_));
				if let Some(project) = (0..at).rev().find(project) {
					self.go_to(project, cx);
				}
			}
			("enter" | "space", _) => self.open_row(at, false, cx),
			("f2", Row::Project(project)) => self.rename(project.id, window, cx),
			("menu", Row::Project(project)) => self.open_menu(project.id, window, cx),
			("delete" | "backspace", Row::Task(task)) if !is_working(task) => {
				let id = task.id;
				self.state.update(cx, |state, cx| state.close_task(id, cx));
			}
			_ => return,
		}
		cx.stop_propagation();
	}

	fn head(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
		if self.drawn.bare {
			return div().flex_none().h(px(8.)).into_any_element();
		}
		title_bar("sidebar-bar", window, cx)
			.pl(px(6.))
			.child(window_buttons(cx))
			.child(
				div().ml_auto().child(
					icon_button("hide-sidebar", IconName::Sidebar, text::hide(cx))
						.key(keys::name(&ToggleSidebar, cx))
						.hint(HintSide::Below, HintAlign::Right)
						.on_click(cx.listener(|this, _, _, cx| {
							this.state.update(cx, |state, cx| state.toggle_sidebar(cx));
						})),
				),
			)
			.into_any_element()
	}

	fn start_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme();
		div()
			.flex_none()
			.flex()
			.gap(px(6.))
			.child(
				div()
					.id("new-task")
					.role(Role::Button)
					.aria_label(text::new_task(cx))
					.tab_index(0)
					.flex_1()
					.flex()
					.items_center()
					.gap(px(11.))
					.h(px(30.))
					.pl(px(9.))
					.pr(px(8.))
					.rounded(px(8.))
					.bg(theme.fill_2)
					.weight(500.)
					.hover(|style| style.bg(theme.fill_3))
					.child(icon(IconName::Plus))
					.child(text::new_task(cx))
					.child(kbd(keys::name(&NewTask, cx), cx).ml_auto())
					.on_click(|_, window, cx| window.dispatch_action(Box::new(NewTask), cx)),
			)
			.child(
				icon_button("search", IconName::Search, text::search(cx))
					.size(30., 14.)
					.radius(8.)
					.background(theme.fill_2)
					.key(keys::name(&Search, cx))
					.hint(HintSide::Below, HintAlign::Right)
					.on_click(|_, window, cx| window.dispatch_action(Box::new(Search), cx)),
			)
	}

	fn filters(&self, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme();
		let world = &self.world;
		let count = |filter: Filter| {
			world.tasks().filter(|task| filter.takes_task(task)).count()
				+ world
					.bots
					.iter()
					.filter(|bot| filter.takes_bot(bot))
					.count()
		};
		let counted = |filter, color| match count(filter) {
			0 => None,
			count => Some((count, color)),
		};
		let choices = [
			(Filter::All, text::all(cx).into(), None),
			(
				Filter::YourTurn,
				text::your_turn(cx).into(),
				counted(Filter::YourTurn, theme.warn_ink),
			),
			(
				Filter::Working,
				text::working(cx).into(),
				counted(Filter::Working, theme.text_3),
			),
		];
		let this = cx.weak_entity();
		segmented(
			"filter",
			text::shown_tasks(cx),
			choices,
			self.filter,
			move |filter, _, cx| {
				this.update(cx, |this, cx| this.set_filter(filter, cx)).ok();
			},
			cx,
		)
		.flex_none()
		.when(!self.drawn.section, |filter| filter.mt(px(8.)))
	}

	fn row(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
		// The list may ask for a row that was there when it was measured.
		let Some(Line { row, above }) = self.lines.get(ix).cloned() else {
			return div().into_any_element();
		};
		let within = self.focus.contains_focused(window, cx);
		let active = within && self.cursor == Some(ix);
		let ring = active && self.focus.is_focused(window) && window.last_input_was_keyboard();
		let look = Look { ix, active, ring };
		let now = self.state.read(cx).now;
		let mark = self.is_of_own_tasks(&row).then(|| {
			let mark = marks::mark(Mark::Tasks, ix as i64, cx);
			div().absolute().inset_0().top(px(above)).children(mark)
		});
		let content = match &row {
			Row::BotsLabel => row_label(text::bots(cx), cx)
				.child(
					icon_button("new-bot", IconName::Plus, text::new_bot(cx))
						.size(22., 13.)
						.hint(HintSide::Below, HintAlign::Right)
						.on_click(cx.listener(|this, _, _, cx| {
							make_new_bot(&this.state, cx);
						})),
				)
				.into_any_element(),
			Row::Bot(bot) => self.bot_row(bot, now, look, cx).into_any_element(),
			Row::OtherBots => self.other_bots(look, cx).into_any_element(),
			Row::ProjectsLabel => {
				let label = self.projects_label(cx);
				label.h(px(24.) - self.given).into_any_element()
			}
			Row::AddFirst => self.add_first(look, cx).into_any_element(),
			Row::Project(project) => self.project_row(project, look, cx).into_any_element(),
			Row::Task(task) => self.task_row(task, now, look, cx),
			Row::OthersLabel => row_label(text::of_others(cx), cx)
				.h(px(24.) - self.given)
				.into_any_element(),
			Row::Nothing => div()
				.px(px(8.))
				.py(px(6.))
				.text_color(cx.theme().text_3)
				.child(text::nothing_works(cx))
				.into_any_element(),
			Row::NothingWaits => nothing::card(cx).into_any_element(),
			Row::OnTheWayLabel => nothing::on_the_way(cx).into_any_element(),
		};
		div()
			.relative()
			.w_full()
			.flex_shrink_0()
			.when(matches!(row, Row::NothingWaits), |line| {
				line.flex_1().flex().flex_col()
			})
			.pt(px(above))
			.child(content)
			.children(mark)
			.children(self.drop_line(ix, above, cx))
			.into_any_element()
	}

	/// When all of it almost fits, the labels over the projects give what is missing.
	fn give(&mut self, cx: &mut Context<Self>) {
		let is_label =
			|ix: &usize| matches!(self.lines[*ix].row, Row::ProjectsLabel | Row::OthersLabel);
		let labels: Vec<_> = (0..self.lines.len()).filter(is_label).collect();
		let count = labels.len() as f32;
		let whole = self.list.content_height() + self.given * count;
		let missing = whole - self.list.viewport_bounds().size.height;
		let given = if missing > px(0.) && missing <= px(2.) * count {
			missing / count
		} else {
			px(0.)
		};
		if (given - self.given).abs() > px(0.1) {
			self.given = given;
			for label in labels {
				self.list.remeasure_items(label..label + 1);
			}
			cx.notify();
		}
	}

	/// Whether it is one of a project of this person that has its tasks in sight.
	fn is_of_own_tasks(&self, row: &Row) -> bool {
		let project = match row {
			Row::Project(project) => Some(&**project),
			Row::Task(task) => self.world.project(task.project).map(|project| &**project),
			_ => None,
		};
		project.is_some_and(|project| {
			project.origin == Origin::Own
				&& !project.tasks.is_empty()
				&& !self.folded.contains(&project.id)
		})
	}

	/// What every row has, whatever it is of.
	fn stop(
		&self,
		id: impl Into<ElementId>,
		name: impl Into<SharedString>,
		look: Look,
		cx: &mut Context<Self>,
	) -> Stateful<Div> {
		let theme = cx.theme();
		div()
			.id(id)
			.role(Role::TreeItem)
			.aria_label(name)
			.when(look.active, |row| row.aria_active_descendant())
			.when(look.ring, |row| row.shadow(focus(theme.accent)))
			.on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
				this.open_row(look.ix, event.modifiers().secondary(cx), cx);
			}))
	}

	fn projects_label(&self, cx: &mut Context<Self>) -> Div {
		row_label(text::projects(cx), cx)
			.gap(px(2.))
			.when(!self.world.projects.is_empty(), |label| {
				label.child(
					icon_button("board", IconName::Board, text::board(cx))
						.size(22., 13.)
						.hint(HintSide::Below, HintAlign::Right)
						.selected(self.state.read(cx).screen == Screen::Board)
						.on_click(cx.listener(|this, _, _, cx| {
							this.state
								.update(cx, |state, cx| state.open(Screen::Board, cx));
						})),
				)
			})
			.child(
				icon_button("add-project", IconName::Plus, text::add_project(cx))
					.size(22., 13.)
					.hint(HintSide::Below, HintAlign::Right)
					.on_click(cx.listener(|this, _, _, cx| {
						this.state.update(cx, |state, cx| state.add_project(cx));
					})),
			)
	}

	fn bot_row(
		&self,
		bot: &Arc<Bot>,
		now: SystemTime,
		look: Look,
		cx: &mut Context<Self>,
	) -> Stateful<Div> {
		let id = bot.id;
		let open = self.is_open(bot, cx);
		let theme = cx.theme();
		let news = bot.state == BotState::News;
		let said = match bot.state {
			BotState::Waiting => theme.warn_ink,
			BotState::News => theme.text_2,
			_ => theme.text_3,
		};
		let paused = bot.state == BotState::Paused;
		let last = if paused {
			text::paused(cx).into()
		} else {
			SharedString::from(bot.last.clone())
		};
		let last = div().min_w_0().truncate().text_color(said).child(last);
		self.stop(("bot-row", id.0 as u64), bot.name.clone(), look, cx)
			.aria_selected(open)
			.flex()
			.items_center()
			.gap(px(6.))
			.pt(px(4.))
			.pb(px(5.))
			.pl(px(4.))
			.pr(px(8.))
			.rounded(px(7.))
			.when(open, |row| row.bg(theme.fill_3))
			.when(!open, |row| row.hover(|style| style.bg(theme.fill_2)))
			.children(marks::mark(Mark::Bot, id.0, cx))
			.child(
				div()
					.flex_none()
					.when(marks::is_away(id, cx), |face| face.invisible())
					.child(look::bot(bot, 24., open))
					.children(marks::mark(Mark::BotFace, id.0, cx)),
			)
			.child(
				div()
					.flex_1()
					.min_w_0()
					.child(
						div()
							.flex()
							.gap(px(8.))
							.child(
								div()
									.flex_1()
									.min_w_0()
									.truncate()
									.weight(if news { 600. } else { 500. })
									.when(paused, |name| name.text_color(theme.text_3))
									.child(bot.name.clone()),
							)
							.child(time(common::ago(bot.changed_at, now, cx), cx)),
					)
					.child(
						div()
							.flex()
							.justify_between()
							.mt(px(1.))
							.small()
							.child(if bot.state == BotState::Working {
								sheen(last).into_any_element()
							} else {
								last.into_any_element()
							})
							.when(news, |line| {
								line.child(dot(theme.accent, 7.).self_center().ml(px(8.)))
							}),
					),
			)
	}

	fn task_row(
		&self,
		task: &Arc<Task>,
		now: SystemTime,
		look: Look,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let theme = cx.theme();
		let id = task.id;
		let open = self.in_view(cx) == Screen::Task(id);
		let working = is_working(task);
		let drawn = self.drawn.hovered == Some(id);
		let over = look.active || drawn;
		let quiet = matches!(task.state, TaskState::Done | TaskState::Paused);
		let title_color = if task.state == TaskState::Done && !open && !drawn {
			theme.text_3
		} else {
			theme.text_1
		};
		let note = task_note(&task.state, cx).map(|note| {
			let line = |color| div().mt(px(1.)).truncate().small().text_color(color);
			match task.state {
				TaskState::Working { .. } => div()
					.flex()
					.child(sheen(line(theme.text_3).w_full().child(note)))
					.into_any_element(),
				TaskState::Waiting(_) => line(theme.warn_ink).child(note).into_any_element(),
				_ => line(theme.text_3).child(note).into_any_element(),
			}
		});
		// Work in progress is stopped first, so it can't be closed by mistake.
		// A task whose pull request was merged also closes on its own, on a day that is known.
		let alone = (task.state == TaskState::Done)
			.then(|| self.state.read(cx).pull(id).closes)
			.flatten()
			.map(|at| text::or_alone(&closes_on(at, now, cx), cx));
		let close = (!working).then(|| {
			div()
				.absolute()
				.right(px(5.))
				.top(px(3.))
				.when(!over, |close| {
					close
						.opacity(0.)
						.group_hover("task", |style| style.opacity(1.))
				})
				.child(
					icon_button(
						if drawn {
							"hovered-task".into()
						} else {
							ElementId::from(("close-task", id.0 as u64))
						},
						IconName::Check,
						text::close_task(cx),
					)
					.tab_stop(look.active)
					.when_some(alone, |close, alone| close.note(alone))
					.size(22., 13.)
					.radius(6.)
					.background(theme.fill_3)
					.color(theme.text_1)
					.hint(HintSide::Above, HintAlign::Right)
					.on_click(cx.listener(move |this, _, _, cx| {
						cx.stop_propagation();
						this.state.update(cx, |state, cx| state.close_task(id, cx));
					})),
				)
		});
		div()
			.group("task")
			.relative()
			.child(
				self.stop(("task", id.0 as u64), task.title.clone(), look, cx)
					.aria_level(2)
					.aria_selected(open)
					.flex()
					.items_start()
					.gap(px(10.))
					.px(px(8.))
					.py(px(6.))
					.rounded(px(7.))
					.when(open, |row| row.bg(theme.fill_3))
					.when(!open, |row| row.hover(|style| style.bg(theme.fill_2)))
					.when(!open && drawn, |row| row.bg(theme.fill_2))
					.child(
						div()
							.flex_none()
							.flex()
							.items_center()
							.justify_center()
							.size(px(16.))
							.child(agent_mark(look::mark(task.agent), 15., quiet, cx)),
					)
					.child(
						div()
							.flex_1()
							.min_w_0()
							.child(
								div()
									.flex()
									.gap(px(8.))
									.child(
										div()
											.flex_1()
											.min_w_0()
											.truncate()
											.text_color(title_color)
											.child(task.title.clone()),
									)
									.child(time(common::ago(task.changed_at, now, cx), cx).when(
										!working,
										|time| {
											time.when(over, |time| time.opacity(0.))
												.group_hover("task", |style| style.opacity(0.))
										},
									)),
							)
							.children(note),
					),
			)
			.children(close)
			.into_any_element()
	}

	/// What the person has in front: of the tasks side by side, the one in focus.
	fn in_view(&self, cx: &App) -> Screen {
		let state = self.state.read(cx);
		match (state.screen, state.board.side.in_focus()) {
			(Screen::Tasks, Some(task)) => Screen::Task(task),
			(screen, _) => screen,
		}
	}

	/// Whether the screen is the bot's. The first project is added by talking with the first bot.
	fn is_open(&self, bot: &Bot, cx: &App) -> bool {
		let helps = || {
			self.world
				.bots
				.first()
				.is_some_and(|first| first.id == bot.id)
		};
		match self.state.read(cx).screen {
			Screen::Bot(id) => bot.id == id,
			Screen::Home => self.world.projects.is_empty() && helps(),
			_ => false,
		}
	}

	/// The way in to the bots that have no row of their own, with their faces.
	fn other_bots(&self, look: Look, cx: &mut Context<Self>) -> Stateful<Div> {
		let theme = cx.theme();
		let bots = self.world.bots.iter().filter(|bot| !bot.pinned);
		let bots: Vec<_> = bots.collect();
		let waiting = bots
			.iter()
			.filter(|bot| bot.state == BotState::Waiting)
			.count();
		let news = bots.iter().any(|bot| bot.state == BotState::News);
		let tail = match (waiting, news) {
			(0, false) => None,
			(0, true) => Some(dot(theme.accent, 7.)),
			(count, _) => Some(
				div()
					.tabular()
					.small()
					.text_color(theme.warn_ink)
					.child(count.to_string()),
			),
		};
		let faces = bots.iter().take(4).map(|bot| look::bot(bot, 18., false));
		self.stop("all-bots", text::see_all(cx), look, cx)
			.flex()
			.items_center()
			.gap(px(8.))
			.h(px(32.))
			.pl(px(10.))
			.pr(px(9.))
			.rounded(px(8.))
			.bg(theme.fill_2)
			.weight(500.)
			.hover(|style| style.bg(theme.fill_3))
			.child(text::see_all(cx))
			.children(tail)
			.child(
				div()
					.ml_auto()
					.flex()
					.items_center()
					.gap(px(3.))
					.children(faces),
			)
			.child(icon(IconName::ChevronRight).size(12.).color(theme.text_2))
	}

	fn add_first(&self, look: Look, cx: &mut Context<Self>) -> Stateful<Div> {
		let theme = cx.theme();
		self.stop("add-first", text::add_first(cx), look, cx)
			.flex()
			.items_center()
			.gap(px(8.))
			.h(px(36.))
			.px(px(8.))
			.rounded(px(8.))
			.border_1()
			.border_dashed()
			.border_color(theme.line_3)
			.text_color(theme.text_2)
			.hover(|style| style.bg(theme.fill_1).text_color(theme.text_1))
			.child(icon(IconName::Plus).size(13.))
			.child(text::add_first(cx))
	}

	/// The way in to the settings, at the bottom of either column.
	pub fn settings_row(state: &Entity<AppState>, cx: &App) -> impl IntoElement + use<> {
		let theme = cx.theme();
		let state = state.read(cx);
		// What goes behind the window is one of the settings.
		let lit = matches!(state.layer, Some(Layer::Settings(_)))
			|| state.behind.is_choosing()
			|| state.screen == Screen::Backgrounds;
		div()
			.flex_none()
			.mt(px(6.))
			.pt(px(6.))
			.border_t_1()
			.border_color(theme.line_1)
			.child(
				div()
					.id("settings")
					.role(Role::Button)
					.aria_label(text::settings(cx))
					.tab_index(0)
					.flex()
					.items_center()
					.gap(px(11.))
					.h(px(28.))
					.pl(px(9.))
					.pr(px(8.))
					.rounded(px(7.))
					.text_color(theme.text_2)
					.when(lit, |row| row.bg(theme.fill_3).text_color(theme.text_1))
					.hover(|style| {
						style
							.bg(if lit { theme.fill_3 } else { theme.fill_1 })
							.text_color(theme.text_1)
					})
					.child(icon(IconName::Settings).color(theme.text_3))
					.child(text::settings(cx))
					.child(kbd(keys::name(&OpenSettings, cx), cx).ml_auto())
					.on_click(|_, window, cx| window.dispatch_action(Box::new(OpenSettings), cx)),
			)
	}
}

/// How a row shows beyond what it is of.
#[derive(Clone, Copy)]
struct Look {
	ix: usize,
	/// The keyboard is on it or inside it.
	active: bool,
	ring: bool,
}

impl Render for Sidebar {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		// With nothing waiting, the card takes what the rows leave, which a list can't do.
		let rows = if matches!(self.lines.first(), Some(line) if matches!(line.row, Row::NothingWaits))
		{
			let lines: Vec<_> = (0..self.lines.len())
				.map(|ix| self.row(ix, window, cx))
				.collect();
			div()
				.id("nothing-waits")
				.flex_1()
				.min_h_0()
				.flex()
				.flex_col()
				.overflow_y_scroll()
				.track_scroll(&self.scroll)
				.children(lines)
				.into_any_element()
		} else {
			list(
				self.list.clone(),
				cx.processor(|this, ix, window, cx| this.row(ix, window, cx)),
			)
			.flex_1()
			.min_h_0()
			.into_any_element()
		};
		let this = cx.weak_entity();
		// A project that starts has nothing to choose among.
		let filters = self.filter != Filter::All || self.world.tasks().next().is_some();
		let section = self.drawn.section;
		let ring = cx.theme().line_1;
		div()
			.size_full()
			.flex()
			.flex_col()
			.map(|bar| match section {
				true => bar.p(px(10.)).rounded(px(14.)).shadow(edge(ring)),
				false => bar.pl(px(8.)).pr(px(4.)).pb(px(6.)),
			})
			.when(!section, |bar| {
				bar.child(self.head(window, cx)).child(self.start_row(cx))
			})
			.when(filters, |bar| bar.child(self.filters(cx)))
			.child(
				div()
					.id("rows")
					.role(Role::Tree)
					.aria_label(text::projects(cx))
					.track_focus(&self.focus)
					.tab_index(0)
					.flex_1()
					.min_h_0()
					.flex()
					.flex_col()
					.on_key_down(cx.listener(Self::on_key))
					.on_drag_move::<Dragged>(cx.listener(Self::on_drag))
					.on_drop::<Dragged>(cx.listener(Self::on_drop))
					.child(rows)
					.child(
						canvas(
							move |_, _, cx| {
								let give = move |cx: &mut App| {
									this.update(cx, |this, cx| this.give(cx)).ok();
								};
								cx.defer(give);
							},
							|_, _, _, _| {},
						)
						.absolute(),
					),
			)
			.children(Self::failed_notice(&self.state, cx))
			.children(self.undo_notice(cx))
			.children(Self::silent_notice(&self.state, cx))
			.children(self.release_notice(cx))
			.when(!section, |bar| {
				bar.child(Self::settings_row(&self.state, cx))
			})
	}
}

#[cfg(feature = "sample")]
impl Sidebar {
	pub fn draw_section(&mut self) {
		self.drawn.section = true;
	}

	pub fn draw_bare(&mut self) {
		self.drawn.bare = true;
	}

	pub fn draw_hovered(&mut self, task: TaskId) {
		self.drawn.hovered = Some(task);
	}
}

fn is_working(task: &Task) -> bool {
	matches!(task.state, TaskState::Working { .. })
}

/// What a task needs or is doing, in a few words. A finished one says nothing.
pub fn task_note(state: &TaskState, cx: &App) -> Option<String> {
	let note = match state {
		// Starting, or writing what it is about to say, has nothing to tell.
		TaskState::Working { doing } if doing.is_empty() => text::working(cx),
		TaskState::Working { doing } => return Some(doing.clone()),
		TaskState::Waiting(Need::Answer) => text::needs_answer(cx),
		TaskState::Waiting(Need::Plan) => text::needs_plan(cx),
		TaskState::Waiting(Need::Review { question: false }) => text::needs_review(cx),
		TaskState::Waiting(Need::Review { question: true }) => text::needs_review_and_answer(cx),
		TaskState::Paused => text::paused(cx),
		TaskState::Sent => text::sent(cx),
		TaskState::Done => return None,
	};
	Some(note.to_owned())
}

fn time(text: String, cx: &App) -> Div {
	div()
		.flex_none()
		.tabular()
		.small()
		.text_color(cx.theme().text_3)
		.child(text)
}
