//! What is left of each account and where the tokens have gone.

use std::sync::Arc;

use astreo_engine::{
	AccountUse, Agent, Command, Service, Spender, SpenderTokens, Usage,
	agent::Window as Left,
	project::{AgentTokens, Day, DayTotals, Period, day_of},
	runs_out,
};
use astreo_ui::{ActiveTheme, TextExt, agent_mark, card, edge, hint, legend, segmented, tile};
use gpui::{
	AnyElement, App, Context, Div, Entity, Hsla, Render, Role, SharedString, Subscription, Window,
	div, prelude::*, px, relative,
};

use super::{general::capitalised, page};
use crate::{
	AppState, Changed, ProjectPage, Screen, look,
	screens::project::summary::{agent_color, groups::groups, heading, quiet, token_chart},
	text::{project, settings as words, time, usage as text},
};

pub(super) const BUILT: bool = true;

/// How many have a row of their own before the rest is added up.
const ROWS: usize = 6;
const PERIODS: [Period; 3] = [Period::Week, Period::Month, Period::All];

pub(super) struct UsagePage {
	state: Entity<AppState>,
	period: Period,
	/// The last answer. It stays while another period is being read.
	shown: Option<Arc<Usage>>,
	every_row: bool,
	_subscription: Subscription,
}

/// A project or a bot, with what it spent.
struct Row {
	name: SharedString,
	look: AnyElement,
	opens: Screen,
	tokens: Vec<AgentTokens>,
}

fn total(tokens: &[AgentTokens]) -> u64 {
	tokens.iter().map(|used| used.tokens).sum()
}

