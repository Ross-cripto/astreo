//! The column of projects, with their tasks, and the pinned bots.

use std::{collections::HashSet, sync::Arc};

use astreo_engine::{
	BoardCommand, Bot, BotState, Command, Need, Origin, Project, ProjectId, Task, TaskId, TaskState,
};
use astreo_ui::{
	ActiveTheme, ButtonKind, HintAlign, HintSide, IconName, TextExt, agent_mark, button, dot, icon,
	icon_button, kbd, row_label, segmented, sheen, tile,
};
use gpui::{
	AnyElement, App, Context, Div, Entity, Render, Role, Stateful, Subscription, Window, div,
	prelude::*, px,
};

use crate::{
	AppState, Changed, Screen,
	actions::{NewTask, OpenSettings, Search},
	chrome::{key_name, title_bar, window_buttons},
	look,
	marks::{self, Mark},
	screens::bots::make_new_bot,
	state::{ProjectPage, Side},
	text::{app, common, failure, sidebar as text},
	updates,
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
	fn takes_task(self, task: &Task) -> bool {
		match self {
			Self::All => true,
			Self::YourTurn => matches!(task.state, TaskState::Waiting(_)),
			Self::Working => matches!(task.state, TaskState::Working { .. }),
		}
	}

	fn takes_bot(self, bot: &Bot) -> bool {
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
	_subscription: Subscription,
}

impl Sidebar {
	pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
		let subscription = cx.subscribe(&state, |_, _, event, cx| match event {
			Changed::World | Changed::Screen | Changed::Time | Changed::Failure => cx.notify(),
			Changed::Release | Changed::Background => cx.notify(),
			// Which of the tasks side by side is in focus is on the board.
			Changed::Board => cx.notify(),
			_ => {}
		});
		Self {
			state,
			filter: Filter::default(),
			folded: HashSet::new(),
			_subscription: subscription,
		}
	}

	pub fn set_filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
		self.filter = filter;
		cx.notify();
	}

	fn toggle_fold(&mut self, project: ProjectId, cx: &mut Context<Self>) {
		if !self.folded.remove(&project) {
			self.folded.insert(project);
		}
		cx.notify();
	}

	fn head(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		title_bar("sidebar-bar", window, cx)
			.pl(px(6.))
			.child(window_buttons(cx))
			.child(
				div().ml_auto().child(
					icon_button("hide-sidebar", IconName::Sidebar, text::hide(cx))
						.key(key_name("B"))
						.hint(HintSide::Below, HintAlign::Right)
						.on_click(cx.listener(|this, _, _, cx| {
							this.state.update(cx, |state, cx| state.toggle_sidebar(cx));
						})),
				),
			)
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
					.child(kbd(key_name("N"), cx).ml_auto())
					.on_click(|_, window, cx| window.dispatch_action(Box::new(NewTask), cx)),
			)
			.child(
				icon_button("search", IconName::Search, text::search(cx))
					.size(30., 14.)
					.radius(8.)
					.background(theme.fill_2)
					.key(key_name("K"))
					.hint(HintSide::Below, HintAlign::Right)
					.on_click(|_, window, cx| window.dispatch_action(Box::new(Search), cx)),
			)
	}

	fn filters(&self, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme();
		let world = &self.state.read(cx).world;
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
		.mt(px(8.))
	}

	fn bots(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
		let state = self.state.read(cx);
		let (world, now) = (state.world.clone(), state.now);
		let all = self.filter == Filter::All;
		let bots: Vec<_> = world
			.bots
			.iter()
			.filter(|bot| self.filter.takes_bot(bot))
			.collect();
		if bots.is_empty() {
			return None;
		}
		let (pinned, others): (Vec<_>, Vec<_>) =
			bots.into_iter().partition(|bot| bot.pinned || !all);
		let label = row_label(text::bots(cx), cx).mt(px(6.)).mb(px(1.)).child(
			icon_button("new-bot", IconName::Plus, text::new_bot(cx))
				.size(22., 13.)
				.hint(HintSide::Below, HintAlign::Right)
				.on_click(cx.listener(|this, _, _, cx| {
					make_new_bot(&this.state, cx);
				})),
		);
		Some(
			div()
				.flex_none()
				.flex()
				.flex_col()
				.gap(px(1.))
				.mt(px(2.))
				.child(label)
				.children(pinned.into_iter().map(|bot| self.bot_row(bot, now, cx)))
				.when(all && !others.is_empty(), |bots| {
					bots.child(
						other_bots(&others, cx).on_click(cx.listener(|this, _, _, cx| {
							this.state.update(cx, |state, cx| {
								state.show_side(Side::Bots, cx);
								state.open(Screen::Today, cx);
							});
						})),
					)
				}),
		)
	}

	fn bot_row(
		&self,
		bot: &Arc<Bot>,
		now: std::time::SystemTime,
		cx: &mut Context<Self>,
	) -> Stateful<Div> {
		let id = bot.id;
		let open = self.state.read(cx).screen == Screen::Bot(id);
		let theme = cx.theme();
		let news = bot.state == BotState::News;
		let said = match bot.state {
			BotState::Waiting => theme.warn_ink,
			BotState::News => theme.text_2,
			_ => theme.text_3,
		};
		let last = div()
			.min_w_0()
			.truncate()
			.text_color(said)
			.child(bot.last.clone());
		div()
			.id(("bot-row", bot.id.0 as u64))
			.role(Role::Button)
			.aria_label(bot.name.clone())
			.tab_index(0)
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
			.on_click(cx.listener(move |this, _, _, cx| {
				this.state
					.update(cx, |state, cx| state.open(Screen::Bot(id), cx));
			}))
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
									.when(bot.state == BotState::Paused, |name| {
										name.text_color(theme.text_3)
									})
									.child(bot.name.clone()),
							)
							.child(time(common::ago(bot.changed_at, now, cx), cx)),
					)
					.child(
						div()
							.flex()
							.justify_between()
							.mt(px(1.))
							.text_size(px(12.))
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

	fn project(&self, project: &Arc<Project>, cx: &mut Context<Self>) -> Option<AnyElement> {
		let theme = cx.theme();
		let state = self.state.read(cx);
		let (now, open) = (state.now, state.screen);
		let tasks: Vec<_> = project
			.tasks
			.iter()
			.filter(|task| self.filter.takes_task(task))
			.cloned()
			.collect();
		if self.filter != Filter::All && tasks.is_empty() {
			return None;
		}
		let id = project.id;
		let folded = tasks.is_empty() || self.folded.contains(&id);
		let in_view = self.in_view(cx);
		let has_open = tasks.iter().any(|task| in_view == Some(task.id));
		let selected = matches!(open, Screen::Project(project, _) if project == id);
		let chevron = if folded {
			IconName::ChevronRight
		} else {
			IconName::ChevronDown
		};
		let boxed = (project.origin == Origin::Others).then(|| {
			div()
				.flex()
				.items_center()
				.gap(px(4.))
				.text_size(px(12.))
				.weight(400.)
				.text_color(theme.text_3)
				.child(icon(IconName::Box).size(12.))
				.child(text::boxed(cx))
		});
		let add = div()
			.when(!has_open && !selected, |add| {
				add.opacity(0.)
					.group_hover("project", |style| style.opacity(1.))
			})
			.child(
				icon_button(
					("new-task-in", id.0 as u64),
					IconName::Plus,
					text::new_task_in(&project.name, cx),
				)
				.size(22., 13.)
				.hint(HintSide::Below, HintAlign::Right),
			);
		let head = div()
			.group("project")
			.flex()
			.items_center()
			.h(px(30.))
			.pl(px(6.))
			.pr(px(3.))
			.rounded(px(7.))
			.when(selected, |head| head.bg(theme.fill_3))
			.when(!selected, |head| head.hover(|style| style.bg(theme.fill_2)))
			.child(
				div()
					.id(("project", id.0 as u64))
					.role(Role::Button)
					.aria_label(project.name.clone())
					.aria_expanded(!folded)
					.tab_index(0)
					.flex_1()
					.min_w_0()
					.flex()
					.items_center()
					.gap(px(8.))
					.h(px(30.))
					.weight(600.)
					.child(tile(look::tile(project.look), 20.))
					.child(div().min_w_0().truncate().child(project.name.clone()))
					.when(!project.tasks.is_empty(), |name| {
						name.child(
							div()
								.id(("fold", id.0 as u64))
								.ml(px(-3.))
								.child(icon(chevron).size(12.).color(theme.text_3))
								.on_click(cx.listener(move |this, _, _, cx| {
									cx.stop_propagation();
									this.toggle_fold(id, cx);
								})),
						)
					})
					.children(boxed)
					.on_click(cx.listener(move |this, _, _, cx| {
						let page = Screen::Project(id, ProjectPage::default());
						this.state.update(cx, |state, cx| state.open(page, cx));
					})),
			)
			.child(add);
		let rows = (!folded).then(|| {
			tasks
				.iter()
				.map(|task| self.task_row(task, now, in_view == Some(task.id), cx))
				.collect::<Vec<_>>()
		});
		Some(
			div()
				.flex_none()
				.flex()
				.flex_col()
				.gap(px(1.))
				.child(head)
				.children(marks::mark(Mark::Tasks, id.0, cx).filter(|_| !folded))
				.children(rows.into_iter().flatten())
				.into_any_element(),
		)
	}

	fn task_row(
		&self,
		task: &Arc<Task>,
		now: std::time::SystemTime,
		open: bool,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let theme = cx.theme();
		let id = task.id;
		let working = matches!(task.state, TaskState::Working { .. });
		let quiet = matches!(task.state, TaskState::Done | TaskState::Paused);
		let title_color = if task.state == TaskState::Done && !open {
			theme.text_3
		} else {
			theme.text_1
		};
		let note = task_note(&task.state, cx).map(|note| {
			let line = |color| {
				div()
					.mt(px(1.))
					.truncate()
					.text_size(px(12.))
					.text_color(color)
			};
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
		let close = (!working).then(|| {
			div()
				.absolute()
				.right(px(5.))
				.top(px(3.))
				.opacity(0.)
				.group_hover("task", |style| style.opacity(1.))
				.child(
					icon_button(
						("close-task", id.0 as u64),
						IconName::Check,
						text::close_task(cx),
					)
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
				div()
					.id(("task", id.0 as u64))
					.role(Role::Button)
					.aria_label(task.title.clone())
					.aria_selected(open)
					.tab_index(0)
					.flex()
					.items_start()
					.gap(px(10.))
					.px(px(8.))
					.py(px(6.))
					.rounded(px(7.))
					.when(open, |row| row.bg(theme.fill_3))
					.when(!open, |row| row.hover(|style| style.bg(theme.fill_2)))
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
									.child(
										time(common::ago(task.changed_at, now, cx), cx).when(
											!working,
											|time| {
												time.group_hover("task", |style| style.opacity(0.))
											},
										),
									),
							)
							.children(note),
					)
					.on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
						// With the key of commands, the task goes beside the others.
						let beside = event.modifiers().secondary(cx);
						this.state.update(cx, |state, cx| {
							if beside {
								let command = BoardCommand::ShowBeside(id);
								state.send(Command::Board(command));
								state.open(Screen::Tasks, cx);
							} else {
								state.open(Screen::Task(id), cx);
							}
						});
					})),
			)
			.children(close)
			.into_any_element()
	}

	/// The task whose conversation the person is in.
	fn in_view(&self, cx: &Context<Self>) -> Option<TaskId> {
		let state = self.state.read(cx);
		match state.screen {
			Screen::Task(task) => Some(task),
			Screen::Tasks => state.board.side.in_focus(),
			_ => None,
		}
	}

	fn closed_notice(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
		let theme = cx.theme();
		let task = self.state.read(cx).closed.clone()?;
		Some(
			div()
				.id("closed")
				.role(Role::Status)
				.flex_none()
				.flex()
				.items_center()
				.gap(px(9.))
				.mt(px(6.))
				.mb(px(2.))
				.py(px(8.))
				.pl(px(9.))
				.pr(px(4.))
				.rounded(px(8.))
				.bg(theme.fill_2)
				.child(icon(IconName::Check).color(theme.ok_ink))
				.child(
					div()
						.flex_1()
						.min_w_0()
						.child(div().truncate().child(task.title.clone()))
						.child(
							div()
								.mt(px(1.))
								.text_size(px(12.))
								.text_color(theme.text_3)
								.child(text::closed(cx)),
						),
				)
				.child(
					button("undo-close", text::undo(cx))
						.kind(ButtonKind::Bare)
						.height(24.)
						.on_click(cx.listener(|this, _, _, cx| {
							this.state.update(cx, |state, cx| state.undo_close(cx));
						})),
				),
		)
	}

	/// A newer version is in place. It is there until Astreo starts again.
	fn release_notice(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
		let theme = cx.theme();
		let version = self.state.read(cx).release.clone()?;
		Some(
			div()
				.id("release")
				.role(Role::Status)
				.flex_none()
				.flex()
				.items_center()
				.gap(px(9.))
				.mt(px(6.))
				.mb(px(2.))
				.py(px(8.))
				.pl(px(9.))
				.pr(px(4.))
				.rounded(px(8.))
				.bg(theme.fill_2)
				.child(dot(theme.accent, 7.).mx(px(4.)))
				.child(
					div()
						.flex_1()
						.min_w_0()
						.child(div().truncate().child(app::ready(&version, cx)))
						.child(
							div()
								.mt(px(1.))
								.truncate()
								.text_size(px(12.))
								.text_color(theme.text_3)
								.child(app::ready_when(cx)),
						),
				)
				.child(
					button("restart", app::restart(cx))
						.kind(ButtonKind::Bare)
						.height(24.)
						.on_click(|_, _, cx| updates::restart(cx)),
				),
		)
	}

	/// What did not work, at the bottom of either column.
	pub fn failed_notice(state: &Entity<AppState>, cx: &App) -> Option<impl IntoElement + use<>> {
		let theme = cx.theme();
		let (what, detail) = failure::say(state.read(cx).failure.as_ref()?, cx);
		let state = state.clone();
		Some(
			div()
				.id("failed")
				.role(Role::Alert)
				.flex_none()
				.flex()
				.items_center()
				.gap(px(9.))
				.mt(px(6.))
				.mb(px(2.))
				.py(px(8.))
				.pl(px(9.))
				.pr(px(4.))
				.rounded(px(8.))
				.bg(theme.warn_soft)
				.child(icon(IconName::Warning).color(theme.warn_ink))
				.child(
					div()
						.flex_1()
						.min_w_0()
						.child(what)
						.children(detail.map(|detail| {
							div()
								.mt(px(1.))
								.text_size(px(12.))
								.text_color(theme.text_2)
								.child(detail)
						})),
				)
				.child(
					icon_button("forget-failure", IconName::Close, failure::close(cx))
						.size(24., 12.)
						.hint(HintSide::Above, HintAlign::Right)
						.on_click(move |_, _, cx| {
							state.update(cx, |state, cx| state.forget_failure(cx));
						}),
				),
		)
	}

	/// The way in to the settings, at the bottom of either column.
	pub fn settings_row(state: &Entity<AppState>, cx: &App) -> impl IntoElement + use<> {
		let theme = cx.theme();
		let state = state.read(cx);
		// What goes behind the window is one of the settings.
		let lit = state.behind.is_choosing() || state.screen == Screen::Backgrounds;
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
					.child(kbd(key_name(","), cx).ml_auto())
					.on_click(|_, window, cx| window.dispatch_action(Box::new(OpenSettings), cx)),
			)
	}
}

