//! What a project has used and what came of it.

pub(crate) mod groups;
mod table;

use std::sync::Arc;

use astreo_engine::{
	Command, ProjectId,
	project::{Period, Summary, TaskTokens},
};
use astreo_ui::{
	ActiveTheme, BarChart, ButtonKind, ChartBar, HintAlign, HintSide, IconName, TextExt,
	agent_mark, bar_chart, button, chart_step, icon_button, legend, pane, segmented, share_bar,
};
use gpui::{
	AnyElement, App, Context, Div, Entity, Hsla, Render, Role, ScrollHandle, SharedString,
	Subscription, UniformListScrollHandle, Window, div, prelude::*, px, relative,
};

use self::groups::{Group, LINE_STEPS, Unit, groups, line_steps};
use super::project_bar;
use crate::{
	AppState, Changed, Screen,
	chrome::panes,
	look,
	state::ProjectPage,
	text::{common, project as text},
};

/// How many tasks have a bar of their own before the rest is added up.
const TASKS: usize = 6;
/// The scale of the tokens has this many steps at most.
const TOKEN_STEPS: u32 = 5;

pub struct SummaryScreen {
	project: ProjectId,
	state: Entity<AppState>,
	period: Period,
	/// The last answer. It stays while another period is being read.
	shown: Option<Arc<Summary>>,
	as_table: bool,
	every_task: bool,
	scroll: ScrollHandle,
	rows: UniformListScrollHandle,
	_subscription: Subscription,
}

impl SummaryScreen {
	pub fn new(
		project: ProjectId,
		state: Entity<AppState>,
		_: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let subscription = cx.subscribe(&state, |this, state, event, cx| match event {
			Changed::Screen => {
				let screen = Screen::Project(this.project, ProjectPage::Summary);
				if state.read(cx).screen == screen {
					this.ask(cx);
				}
			}
			Changed::Summary(project) if *project == this.project => {
				this.take(cx);
				cx.notify();
			}
			Changed::TasksPage(project) if *project == this.project => cx.notify(),
			Changed::World | Changed::Settings => cx.notify(),
			_ => {}
		});
		let mut this = Self {
			project,
			state,
			period: Period::default(),
			shown: None,
			as_table: false,
			every_task: false,
			scroll: ScrollHandle::new(),
			rows: UniformListScrollHandle::new(),
			_subscription: subscription,
		};
		this.take(cx);
		this.ask(cx);
		this
	}

	fn ask(&self, cx: &App) {
		self.state.read(cx).send(Command::OpenSummary {
			project: self.project,
			period: self.period,
		});
	}

	fn take(&mut self, cx: &App) {
		if let Some(summary) = self.state.read(cx).summary(self.project, self.period) {
			self.shown = Some(summary);
		}
	}

	fn choose(&mut self, period: Period, cx: &mut Context<Self>) {
		if self.period != period {
			self.period = period;
			self.take(cx);
			self.ask(cx);
			cx.notify();
		}
	}

	fn new_task(&self, cx: &mut App) {
		let tasks = Screen::Project(self.project, ProjectPage::Tasks);
		self.state.update(cx, |state, cx| state.open(tasks, cx));
	}

	/// The first days, before anything has been spent: what will be here, and the way to start.
	fn nothing_yet(&self, summary: &Summary, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		const MILLION: f32 = 1_000_000.;
		let days = [0, 7, 14, 21, 30].map(|ahead| {
			let name = match summary.to.iter_days().nth(ahead) {
				Some(day) if ahead > 0 => text::short_day(day, cx),
				_ => text::today(cx).to_owned(),
			};
			SharedString::from(name)
		});
		let chart = (0..=3)
			.fold(
				bar_chart("tokens", text::tokens_spent(cx))
					.height(300.)
					.scale(0., 3. * MILLION, 0.),
				|chart, step| {
					let value = step as f32 * MILLION;
					chart.line(value, text::round_tokens(value, cx))
				},
			)
			.spread(days)
			.child(quiet(text::first_bar(cx), cx))
			.child(
				button("new-task", text::new_task(cx))
					.kind(ButtonKind::Main)
					.height(32.)
					.padding(14.)
					.corner(9.)
					.on_click(cx.listener(|this, _, _, cx| this.new_task(cx))),
			);
		let zero = || figure_value(div().text_color(theme.text_3).child("0"));
		div()
			.flex()
			.flex_col()
			.child(
				div()
					.flex_none()
					.pt(px(24.))
					.px(px(24.))
					.pb(px(18.))
					.child(heading(text::tokens_spent(cx)))
					.child(
						total()
							.mt(px(4.))
							.mb(px(30.))
							.text_color(theme.text_3)
							.child("0"),
					)
					.child(div().ml(px(44.)).mb(px(26.)).child(chart)),
			)
			.child(figures(
				[
					(text::tasks_finished(cx), zero(), None),
					(text::work_hours(cx), zero(), None),
					(text::lines_of_code(cx), zero(), None),
				],
				cx,
			))
	}