impl UsagePage {
	pub(super) fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
		let subscription = cx.subscribe(&state, |this, state, event, cx| match event {
			Changed::Usage => {
				if let Some(usage) = state.read(cx).usage(this.period) {
					this.shown = Some(usage);
				}
				cx.notify();
			}
			Changed::Time => {
				// The days of the chart end in another one.
				let today = day_of(state.read(cx).now);
				if this.shown.as_ref().is_some_and(|shown| shown.to != today) {
					this.ask(cx);
				}
				cx.notify();
			}
			Changed::Settings | Changed::Computer | Changed::World => cx.notify(),
			_ => {}
		});
		let period = Period::Month;
		let this = Self {
			shown: state.read(cx).usage(period),
			state,
			period,
			every_row: false,
			_subscription: subscription,
		};
		this.ask(cx);
		this
	}

	fn ask(&self, cx: &App) {
		self.state.read(cx).send(Command::OpenUsage(self.period));
	}

	fn choose(&mut self, period: Period, cx: &mut Context<Self>) {
		self.period = period;
		if let Some(usage) = self.state.read(cx).usage(period) {
			self.shown = Some(usage);
		}
		self.ask(cx);
		cx.notify();
	}

	/// The agents of this computer, with what is known of the account of each one.
	fn accounts(&self, cx: &App) -> Option<Div> {
		let state = self.state.read(cx);
		let sections: Vec<_> = state
			.computer
			.programs
			.iter()
			.filter_map(|program| {
				let service = match program.agent {
					Agent::Claude => Service::Claude,
					Agent::Codex => Service::Codex,
					// It does not work here yet.
					Agent::Cursor => return None,
				};
				let accounts = &state.computer.accounts;
				let account = accounts.iter().find(|account| account.service == service);
				let plan = account.and_then(|account| account.plan.as_deref());
				let known = state.accounts.iter().find(|it| it.agent == program.agent);
				let known = known.filter(|it| it.quota.hours.or(it.quota.week).is_some());
				(plan.is_some() || known.is_some()).then_some((program.agent, plan, known))
			})
			.collect();
		let alone = sections.len() == 1;
		let sections = sections.into_iter().enumerate();
		let sections: Vec<_> = sections
			.flat_map(|(ix, (agent, plan, known))| {
				let line = (ix > 0).then(|| div().flex_none().w(px(1.)).bg(cx.theme().line_1));
				let section = self.account(agent, plan, known, alone, cx);
				[line, Some(section)].into_iter().flatten()
			})
			.collect();
		(!sections.is_empty()).then(|| card(cx).flex_none().flex().children(sections))
	}

	/// With `alone` it has the whole card, and its windows are side by side.
	fn account(
		&self,
		agent: Agent,
		plan: Option<&str>,
		known: Option<&AccountUse>,
		alone: bool,
		cx: &App,
	) -> Div {
		let theme = cx.theme();
		let name = look::agent_name(agent);
		let windows = known.map_or_else(Vec::new, |known| self.windows(known, alone, cx));
		let plan = plan.map(|plan| {
			div()
				.when(!alone, |plan| plan.small())
				.min_w_0()
				.truncate()
				.text_color(theme.text_3)
				.child(capitalised(plan))
		});
		let head = div()
			.flex()
			.items_center()
			.gap(px(9.))
			.h(px(20.))
			.child(agent_mark(look::mark(agent), 16., false, cx))
			.child(
				div()
					.when(alone, |name| name.type_size(14., 20.))
					.weight(600.)
					.child(name),
			)
			.children(plan);
		let body = div().flex().map(|body| match alone {
			true => body.gap(px(36.)).mt(px(14.)),
			false => body.flex_col().gap(px(13.)).mt(px(10.)),
		});
		let windows = windows.into_iter().map(|window| {
			div()
				.when(alone, |place| place.flex_1().min_w_0())
				.child(window)
		});
		let has_windows = windows.len() > 0;
		div()
			.flex_1()
			.min_w_0()
			.map(|section| match alone {
				true => section.px(px(18.)).pt(px(16.)).pb(px(18.)),
				false => section.px(px(16.)).pt(px(12.)).pb(px(16.)),
			})
			.child(head)
			.when(has_windows, |section| section.child(body.children(windows)))
	}

	fn windows(&self, known: &AccountUse, alone: bool, cx: &App) -> Vec<AnyElement> {
		let theme = cx.theme();
		let state = self.state.read(cx);
		let (now, caps) = (state.now, state.settings.caps.week(known.agent));
		let calm = (theme.text_1, theme.text_2);
		let warned = (theme.warn_ink, theme.warn);
		let spent = (theme.bad_ink, theme.bad);
		let hours = known.quota.hours.map(|hours| {
			let back = hours.renews_at.map(|at| text::hour(at, cx).when);
			let note = back.map(|when| (text::comes_back(&when, cx), theme.text_3));
			let inks = if hours.used >= 100. { spent } else { calm };
			(text::five_hours(cx), hours, note, inks)
		});
		let week = known.quota.week.map(|week| {
			let back = week.renews_at.map(|at| text::moment(at, now, cx));
			let short = runs_out(&week, caps.stop, now).map(|at| text::moment(at, now, cx));
			let (note, inks) = if known.stopped {
				let words = match back {
					Some(at) => text::stopped_until(&at.until, cx),
					None => text::stopped(cx).to_owned(),
				};
				(Some((words, theme.bad_ink)), spent)
			} else if let Some(at) = short {
				let words = text::lasts_until(&at.until, cx);
				(Some((words, theme.warn_ink)), warned)
			} else {
				let inks = if week.used >= caps.warn.into() {
					warned
				} else {
					calm
				};
				let note = back.map(|at| (text::comes_back(&at.when, cx), theme.text_3));
				(note, inks)
			};
			(text::week(cx), week, note, inks)
		});
		let windows = hours.into_iter().chain(week);
		let windows = windows.map(|(name, left, note, inks)| {
			let row = window(known.agent, name, &left, note, inks, alone, cx);
			match text::said_ago(left.seen_at, now, cx) {
				Some(ago) => hint((name, 10 + known.agent as usize), ago)
					.child(row)
					.into_any_element(),
				None => row.into_any_element(),
			}
		});
		windows.collect()
	}

	fn spent(&self, usage: &Usage, under_card: bool, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let (spent, started) = (usage.total(), usage.started);
		let what = if started {
			text::in_period(usage.period, cx)
		} else {
			text::tokens(cx).to_owned()
		};
		let this = cx.entity();
		let periods = started.then(|| {
			let names = PERIODS.map(|period| {
				let name = match period {
					Period::Week => project::week(cx),
					Period::Month => project::month(cx),
					Period::All => project::all(cx),
				};
				(period, name.into(), None)
			});
			let choose = move |period, _: &mut Window, cx: &mut App| {
				this.update(cx, |this, cx| this.choose(period, cx));
			};
			segmented("period", text::how_long(cx), names, self.period, choose, cx)
		});
		// Of one agent alone it would say the same as the total.
		let legends = usage.tokens.iter().filter(|_| usage.tokens.len() > 1);
		let legends = legends.map(|used| {
			let figure = text::count(used.tokens, cx).into();
			let name = look::agent_name(used.agent);
			legend(agent_color(used.agent, cx), name, Some(figure), cx)
		});
		let (above, below) = if started { (26., 24.) } else { (30., 30.) };
		div()
			.flex_none()
			.flex()
			.flex_wrap()
			.items_end()
			.gap_y(px(10.))
			.when(under_card, |row| row.mt(px(above)))
			.mb(px(below))
			.child(
				div()
					.child(
						div()
							.type_size(30., 34.)
							.weight(600.)
							.whitespace_nowrap()
							.map(|total| match spent {
								0 => total.text_color(theme.text_3),
								_ => total.tabular(),
							})
							.child(text::count(spent, cx)),
					)
					.child(
						div()
							.mt(px(1.))
							.type_size(13., 18.)
							.text_color(theme.text_3)
							.child(what),
					),
			)
			.child(
				div()
					.ml_auto()
					.flex()
					.items_center()
					.gap(px(18.))
					.children(legends)
					.children(periods),
			)
	}

	fn rows(&self, usage: &Usage, cx: &App) -> [Vec<Row>; 2] {
		let world = &self.state.read(cx).world;
		let (mut projects, mut bots) = (Vec::new(), Vec::new());
		for SpenderTokens { spender, tokens } in &usage.spenders {
			match spender {
				Spender::Project(id) => projects.extend(world.project(*id).map(|project| Row {
					name: project.name.clone().into(),
					look: tile(look::tile(project.look), 18.).into_any_element(),
					opens: Screen::Project(*id, ProjectPage::Summary),
					tokens: tokens.clone(),
				})),
				Spender::Bot(id) => bots.extend(world.bot(*id).map(|bot| Row {
					name: bot.name.clone().into(),
					look: look::bot(bot, 18., true).into_any_element(),
					opens: Screen::Bot(*id),
					tokens: tokens.clone(),
				})),
			}
		}
		[projects, bots]
	}

	fn spenders(&self, usage: &Usage, cx: &mut Context<Self>) -> Option<Div> {
		let columns = self.rows(usage, cx);
		let totals = columns.iter().flatten().map(|row| total(&row.tokens));
		let most = totals.max()? as f32;
		let alone = columns.iter().filter(|rows| !rows.is_empty()).count() == 1;
		let names = [text::projects(cx), text::bots(cx)];
		let columns: Vec<_> = names
			.into_iter()
			.zip(columns)
			.filter(|(_, rows)| !rows.is_empty())
			.map(|(name, rows)| self.column(name, rows, most, alone, cx))
			.collect();
		Some(
			div()
				.flex_none()
				.flex()
				.gap(px(44.))
				.mt(px(18.))
				.children(columns),
		)
	}

	fn column(
		&self,
		name: &'static str,
		mut rows: Vec<Row>,
		most: f32,
		alone: bool,
		cx: &mut Context<Self>,
	) -> Div {
		let theme = cx.theme();
		let all: u64 = rows.iter().map(|row| total(&row.tokens)).sum();
		// One more row takes the same room as saying that there is one more.
		let rest = if self.every_row || rows.len() <= ROWS + 1 {
			Vec::new()
		} else {
			rows.split_off(ROWS)
		};
		let sizes = Sizes {
			name: if alone { 160. } else { 72. },
			value: if most < 1e8 { 48. } else { 58. },
			most,
		};
		let state = &self.state;
		let rows = rows.into_iter().enumerate().map(|(ix, row)| {
			let (state, opens) = (state.clone(), row.opens);
			let tokens = text::count(total(&row.tokens), cx);
			let said = text::spent_by(&row.name, &tokens, cx);
			row_of(row.look, row.name, &row.tokens, tokens, sizes, cx)
				.id((name, ix))
				.role(Role::Link)
				.aria_label(said)
				.tab_index(0)
				.rounded(px(7.))
				.cursor_pointer()
				.hover(|style| style.bg(theme.fill_1))
				.focus_visible(|style| style.shadow(edge(theme.accent)))
				.on_click(move |_, _, cx| {
					state.update(cx, |state, cx| {
						state.show_layer(None, cx);
						state.open(opens, cx);
					});
				})
		});
		let rows: Vec<_> = rows.collect();
		let others = (!rest.is_empty()).then(|| {
			let mut tokens: Vec<AgentTokens> = Vec::new();
			for used in rest.iter().flat_map(|row| &row.tokens) {
				match tokens.iter_mut().find(|known| known.agent == used.agent) {
					Some(known) => known.tokens += used.tokens,
					None => tokens.push(*used),
				}
			}
			tokens.sort_by_key(|used| used.agent as u8);
			let (words, spent) = (
				SharedString::from(text::others(rest.len(), cx)),
				text::count(total(&tokens), cx),
			);
			let sizes = Sizes {
				most: most.max(total(&tokens) as f32),
				..sizes
			};
			row_of(
				div().into_any_element(),
				words.clone(),
				&tokens,
				spent,
				sizes,
				cx,
			)
			.id((name, ROWS))
			.role(Role::Button)
			.aria_label(words)
			.tab_index(0)
			.rounded(px(7.))
			.cursor_pointer()
			.hover(|style| style.bg(theme.fill_1))
			.focus_visible(|style| style.shadow(edge(theme.accent)))
			.on_click(cx.listener(|this, _, _, cx| {
				this.every_row = true;
				cx.notify();
			}))
		});
		div()
			.flex_1()
			.min_w_0()
			.child(
				div()
					.flex()
					.items_baseline()
					.mb(px(5.))
					.child(heading(name))
					.child(
						div()
							.ml_auto()
							.tabular()
							.line_height(px(18.))
							.text_color(theme.text_3)
							.child(text::count(all, cx)),
					),
			)
			.children(rows)
			.children(others)
	}
}

