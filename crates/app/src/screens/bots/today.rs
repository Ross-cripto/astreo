//! What the bots bring today and what they will do next. Before there is any of that, what one
//! could do.

use std::{sync::Arc, time::SystemTime};

use astreo_engine::{
	Bot, BotId, Need, TaskState,
	bots::{BotCommand, Brings, Job, Schedule},
};
use astreo_ui::{
	ActiveTheme, ButtonKind, HintAlign, HintSide, IconName, TextExt, button, icon, icon_button,
	pane, tile,
};
use gpui::{
	App, Context, Div, Entity, Render, Role, SharedString, Stateful, Subscription, Window, div,
	prelude::*, px,
};

use super::{acts, ideas::Ideas, inner_line};
use crate::{
	AppState, Changed, Screen,
	chrome::{panes, top_bar},
	look,
	text::{bots as text, time},
};

pub struct TodayScreen {
	state: Entity<AppState>,
	/// There while the bots have nothing for the person and nothing to do.
	ideas: Option<Entity<Ideas>>,
	_subscriptions: [Subscription; 1],
}

/// A bot with what it came to tell.
type Brought = (Arc<Bot>, Brings);
/// A bot with something it does by itself, and when.
type Coming = (Arc<Bot>, Arc<Job>, SystemTime);

impl TodayScreen {
	pub fn new(state: Entity<AppState>, _: &mut Window, cx: &mut Context<Self>) -> Self {
		let subscription = cx.subscribe(&state, |_, _, event, cx| match event {
			Changed::World | Changed::Bot(_) | Changed::Time => cx.notify(),
			_ => {}
		});
		Self {
			state,
			ideas: None,
			_subscriptions: [subscription],
		}
	}

	fn open_bot(&mut self, bot: BotId, cx: &mut Context<Self>) {
		self.state
			.update(cx, |state, cx| state.open(Screen::Bot(bot), cx));
	}

	/// What waits for an answer goes first, and then the last that came.
	fn brought(&self, cx: &App) -> Vec<Brought> {
		let state = self.state.read(cx);
		let bots = state.world.bots.iter();
		let mut brought: Vec<Brought> = bots
			.filter_map(|bot| Some((bot.clone(), state.inside(bot.id).brings.clone()?)))
			.collect();
		brought
			.sort_by_key(|(_, brings)| (brings.question.is_none(), std::cmp::Reverse(brings.at)));
		brought
	}

	fn coming(&self, cx: &App) -> Vec<Coming> {
		let state = self.state.read(cx);
		let mut coming = Vec::new();
		for bot in &state.world.bots {
			for job in &state.inside(bot.id).jobs {
				if let Some(next) = job.next.filter(|_| job.on) {
					coming.push((bot.clone(), job.clone(), next));
				}
			}
		}
		coming.sort_by_key(|(.., next)| *next);
		coming
	}

	fn card(&self, (bot, brings): &Brought, cx: &mut Context<Self>) -> Div {
		let state = self.state.read(cx);
		let time = text::said_at(brings.at, state.now, cx);
		let tasks: Vec<_> = brings
			.tasks
			.iter()
			.filter_map(|id| {
				let mut projects = state.world.projects.iter();
				projects.find_map(|project| {
					let task = project.tasks.iter().find(|task| task.id == *id)?;
					Some((project.look, task.clone()))
				})
			})
			.collect();
		let theme = cx.theme();
		let id = bot.id;
		let words = div()
			.flex_1()
			.min_w_0()
			.child(
				div()
					.flex()
					.min_h(px(18.5))
					.gap(px(8.))
					.type_size(13., 18.)
					.text_color(theme.text_3)
					.child(
						div()
							.id(("brings-bot", id.0 as u64))
							.role(Role::Link)
							.aria_label(bot.name.clone())
							.tab_index(0)
							.min_w_0()
							.truncate()
							.weight(500.)
							.text_color(theme.text_2)
							.hover(|style| style.text_color(theme.accent_ink))
							.focus_visible(|style| style.text_color(theme.accent_ink))
							.child(bot.name.clone())
							.on_click(cx.listener(move |this, _, _, cx| this.open_bot(id, cx))),
					)
					.child(
						// On the same line as the name, which is bigger.
						div().flex_none().mt(px(0.5)).small().tabular().child(time),
					),
			)
			.child(
				div()
					.mt(px(2.))
					.type_size(16., 22.)
					.weight(500.)
					.child(brings.title.clone()),
			)
			.when(!brings.detail.is_empty(), |words| {
				words.child(
					div()
						.mt(px(2.))
						.type_size(13., 18.)
						.text_color(theme.text_2)
						.child(brings.detail.clone()),
				)
			});
		let rows = tasks.into_iter().map(|(project, task)| {
			let needs = match task.state {
				TaskState::Waiting(Need::Answer) => text::needs_answer(cx),
				TaskState::Waiting(Need::Plan) => text::needs_plan(cx),
				TaskState::Waiting(Need::Review { .. }) => text::needs_review(cx),
				// Only one with something to do in it is brought.
				TaskState::Sent => text::needs_review(cx),
				_ => "",
			};
			let id = task.id;
			div()
				.id(("brings-task", id.0 as u64))
				.role(Role::Link)
				.aria_label(task.title.clone())
				.tab_index(0)
				.flex()
				.items_center()
				.gap(px(10.))
				.h(px(39.))
				.pl(px(74.))
				.pr(px(14.))
				.border_t_1()
				.border_color(theme.line_1)
				.hover(|style| style.bg(theme.fill_1))
				.focus_visible(|style| style.shadow(inner_line(theme.accent, 2.)))
				.child(tile(look::tile(project), 20.))
				.child(div().min_w_0().truncate().child(task.title.clone()))
				.child(
					div()
						.ml_auto()
						.flex_none()
						.text_color(theme.warn_ink)
						.child(needs),
				)
				.child(icon(IconName::ChevronRight).size(12.).color(theme.text_3))
				.on_click(cx.listener(move |this, _, _, cx| {
					this.state
						.update(cx, |state, cx| state.open(Screen::Task(id), cx));
				}))
		});
		let rows: Vec<_> = rows.collect();
		let card = div()
			.rounded(px(14.))
			.bg(theme.card)
			.overflow_hidden()
			.child(
				div()
					.flex()
					.items_center()
					.gap(px(16.))
					.pt(px(15.))
					.pr(px(16.))
					.pb(px(15.))
					.pl(px(18.))
					.child(look::bot(bot, 40., true))
					.child(words)
					.child(self.answers(id, brings, cx)),
			)
			.children(rows);
		edged(card, 14., cx)
	}