	fn head(&self, summary: &Summary, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let periods = [
			(Period::Week, text::week(cx)),
			(Period::Month, text::month(cx)),
			(Period::All, text::all(cx)),
		]
		.map(|(period, name)| (period, name.into(), None));
		let this = cx.entity();
		let name = if self.as_table {
			text::as_charts(cx)
		} else {
			text::as_table(cx)
		};
		div()
			.flex_none()
			.flex()
			.items_center()
			.gap(px(12.))
			.h(px(52.))
			.pl(px(24.))
			.pr(px(14.))
			.child(div().flex_none().w(px(220.)).child(segmented(
				"period",
				text::since_when(cx),
				periods,
				self.period,
				move |period, _, cx| this.update(cx, |this, cx| this.choose(period, cx)),
				cx,
			)))
			.child(
				div()
					.min_w_0()
					.truncate()
					.text_color(theme.text_3)
					.child(text::range(summary.from, summary.to, cx)),
			)
			.child(
				div().ml_auto().flex_none().child(
					icon_button("as-table", IconName::Rows, name)
						.size(28., 14.)
						.selected(self.as_table)
						.hint(HintSide::Below, HintAlign::Right)
						.on_click(cx.listener(|this, _, _, cx| {
							this.as_table = !this.as_table;
							cx.notify();
						})),
				),
			)
	}

	fn charts(&self, summary: &Summary, cx: &mut Context<Self>) -> Div {
		let (unit, groups) = groups(&summary.days);
		div()
			.flex()
			.flex_col()
			.child(self.tokens(summary, unit, &groups, cx))
			.child(results(summary, cx))
			.child(
				div()
					.flex_1()
					.flex()
					.child(self.by_task(summary, cx))
					.child(lines(summary, unit, &groups, cx)),
			)
	}

	fn tokens(
		&self,
		summary: &Summary,
		unit: Unit,
		groups: &[Group],
		cx: &mut Context<Self>,
	) -> Div {
		let theme = cx.theme();
		let spent = summary.total_tokens();
		let days = summary.days.len() as i64;
		let compared = summary
			.previous_tokens
			.filter(|_| spent > 0)
			.map(|before| text::compared(spent, before, days, cx));
		let legends = summary.tokens.iter().map(|used| {
			legend(
				agent_color(used.agent, cx),
				look::agent_name(used.agent),
				Some(text::tokens(used.tokens, cx).into()),
				cx,
			)
		});
		let chart = token_chart(unit, groups, TOKEN_STEPS, 1_000_000., cx);
		// Nothing in this period is an empty chart; nothing ever is an invitation.
		let chart = chart.when(!summary.started, |chart| {
			chart.child(quiet(text::first_bar(cx), cx)).child(
				button("new-task", text::new_task(cx))
					.kind(ButtonKind::Main)
					.height(32.)
					.padding(14.)
					.corner(9.)
					.on_click(cx.listener(|this, _, _, cx| this.new_task(cx))),
			)
		});
		div()
			.flex_none()
			.pt(px(6.))
			.px(px(24.))
			.pb(px(14.))
			.child(
				div()
					.flex()
					.flex_wrap()
					.items_end()
					.gap_x(px(22.))
					.gap_y(px(8.))
					.mb(px(26.))
					.child(
						div()
							.flex_1()
							.child(heading(text::tokens_spent(cx)))
							.child(
								total()
									.mt(px(4.))
									.when(spent == 0, |total| total.text_color(theme.text_3))
									.child(text::tokens(spent, cx)),
							)
							.children(compared.map(|compared| {
								div()
									.mt(px(2.))
									.line_height(px(18.))
									.whitespace_nowrap()
									.text_color(theme.text_3)
									.child(compared)
							})),
					)
					.children(legends),
			)
			.child(div().ml(px(44.)).mb(px(24.)).child(chart))
	}