/// A window of an account: what is gone of it and when it is whole again. `inks` are of its figure
/// and of its bar.
fn window(
	agent: Agent,
	name: &'static str,
	left: &Left,
	note: Option<(String, Hsla)>,
	inks: (Hsla, Hsla),
	alone: bool,
	cx: &App,
) -> Div {
	let theme = cx.theme();
	let used = left.used.clamp(0., 100.);
	let percent = text::percent(left.used, cx);
	let is_new = used < 1.;
	let figure = div()
		.ml_auto()
		.flex_none()
		.weight(600.)
		.map(|figure| match is_new {
			true => figure.text_color(theme.text_3),
			false => figure.tabular().text_color(inks.0),
		})
		.child(percent.clone());
	div()
		.child(
			div()
				.flex()
				.items_baseline()
				.gap(px(8.))
				// The note, which is smaller, stands on the same line and takes it down a little.
				.h(px(if alone { 18. } else { 18.5 }))
				.line_height(px(18.))
				.whitespace_nowrap()
				.child(div().flex_none().weight(500.).child(name))
				// What is whole has nothing to come back.
				.children(note.filter(|_| !is_new).map(|(words, ink)| {
					div()
						.small()
						.min_w_0()
						.truncate()
						.text_color(ink)
						.child(words)
				}))
				.child(figure),
		)
		.child(
			div()
				.id((name, agent as usize))
				.role(Role::Meter)
				.aria_label(text::spent_of(name, &percent, cx))
				.h(px(4.))
				.mt(px(if alone { 7. } else { 6. }))
				.rounded(px(2.))
				.overflow_hidden()
				.bg(theme.fill_3)
				.when(!is_new, |track| {
					track.child(
						div()
							.h_full()
							.w(relative(used / 100.))
							.rounded(px(2.))
							.bg(inks.1),
					)
				}),
		)
}