impl Render for Sidebar {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let world = self.state.read(cx).world.clone();
		let (own, others): (Vec<_>, Vec<_>) = world
			.projects
			.iter()
			.partition(|project| project.origin == Origin::Own);
		let own: Vec<_> = own
			.into_iter()
			.filter_map(|p| self.project(p, cx))
			.collect();
		let others: Vec<_> = others
			.into_iter()
			.filter_map(|p| self.project(p, cx))
			.collect();
		// A project that starts has nothing to choose among.
		let filters = self.filter != Filter::All
			|| world.projects.iter().any(|known| !known.tasks.is_empty());
		let projects = section(text::projects(cx), cx)
			.child(
				icon_button("board", IconName::Board, text::board(cx))
					.size(22., 13.)
					.hint(HintSide::Below, HintAlign::Right)
					.selected(self.state.read(cx).screen == Screen::Board)
					.on_click(cx.listener(|this, _, _, cx| {
						this.state
							.update(cx, |state, cx| state.open(Screen::Board, cx));
					})),
			)
			.child(
				icon_button("add-project", IconName::Plus, text::add_project(cx))
					.size(22., 13.)
					.hint(HintSide::Below, HintAlign::Right)
					.on_click(cx.listener(|this, _, _, cx| {
						this.state.update(cx, |state, cx| state.choose_project(cx));
					})),
			);
		div()
			.size_full()
			.flex()
			.flex_col()
			.pl(px(8.))
			.pr(px(4.))
			.pb(px(6.))
			.child(self.head(window, cx))
			.child(self.start_row(cx))
			.when(filters, |column| column.child(self.filters(cx)))
			.child(
				div()
					.id("projects")
					.flex_1()
					.min_h_0()
					.overflow_y_scroll()
					.flex()
					.flex_col()
					.gap(px(7.))
					.children(self.bots(cx))
					.child(projects)
					.children(own)
					.when(!others.is_empty(), |list| {
						list.child(section(text::of_others(cx), cx))
							.children(others)
					}),
			)
			.children(Self::failed_notice(&self.state, cx))
			.children(self.closed_notice(cx))
			.children(self.release_notice(cx))
			.child(Self::settings_row(&self.state, cx))
	}
}