	fn by_task(&self, summary: &Summary, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let tasks = &summary.by_task;
		// One more bar takes the same room as saying that there is one more.
		let own = if self.every_task || tasks.len() <= TASKS + 1 {
			tasks.len()
		} else {
			TASKS
		};
		let (own, rest) = tasks.split_at(own);
		let others: u64 = rest.iter().map(|task| task.tokens).sum();
		let most = tasks.first().map_or(1, |task| task.tokens).max(others) as f32;
		let world = self.state.read(cx).world.clone();
		let mut rows: Vec<AnyElement> = own
			.iter()
			.map(|task| {
				let open = world.task(task.task).is_some();
				self.task_row(task, most, open, cx)
			})
			.collect();
		if tasks.is_empty() {
			rows.push(div().text_color(theme.text_3).child("—").into_any_element());
		} else if !rest.is_empty() {
			let name = text::other_tasks(rest.len(), cx);
			let name = self.more("other-tasks", name, true, cx);
			rows.push(share_row(div(), name, others, most, theme.number, cx).into_any_element());
		} else if self.every_task && tasks.len() > TASKS + 1 {
			let fewer = self.more("fewer-tasks", text::see_fewer(cx).to_owned(), false, cx);
			rows.push(
				div()
					.flex()
					.items_center()
					.h(px(33.))
					.pl(px(25.))
					.child(fewer)
					.into_any_element(),
			);
		}
		half()
			.child(heading(text::where_spent(cx)))
			.child(div().mt(px(8.)).pb(px(12.)).children(rows))
	}

	/// Shows the tasks that were added up, or adds them up again.
	fn more(
		&self,
		id: &'static str,
		name: String,
		every: bool,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let theme = cx.theme();
		div()
			.id(id)
			.role(Role::Button)
			.aria_label(name.clone())
			.tab_index(0)
			.min_w_0()
			.truncate()
			.text_color(theme.text_2)
			.hover(|style| style.text_color(theme.text_1))
			.focus_visible(|style| style.text_color(theme.accent_ink))
			.cursor_pointer()
			.child(name)
			.on_click(cx.listener(move |this, _, _, cx| {
				this.every_task = every;
				cx.notify();
			}))
			.into_any_element()
	}

	fn task_row(
		&self,
		task: &TaskTokens,
		most: f32,
		open: bool,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let theme = cx.theme();
		let id = task.task;
		let title: SharedString = task.title.clone().into();
		let name = div()
			.id(("task", id.0 as u64))
			.min_w_0()
			.truncate()
			.child(title.clone())
			// A closed task has nothing to open.
			.when(open, |name| {
				name.role(Role::Link)
					.aria_label(title)
					.tab_index(0)
					.cursor_pointer()
					.hover(|style| style.text_color(theme.accent_ink))
					.focus_visible(|style| style.text_color(theme.accent_ink))
					.on_click(cx.listener(move |this, _, _, cx| {
						this.state
							.update(cx, |state, cx| state.open(Screen::Task(id), cx));
					}))
			});
		let name = div()
			.min_w_0()
			.flex()
			.gap(px(7.))
			.child(name)
			.when(task.discarded, |name| {
				name.child(
					div()
						.flex_none()
						.text_color(theme.text_3)
						.child(text::discarded(cx)),
				)
			})
			.into_any_element();
		let mark = div().child(agent_mark(look::mark(task.agent), 15., false, cx));
		let color = agent_color(task.agent, cx);
		share_row(mark, name, task.tokens, most, color, cx).into_any_element()
	}
}

impl Render for SummaryScreen {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let shown = self.shown.clone();
		let body = shown.map(|summary| {
			if !summary.started && summary.is_empty() {
				return self.page(self.nothing_yet(&summary, cx));
			}
			let head = self.head(&summary, cx);
			let body = if self.as_table {
				table::table(&summary, &self.rows, cx)
			} else {
				let charts = self.charts(&summary, cx);
				self.page(charts)
			};
			div()
				.size_full()
				.flex()
				.flex_col()
				.child(head)
				.child(body)
				.into_any_element()
		});
		div()
			.size_full()
			.flex()
			.flex_col()
			.child(project_bar(
				&self.state,
				self.project,
				ProjectPage::Summary,
				cx,
			))
			.child(panes().child(pane(false, cx).flex_1().children(body)))
	}
}

impl SummaryScreen {
	/// What is under the head. It moves when the window is shorter than it.
	fn page(&self, content: Div) -> AnyElement {
		div()
			.id("summary")
			.flex_1()
			.min_h_0()
			.flex()
			.flex_col()
			.overflow_y_scroll()
			.track_scroll(&self.scroll)
			.child(content.flex_grow(1.).flex_shrink_0())
			.into_any_element()
	}
}