#[derive(Clone, Copy)]
struct Sizes {
	name: f32,
	value: f32,
	/// The tokens of the longest bar.
	most: f32,
}

/// Who spent and how much, as a part of who spent most.
fn row_of(
	look: AnyElement,
	name: SharedString,
	tokens: &[AgentTokens],
	spent: String,
	sizes: Sizes,
	cx: &App,
) -> Div {
	let used: Vec<_> = tokens.iter().filter(|used| used.tokens > 0).collect();
	let count = used.len();
	let pieces = used.into_iter().enumerate().map(|(ix, used)| {
		div()
			.w(relative(used.tokens as f32 / sizes.most))
			// What is not zero is seen.
			.min_w(px(2.))
			.when(ix > 0, |piece| piece.ml(px(2.)))
			.when(ix + 1 == count, |piece| piece.rounded_r(px(3.)))
			.bg(agent_color(used.agent, cx))
	});
	div()
		.flex()
		.items_center()
		.gap(px(9.))
		.h(px(30.))
		.mx(px(-8.))
		.px(px(8.))
		.child(
			div()
				.flex_none()
				.w(px(20.))
				.flex()
				.justify_center()
				.child(look),
		)
		.child(div().flex_none().w(px(sizes.name)).truncate().child(name))
		.child(div().flex_1().min_w_0().h(px(8.)).flex().children(pieces))
		.child(
			div()
				.flex_none()
				.flex()
				.justify_end()
				.w(px(sizes.value))
				.tabular()
				.whitespace_nowrap()
				.text_color(cx.theme().text_2)
				.child(spent),
		)
}