	/// Two answers are said from here. With more, or something to read first, one goes to the bot.
	fn answers(&self, bot: BotId, brings: &Brings, cx: &mut Context<Self>) -> Div {
		let row = div().flex_none().flex().gap(px(8.));
		if let Some((question, options)) = &brings.question
			&& (1..=2).contains(&options.len())
		{
			let question = *question;
			return row.children(options.iter().enumerate().rev().map(|(index, option)| {
				let answer = option.clone();
				button(("answer", bot.0 as u64 * 8 + index as u64), option.clone())
					.height(30.)
					.kind(match index {
						0 => ButtonKind::Main,
						_ => ButtonKind::Bare,
					})
					.on_click(cx.listener(move |this, _, _, cx| {
						this.state.read(cx).send_bots(BotCommand::Answer {
							bot,
							question,
							answer: answer.clone(),
							job: None,
						});
					}))
			}));
		}
		let see = match &brings.see {
			Some(see) => see.clone().into(),
			// What is asked without choices is answered in the conversation.
			None if brings.tasks.is_empty() || brings.question.is_some() => {
				SharedString::from(text::open_bot(cx))
			}
			None => return row,
		};
		row.child(
			button(("see", bot.0 as u64), see)
				.height(30.)
				.on_click(cx.listener(move |this, _, _, cx| this.open_bot(bot, cx))),
		)
	}

	fn next(&self, coming: Vec<Coming>, window: &mut Window, cx: &mut Context<Self>) -> Div {
		let now = self.state.read(cx).now;
		let theme = cx.theme();
		let days = coming.chunk_by(|(.., one), (.., other)| time::days_between(*one, *other) == 0);
		let days: Vec<_> = days
			.map(|day| {
				let rows: Vec<_> = day
					.iter()
					.map(|coming| self.coming_row(coming, now, window, cx))
					.collect();
				div()
					.flex()
					.py(px(8.))
					.border_t_1()
					.border_color(theme.line_1)
					.child(
						div()
							.flex_none()
							.w(px(84.))
							// The rows do not grow with the text, so this line does not either.
							.text_px(14.)
							.line_height(px(40.))
							.weight(600.)
							.child(text::coming_day(day[0].2, now, cx)),
					)
					.child(div().flex_1().min_w_0().children(rows))
			})
			.collect();
		div()
			.child(
				div()
					.mb(px(10.))
					.type_size(16., 22.)
					.weight(600.)
					.child(text::next(cx)),
			)
			.children(days)
	}