/// What was spent in each group of days, by agent. With nothing to show, its scale goes up by
/// `if_empty`.
pub(crate) fn token_chart(
	unit: Unit,
	groups: &[Group],
	most_steps: u32,
	if_empty: f32,
	cx: &App,
) -> BarChart {
	let most = groups.iter().map(Group::tokens).max().unwrap_or(0) as f32;
	let (step, steps) = if most > 0. {
		let step = chart_step(most, most_steps).max(1.);
		(step, (most / step).ceil().max(1.) as u32)
	} else {
		(if_empty, 3)
	};
	let bars = groups.iter().enumerate().map(|(ix, group)| {
		let used = group.tokens.iter().filter(|used| used.tokens > 0);
		let figures = used.clone().map(|used| {
			let value: SharedString = text::tokens(used.tokens, cx).into();
			let name = look::agent_name(used.agent).into();
			(agent_color(used.agent, cx), value, name)
		});
		let figures: Vec<_> = figures.collect();
		let all = text::tokens(group.tokens(), cx);
		let mut said = text::tokens_said(&group.said(unit, cx), &all, cx);
		for (_, value, name) in &figures {
			said.push_str(&format!(", {name} {value}"));
		}
		ChartBar {
			label: said.into(),
			tick: group.tick(unit, ix, groups.len(), cx),
			title: group.title(unit, cx).into(),
			total: Some(all.into()),
			figures,
			up: used
				.map(|used| (used.tokens as f32, agent_color(used.agent, cx)))
				.collect(),
			down: None,
		}
	});
	(0..=steps)
		.fold(
			bar_chart("tokens", text::tokens_spent(cx)).scale(0., step * steps as f32, 0.),
			|chart, ix| {
				let value = step * ix as f32;
				chart.line(value, text::round_tokens(value, cx))
			},
		)
		.bars(bars)
}

/// The three figures between the charts.
fn results(summary: &Summary, cx: &App) -> Div {
	let theme = cx.theme();
	let finished =
		(summary.finished > 0).then(|| text::without_changes(summary.finished_without_changes, cx));
	let worked = summary.worked.as_secs();
	let per_task = summary.worked_per_task.as_secs();
	let per_task = (per_task > 0).then(|| text::per_task(&common::lasted(per_task, cx), cx));
	let hours = if worked > 0 {
		common::lasted(worked, cx)
	} else {
		"0".to_owned()
	};
	let (changed, files) = match &summary.no_lines {
		// The chart of below says why.
		Some(_) => (div().text_color(theme.text_3).child("—"), None),
		None => {
			let (added, removed) = text::lines_changed(summary.added, summary.removed, cx);
			let changed = div()
				.flex()
				.child(format!("{added} "))
				.child(div().text_color(theme.text_3).child(removed));
			let files = (summary.files > 0).then(|| text::in_files(summary.files, cx));
			(changed, files)
		}
	};
	figures(
		[
			(
				text::tasks_finished(cx),
				figure_value(div().child(text::grouped(summary.finished as u64, cx))),
				finished,
			),
			(
				text::work_time(cx),
				figure_value(div().child(hours)),
				per_task,
			),
			(text::lines_of_code(cx), figure_value(changed), files),
		],
		cx,
	)
}