fn chart(usage: &Usage, cx: &App) -> Div {
	let days = usage.days.iter().map(|day| DayTotals {
		day: day.day,
		tokens: day.tokens.clone(),
		added: 0,
		removed: 0,
	});
	let (unit, groups) = groups(&days.collect::<Vec<_>>());
	let nothing = usage.total() == 0;
	// With nothing it is an invitation, which has more air.
	let (height, below) = if usage.started {
		(180., 24.)
	} else {
		(240., 26.)
	};
	let chart = token_chart(unit, if usage.started { &groups } else { &[] }, 3, 5e6, cx)
		.height(height)
		.thickness(0.64, 20., 3.);
	let chart = match (usage.started, nothing) {
		(true, false) => chart,
		(true, true) => chart.child(quiet(project::nothing_these_days(cx), cx)),
		(false, _) => chart
			.spread(days_to_come(usage.to, cx))
			.child(quiet(project::first_bar(cx), cx)),
	};
	div().flex_none().ml(px(44.)).mb(px(below)).child(chart)
}

/// The month that starts today.
fn days_to_come(today: Day, cx: &App) -> impl Iterator<Item = SharedString> {
	[0, 6, 13, 20, 29].into_iter().filter_map(move |far| {
		let day = today.iter_days().nth(far)?;
		Some(match far {
			0 => project::today(cx).into(),
			_ => time::short_day(&day, cx).into(),
		})
	})
}

impl Render for UsagePage {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let accounts = self.accounts(cx);
		let shown = self.shown.clone();
		let has_accounts = accounts.is_some();
		let page = page(words::usage(cx)).gap(0.).children(accounts);
		let Some(usage) = shown else {
			return page;
		};
		page.child(self.spent(&usage, has_accounts, cx))
			.child(chart(&usage, cx))
			.children(self.spenders(&usage, cx))
	}
}