	fn coming_row(
		&self,
		(bot, job, next): &Coming,
		now: SystemTime,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Stateful<Div> {
		const SOON: u64 = 6 * 60 * 60;
		let (bot_id, job_id) = (bot.id, job.id);
		let note = match job.when {
			Schedule::Every { minutes } => text::every_minutes(minutes as usize, cx),
			_ if next
				.duration_since(now)
				.is_ok_and(|left| left.as_secs() < SOON) =>
			{
				text::time_left(*next, now, cx)
			}
			_ => String::new(),
		};
		let key = SharedString::from(format!("{}-{}", bot_id.0, job_id.0));
		let group = SharedString::from(format!("coming-{key}"));
		let (inside, shows) = acts(group.clone(), window, cx);
		let theme = cx.theme();
		let act = |id: &str, drawing, size, name: String, command: BotCommand| {
			icon_button(SharedString::from(format!("{id}-{key}")), drawing, name)
				.size(28., size)
				.hint(HintSide::Above, HintAlign::Right)
				.on_click(cx.listener(move |this, _, _, cx| {
					cx.stop_propagation();
					this.state.read(cx).send_bots(command.clone());
				}))
		};
		let (bot_, job_) = (bot_id, job_id);
		div()
			.id(group.clone())
			.group(group.clone())
			.relative()
			.child(
				div()
					.id("row")
					.role(Role::Link)
					.aria_label(format!("{}: {}", bot.name, job.name))
					.tab_index(0)
					.flex()
					.items_center()
					.gap(px(12.))
					.h(px(40.))
					.pr(px(12.))
					.rounded(px(9.))
					.hover(|style| style.bg(theme.fill_1))
					.focus_visible(|style| style.shadow(inner_line(theme.accent, 2.)))
					.child(
						div()
							.flex_none()
							.w(px(52.))
							.text_right()
							.text_px(14.)
							.tabular()
							.text_color(theme.text_2)
							.child(time::clock(*next)),
					)
					.child(div().ml(px(6.)).child(look::bot(bot, 24., true)))
					.child(
						div()
							.min_w_0()
							.truncate()
							.type_size(14., 20.)
							.child(job.name.clone()),
					)
					.child(
						div()
							.flex_none()
							.text_color(theme.text_3)
							.child(bot.name.clone()),
					)
					.child(
						div()
							.ml_auto()
							.flex_none()
							.small()
							.tabular()
							.text_color(theme.text_3)
							.when(shows, |note| note.opacity(0.))
							.group_hover(group.clone(), |style| style.opacity(0.))
							.child(note),
					)
					.on_click(cx.listener(move |this, _, _, cx| this.open_bot(bot_, cx))),
			)
			.child(
				div()
					.absolute()
					.right(px(6.))
					.top(px(6.))
					.flex()
					.gap(px(2.))
					.rounded(px(7.))
					.bg(theme.raised)
					.id("acts")
					.track_focus(&inside)
					.when(!shows, |acts| acts.opacity(0.))
					.group_hover(group, |style| style.opacity(1.))
					.child(act(
						"do",
						IconName::Reload,
						14.,
						text::do_now(&job.name, cx),
						BotCommand::RunJob {
							bot: bot_,
							job: job_,
						},
					))
					.child(act(
						"skip",
						IconName::Close,
						13.,
						text::skip(&job.name, cx),
						BotCommand::SkipJob {
							bot: bot_,
							job: job_,
						},
					)),
			)
	}
}

/// What is inside reaches the edges, and the line around goes over it.
fn edged(card: Div, radius: f32, cx: &App) -> Div {
	let line = gpui::BoxShadow::new(px(0.), px(0.), cx.theme().line_1)
		.spread_radius(px(1.))
		.inset();
	div().relative().flex_none().child(card).child(
		div()
			.absolute()
			.inset_0()
			.rounded(px(radius))
			.shadow(vec![line]),
	)
}

impl Render for TodayScreen {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let (brought, coming) = (self.brought(cx), self.coming(cx));
		let (now, nothing) = (
			self.state.read(cx).now,
			brought.is_empty() && coming.is_empty(),
		);
		if nothing && self.ideas.is_none() {
			let state = self.state.clone();
			self.ideas = Some(cx.new(|cx| Ideas::new(state, window, cx)));
		} else if !nothing {
			self.ideas = None;
		}
		let theme = cx.theme();
		let bar = top_bar(&self.state)
			.child(div().ml(px(6.)).weight(600.).child(text::today(cx)))
			.child(div().text_color(theme.text_3).child(text::date(now, cx)));
		let page = pane(false, cx).flex_1();
		let page = match &self.ideas {
			Some(ideas) => page.child(ideas.clone()),
			None => {
				let cards: Vec<_> = brought
					.iter()
					.map(|brought| self.card(brought, cx))
					.collect();
				let (some, next) = (!cards.is_empty(), !coming.is_empty());
				page.child(
					div()
						.id("today")
						.flex_1()
						.min_h_0()
						.overflow_y_scroll()
						.px(px(32.))
						.pt(px(32.))
						.pb(px(20.))
						.child(
							div()
								.w_full()
								.max_w(px(760.))
								.mx_auto()
								.child(div().flex().flex_col().gap(px(10.)).children(cards))
								.when(next, |page| {
									page.child(
										self.next(coming, window, cx)
											.when(some, |next| next.mt(px(34.))),
									)
								}),
						),
				)
			}
		};
		div()
			.size_full()
			.flex()
			.flex_col()
			.child(bar)
			.child(panes().child(page))
	}
}