fn figures(cells: [(&'static str, Div, Option<String>); 3], cx: &App) -> Div {
	let theme = cx.theme();
	let cells = cells
		.into_iter()
		.enumerate()
		.map(|(ix, (name, value, note))| {
			div()
				.flex_none()
				.w(relative(1. / 3.))
				.pt(px(15.))
				.px(px(24.))
				.pb(px(16.))
				.when(ix > 0, |cell| cell.border_l_1().border_color(theme.line_1))
				.child(
					div()
						.line_height(px(18.))
						.truncate()
						.text_color(theme.text_2)
						.child(name),
				)
				.child(value)
				.children(note.map(|note| {
					div()
						.mt(px(1.))
						.line_height(px(18.))
						.truncate()
						.text_color(theme.text_3)
						.child(note)
				}))
		});
	div()
		.flex_none()
		.flex()
		.border_t_1()
		.border_b_1()
		.border_color(theme.line_1)
		.children(cells)
}

fn lines(summary: &Summary, unit: Unit, groups: &[Group], cx: &App) -> Div {
	let theme = cx.theme();
	let name = match unit {
		Unit::Day => text::lines_by_day(cx),
		Unit::Week => text::lines_by_week(cx),
		Unit::Month => text::lines_by_month(cx),
	};
	half()
		.border_l_1()
		.border_color(theme.line_1)
		.child(
			div()
				.flex()
				.flex_wrap()
				.gap_x(px(16.))
				.gap_y(px(4.))
				.child(heading(name).flex_none())
				.when(summary.no_lines.is_none(), |head| {
					head.child(
						div()
							.ml_auto()
							.flex()
							.gap(px(16.))
							.child(legend(theme.ok, text::added(cx), None, cx))
							.child(legend(theme.bad, text::removed(cx), None, cx)),
					)
				}),
		)
		.child(
			div()
				.mt(px(22.))
				.ml(px(44.))
				.mb(px(24.))
				.child(lines_chart(summary, name, unit, groups, cx)),
		)
}

fn lines_chart(
	summary: &Summary,
	name: &'static str,
	unit: Unit,
	groups: &[Group],
	cx: &App,
) -> BarChart {
	let theme = cx.theme();
	let most_added = groups.iter().map(|group| group.added).max().unwrap_or(0);
	let most_removed = groups.iter().map(|group| group.removed).max().unwrap_or(0);
	let (step, down) = line_steps(most_added, most_removed);
	let top = step * LINE_STEPS as f32;
	let bars = groups.iter().enumerate().map(|(ix, group)| {
		let (added, removed) = (
			text::grouped(group.added, cx),
			text::grouped(group.removed, cx),
		);
		ChartBar {
			label: text::lines_said(&group.said(unit, cx), &added, &removed, cx).into(),
			tick: group.tick(unit, ix, groups.len(), cx),
			title: group.title(unit, cx).into(),
			total: None,
			figures: vec![
				(theme.ok, format!("+{added}").into(), text::added(cx).into()),
				(
					theme.bad,
					format!("−{removed}").into(),
					text::removed(cx).into(),
				),
			],
			up: vec![(group.added as f32, theme.ok)],
			down: Some((group.removed as f32, theme.bad)),
		}
	});
	let chart = bar_chart("lines", name)
		.height(186.)
		.scale(-down, top, 11.)
		.thickness(0.6, 20., 3.)
		.line(-down, format!("−{}", text::round_lines(down, cx)))
		.line(0., "0")
		.line(step, format!("+{}", text::round_lines(step, cx)))
		.line(top, format!("+{}", text::round_lines(top, cx)));
	match &summary.no_lines {
		Some(error) => chart.child(quiet(text::lines_problem(error, cx), cx)),
		None => chart.bars(bars),
	}
}

/// A task, or what some tasks add up to, and its part of what was spent.
fn share_row(mark: Div, name: AnyElement, tokens: u64, most: f32, color: Hsla, cx: &App) -> Div {
	div()
		.flex()
		.items_center()
		.gap(px(10.))
		.h(px(33.))
		.child(mark.flex_none().w(px(15.)))
		.child(
			div()
				.flex()
				.flex_shrink(1.)
				.flex_basis(px(232.))
				.min_w(px(90.))
				.child(name),
		)
		.child(
			div()
				.flex_1()
				.min_w(px(40.))
				.child(share_bar(tokens as f32 / most, color)),
		)
		.child(
			div()
				.flex_none()
				.flex()
				.justify_end()
				.w(px(if most < 1e9 { 46. } else { 58. }))
				.tabular()
				.whitespace_nowrap()
				.text_color(cx.theme().text_2)
				.child(text::tokens(tokens, cx)),
		)
}

pub(crate) fn agent_color(agent: astreo_engine::Agent, cx: &App) -> Hsla {
	let theme = cx.theme();
	match agent {
		astreo_engine::Agent::Claude => theme.claude,
		astreo_engine::Agent::Codex => theme.codex,
		astreo_engine::Agent::Cursor => theme.number,
	}
}

/// Said over the lines of a chart, in the place of its bars.
pub(crate) fn quiet(what: &'static str, cx: &App) -> Div {
	let theme = cx.theme();
	div()
		.px(px(14.))
		.py(px(2.))
		.bg(theme.pane)
		.type_size(15., 22.)
		.text_color(theme.text_2)
		.child(what)
}

pub(crate) fn heading(name: &'static str) -> gpui::Stateful<Div> {
	div()
		.id(name)
		.role(Role::Heading)
		.aria_label(name)
		.line_height(px(18.))
		.weight(600.)
		.whitespace_nowrap()
		.child(name)
}

fn total() -> Div {
	div()
		.type_size(48., 54.)
		.weight(600.)
		.letter_spacing(-0.025)
		.whitespace_nowrap()
}

fn figure_value(value: Div) -> Div {
	value
		.mt(px(3.))
		.type_size(24., 30.)
		.weight(600.)
		.letter_spacing(-0.01)
		.whitespace_nowrap()
}

fn half() -> Div {
	div().flex_none().w(relative(0.5)).pt(px(16.)).px(px(24.))
}