/// What a task needs or is doing, in a few words. A finished one says nothing.
pub fn task_note(state: &TaskState, cx: &App) -> Option<String> {
	let note = match state {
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

fn section(name: &'static str, cx: &App) -> Div {
	row_label(name, cx)
		.flex_none()
		.gap(px(2.))
		.mt(px(6.))
		.mb(px(-4.))
}

fn time(text: String, cx: &App) -> Div {
	div()
		.flex_none()
		.tabular()
		.text_size(px(12.))
		.text_color(cx.theme().text_3)
		.child(text)
}

/// The way in to the bots that have no row of their own, with their faces.
fn other_bots(bots: &[&Arc<Bot>], cx: &App) -> Stateful<Div> {
	let theme = cx.theme();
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
				.text_size(px(12.))
				.text_color(theme.warn_ink)
				.child(count.to_string()),
		),
	};
	div()
		.id("all-bots")
		.role(Role::Button)
		.aria_label(text::see_all(cx))
		.tab_index(0)
		.flex()
		.items_center()
		.gap(px(8.))
		.h(px(32.))
		.mt(px(4.))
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
				.children(bots.iter().take(4).map(|bot| look::bot(bot, 18., false))),
		)
		.child(icon(IconName::ChevronRight).size(12.).color(theme.text_2))
}
