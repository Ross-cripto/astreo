//! What a bot shows between its words: what it did, what it found, what it asks for.

use std::{iter, sync::Arc};

use astreo_engine::{
	BotId, Need, TaskId, TaskState,
	bots::{
		Asked, BotCommand, Browser, Chart, Choices, Deed, Did, Figure, Finding, Leave, NewBot,
		NewJob, Picture, Piece, Power, Request, Row, Said, Steps, What,
	},
};
use astreo_ui::{
	ActiveTheme, ButtonKind, HintAlign, HintSide, IconName, MONO, TextExt, Tone, agent_mark, arrow,
	button, card, chip, code_line, hint, icon, icon_button, menu_item, piece, rich, select, sheen,
	tile,
};
use gpui::{
	AnyElement, App, Context, Div, ImageSource, Role, Stateful, div, img, prelude::*, px, rems,
};

use super::{
	agent::is_made,
	browser::{self, address, control, image, live_dot},
	inner_line,
	jobs::schedule_menu,
	ring,
	talk::{Place, TalkEvent, TalkView},
};
use crate::{
	AppState, Screen, far, look,
	screens::bots::snag::trouble,
	text::{adding, bots as text, sidebar},
};

/// The shape of the page in the conversation.
const PAGE: f32 = 1360. / 784.;

impl TalkView {
	/// Whether something said has anything to show. An answer already given doesn't.
	pub(super) fn shows(&self, said: &Said, cx: &App) -> bool {
		match &said.what {
			What::Person { .. } => true,
			What::Bot { pieces } => pieces.iter().any(|piece| self.has_something(piece, cx)),
		}
	}

	fn has_something(&self, piece: &Piece, cx: &App) -> bool {
		let state = self.state.read(cx);
		match piece {
			Piece::Text(text) => !text.trim().is_empty(),
			Piece::Steps(steps) => !steps.did.is_empty(),
			Piece::Browser(steps) => {
				!steps.did.is_empty() || state.inside(self.bot).browser.is_some()
			}
			Piece::Question(question) => question.answer.is_none() || is_made(question),
			Piece::Wants(request) => request.given != Some(false),
			Piece::Task(task) => state.world.task(*task).is_some(),
			Piece::Project { project, .. } => state.world.project(*project).is_some(),
			Piece::NewProject | Piece::NewAgent { .. } => false,
			_ => true,
		}
	}

	/// `last` is whether it is in the last thing the bot said.
	pub(super) fn piece(
		&mut self,
		place: Place,
		piece: &Piece,
		last: bool,
		cx: &mut Context<Self>,
	) -> Option<AnyElement> {
		if !self.has_something(piece, cx) {
			return None;
		}
		Some(match piece {
			Piece::Text(text) => self.words(place, text, cx).into_any_element(),
			Piece::Steps(steps) => self.steps(place, steps, cx).into_any_element(),
			Piece::Asked(asked) => self.asked(place, asked, cx).into_any_element(),
			Piece::Finding(finding) => found(finding, cx).into_any_element(),
			Piece::Task(task) => opened_task(*task, &self.state, cx)?.into_any_element(),
			Piece::Because(why) => {
				note(text::because(cx), IconName::SearchCheck, why, cx).into_any_element()
			}
			Piece::NewProject | Piece::NewAgent { .. } => return None,
			Piece::Adding(adding) => self.adding(place, adding, last, cx).into_any_element(),
			Piece::Upload(upload) => self.upload(place, upload, last, cx).into_any_element(),
			Piece::Project { project, empty } => {
				let about = empty.then(|| adding::empty_ready(cx));
				self.project(*project, about, cx)?.into_any_element()
			}
			Piece::Rows(rows) => to_choose(place, rows, cx).into_any_element(),
			Piece::Chart(chart) => self.chart(place, chart, cx).into_any_element(),
			Piece::Pictures { title, figures } => self
				.side_by_side(place, title, figures, cx)
				.into_any_element(),
			Piece::Browser(steps) => {
				let inside = self.state.read(cx).inside(self.bot);
				match &inside.browser {
					Some(browser) if self.is_last_browser(place) => {
						self.its_browser(place, browser, steps, cx)
					}
					_ if steps.did.is_empty() => return None,
					_ => self.steps(place, steps, cx).into_any_element(),
				}
			}
			Piece::NewJob(name) => {
				note(text::new_job(cx), IconName::Tasks, name, cx).into_any_element()
			}
			Piece::Remembers(what) => {
				note(text::remembers(cx), IconName::Note, what, cx).into_any_element()
			}
			Piece::Question(question) => self.question(place, question, cx).into_any_element(),
			Piece::Wants(request) => self.wants(place, request, cx).into_any_element(),
			Piece::Trouble { why, .. } => {
				let bot = self.bot;
				let again = (self.talk.stopped_at() == Some(place.0) && !self.is_working(cx))
					.then_some(move |state: &AppState| state.send_bots(BotCommand::Retry(bot)));
				trouble(why, again, &self.state, cx).into_any_element()
			}
		})
	}

	/// There is one browser, so only the last time it was shown is alive.
	fn is_last_browser(&self, (said, piece): Place) -> bool {
		let browsers = self.talk.said.iter().enumerate().skip(said);
		let after = browsers.flat_map(|(index, said)| match &said.what {
			What::Person { .. } => Vec::new(),
			What::Bot { pieces } => pieces
				.iter()
				.enumerate()
				.filter(|(_, piece)| matches!(&***piece, Piece::Browser(_)))
				.map(|(piece, _)| (index, piece))
				.collect(),
		});
		after.max() == Some((said, piece))
	}

	/// What opens a line, or closes it: its head.
	fn opens(
		&self,
		id: &'static str,
		place: Place,
		cx: &mut Context<Self>,
	) -> (Stateful<Div>, AnyElement) {
		let open = self.opened.contains(&place);
		let accent = cx.theme().accent;
		let head = div()
			.id(id)
			.role(Role::Button)
			.aria_expanded(open)
			.tab_index(0)
			.rounded(px(5.))
			.focus_visible(|style| style.shadow(inner_line(accent, 2.)))
			.flex()
			.items_center()
			.on_click(cx.listener(move |this, _, _, cx| this.toggle(place, cx)));
		let arrow = div()
			.flex_none()
			.text_color(cx.theme().text_3)
			.child(arrow("arrow", open, 12.));
		(head, arrow.into_any_element())
	}

	pub(super) fn steps(
		&self,
		place: Place,
		steps: &Steps,
		cx: &mut Context<Self>,
	) -> Stateful<Div> {
		let theme = cx.theme();
		let (head, arrow) = self.opens("steps", place, cx);
		let head = head
			.gap(px(7.))
			.h(px(28.))
			.ml(px(-8.))
			.pl(px(8.))
			.pr(px(10.))
			.rounded(px(7.))
			.text_color(theme.text_3)
			.hover(|style| style.bg(theme.fill_1))
			.child(arrow)
			.child(
				div()
					.text_color(theme.text_2)
					.child(text::steps(steps.did.len(), cx)),
			)
			.child(
				div()
					.type_size(12., 16.)
					.tabular()
					.child(text::took(steps.seconds(), cx)),
			);
		div()
			.id(("steps", place.1))
			.mt(px(-6.))
			.child(div().flex().child(head))
			.when(self.opened.contains(&place), |line| {
				line.child(
					div()
						.pt(px(4.))
						.pb(px(2.))
						.pl(px(19.))
						.children(steps.did.iter().map(|did| done(did, cx))),
				)
			})
	}

	fn asked(&self, place: Place, asked: &Asked, cx: &mut Context<Self>) -> Stateful<Div> {
		let (head, arrow) = self.opens("asked", place, cx);
		let theme = cx.theme();
		let world = &self.state.read(cx).world;
		let name = |bot: BotId| world.bot(bot).map_or("", |bot| bot.name.as_str());
		let face = |bot: BotId, size: f32| world.bot(bot).map(|bot| look::bot(bot, size, true));
		let title = text::asked(name(self.bot), name(asked.bot), cx);
		let head = head
			.gap(px(10.))
			.h(px(38.))
			.pl(px(10.))
			.pr(px(14.))
			.child(arrow)
			.child(
				div()
					.flex_none()
					.flex()
					.children(face(self.bot, 20.))
					.child(
						div()
							.ml(px(-5.))
							.rounded_full()
							.bg(theme.pane)
							.shadow(vec![ring(theme.pane, 2.)])
							.children(face(asked.bot, 20.)),
					),
			)
			.child(
				div()
					.flex_1()
					.min_w_0()
					.truncate()
					.text_color(theme.text_2)
					.child(title),
			)
			.child(
				div()
					.flex_none()
					.type_size(12., 16.)
					.text_color(theme.text_3)
					.child(text::messages(asked.said.len(), cx)),
			);
		let said = asked.said.iter().enumerate().map(|(index, (bot, said))| {
			div()
				.id(index)
				.flex()
				.items_start()
				.gap(px(11.))
				.child(div().flex_none().mt(px(-1.)).children(face(*bot, 20.)))
				.child(
					div().flex_1().min_w_0().type_size(13., 19.).child(rich([
						piece(name(*bot).to_owned())
							.weight(600.)
							.color(theme.text_1)
							.gap(7.),
						piece(said.clone()).color(theme.text_2),
					])),
				)
		});
		let open = self.opened.contains(&place).then(|| {
			div()
				.flex()
				.flex_col()
				.gap(px(11.))
				.pt(px(12.))
				.pr(px(16.))
				.pb(px(14.))
				.pl(px(32.))
				.border_t_1()
				.border_color(theme.line_1)
				.children(said)
		});
		div()
			.id(("asked", place.1))
			.rounded(px(10.))
			.shadow(inner_line(theme.line_1, 1.))
			.child(head)
			.children(open)
	}

	fn chart(&self, place: Place, chart: &Chart, cx: &App) -> Stateful<Div> {
		const HEIGHT: f64 = 92.;
		let theme = cx.theme();
		let now = self.state.read(cx).now;
		let limit = chart.limit.as_ref();
		let highest = chart.points.iter().map(|point| point.value.amount);
		let top = highest
			.chain(limit.map(|limit| limit.amount))
			.fold(0., f64::max);
		let last = chart.points.last();
		let when = |at| {
			if text::was_tonight(at, now) {
				text::tonight(cx).to_owned()
			} else {
				text::day_and_time(at, now, true, cx)
			}
		};
		let label = || {
			div()
				.absolute()
				.left(px(-30.))
				.type_size(12., 16.)
				.text_color(theme.text_3)
		};
		let line = |color| div().absolute().left_0().right_0().h(px(1.)).bg(color);
		// The line on top is the limit, and without one it is the highest there has been.
		let highest = limit.cloned().or_else(|| {
			let unit = last?.value.unit.clone();
			Some(astreo_engine::bots::Measure { amount: top, unit })
		});
		let bars = chart.points.iter().enumerate().map(|(index, point)| {
			let share = if top > 0. {
				point.value.amount / top
			} else {
				0.
			};
			let height = (share * HEIGHT).round().max(1.) as f32;
			let over = limit.is_some_and(|limit| point.value.amount > limit.amount);
			let color = if over {
				theme.bad
			} else if index + 1 == chart.points.len() {
				theme.text_1
			} else {
				theme.number
			};
			let name = format!(
				"{}, {}",
				text::exact(&point.value, cx),
				text::short_date(point.at, cx)
			);
			hint(("bar", index), name).column(height).child(
				div()
					.id("bar")
					.role(Role::Image)
					.aria_label(text::point(point.at, &point.value, cx))
					.size_full()
					.flex()
					.items_end()
					.justify_center()
					.child(
						div()
							.w(gpui::relative(0.62))
							.max_w(px(24.))
							.h(px(height))
							.rounded_t(px(4.))
							.bg(color),
					),
			)
		});
		let ends = chart.points.first().zip(last).map(|(first, last)| {
			let day = |at| match text::days_between(now, at) {
				0 => text::today(cx).to_lowercase(),
				_ => text::short_date(at, cx),
			};
			div()
				.flex()
				.justify_between()
				.mt(px(7.))
				.ml(px(34.))
				.type_size(12., 16.)
				.text_color(theme.text_3)
				.child(day(first.at))
				.when(chart.points.len() > 1, |ends| ends.child(day(last.at)))
		});
		card(cx)
			.id(("chart", place.1))
			.rounded(px(10.))
			.py(px(13.))
			.px(px(16.))
			.child(
				div()
					.flex()
					.items_baseline()
					.gap(px(10.))
					.mb(px(20.))
					.child(
						div()
							.min_w_0()
							.truncate()
							.type_size(14., 19.)
							.weight(600.)
							.child(chart.title.clone()),
					)
					.children(last.map(|last| {
						div()
							.flex_none()
							.ml_auto()
							.type_size(20., 24.)
							.weight(600.)
							.child(text::measure(&last.value, cx))
					}))
					.children(last.map(|last| {
						div()
							.flex_none()
							.text_color(theme.text_3)
							.child(when(last.at))
					})),
			)
			.child(
				div()
					.relative()
					.h(px(HEIGHT as f32))
					.ml(px(30.))
					.child(line(theme.line_2).top_0())
					.children(
						highest
							.map(|highest| label().top(px(-8.)).child(text::measure(&highest, cx))),
					)
					.child(line(theme.line_3).bottom_0())
					.child(label().bottom(px(-8.)).child("0"))
					.child(div().absolute().inset_0().flex().children(bars)),
			)
			.children(ends)
	}

	fn side_by_side(
		&mut self,
		place: Place,
		title: &str,
		figures: &[Figure],
		cx: &mut Context<Self>,
	) -> Stateful<Div> {
		let pictures: Vec<_> = figures
			.iter()
			.enumerate()
			.map(|(index, figure)| {
				let known = self.pictures.entry((place, index));
				known.or_insert_with(|| source(&figure.picture, cx)).clone()
			})
			.collect();
		let theme = cx.theme();
		let world = &self.state.read(cx).world;
		let figures = figures.iter().zip(pictures).enumerate();
		let figures = figures.map(|(index, (figure, picture))| {
			let project = figure.project.and_then(|project| world.project(project));
			div()
				.flex_1()
				.min_w_0()
				.child(
					div()
						.rounded(px(9.))
						.shadow(vec![ring(theme.line_1, 1.)])
						.child(
							img(picture)
								.id(("picture", index))
								.role(Role::Image)
								.aria_label(figure.text.clone())
								.w_full()
								.rounded(px(9.)),
						),
				)
				.child(
					div()
						.flex()
						.items_center()
						.gap(px(9.))
						.mt(px(10.))
						.type_size(14., 19.)
						.children(project.map(|project| tile(look::tile(project.look), 18.)))
						.child(div().min_w_0().child(figure.text.clone())),
				)
		});
		card(cx)
			.id(("pictures", place.1))
			.rounded(px(10.))
			.pt(px(15.))
			.px(px(16.))
			.pb(px(16.))
			.child(
				div()
					.mb(px(12.))
					.type_size(15., 20.)
					.weight(600.)
					.child(title.to_owned()),
			)
			.child(div().flex().gap(px(14.)).children(figures))
	}

	fn its_browser(
		&self,
		place: Place,
		browser: &Browser,
		steps: &Steps,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let theme = cx.theme();
		let globe = || icon(IconName::Globe).size(14.).color(theme.text_3);
		if self.browser_is_beside() {
			return div()
				.id(("browser", place.1))
				.flex()
				.items_center()
				.gap(px(9.))
				.h(px(40.))
				.pl(px(13.))
				.pr(px(6.))
				.rounded(px(10.))
				.shadow(inner_line(theme.line_1, 1.))
				.text_color(theme.text_2)
				.child(globe())
				.child(div().min_w_0().truncate().child(browser::host(browser)))
				.child(live_dot(cx))
				.child(
					div().ml_auto().child(
						icon_button("bring-back", IconName::Collapse, text::bring_to_chat(cx))
							.size(28., 14.)
							.radius(6.)
							.hint(HintSide::Below, HintAlign::Right)
							.on_click(cx.listener(|_, _, _, cx| cx.emit(TalkEvent::BringBack))),
					),
				)
				.into_any_element();
		}
		let corner = if steps.did.is_empty() { 12. } else { 0. };
		self.page
			.update(cx, |page, cx| page.set_corners(px(corner), cx));
		let head = div()
			.flex()
			.items_center()
			.gap(px(9.))
			.h(px(40.))
			.pl(px(13.))
			.pr(px(6.))
			.child(globe())
			.child(address(browser, false, cx))
			.child(live_dot(cx))
			.child(
				div()
					.flex_none()
					.flex()
					.items_center()
					.gap(px(6.))
					.ml_auto()
					.child(control(self.bot, browser, &self.state, cx))
					.child(
						icon_button("open-beside", IconName::Panel, text::open_beside(cx))
							.size(28., 15.)
							.radius(6.)
							.hint(HintSide::Below, HintAlign::Right)
							.on_click(cx.listener(|_, _, _, cx| cx.emit(TalkEvent::OpenBeside))),
					),
			);
		let page = div()
			.w_full()
			.max_h(px(392.))
			.aspect_ratio(PAGE)
			.overflow_hidden()
			.rounded_b(px(corner))
			.child(self.page.clone());
		let all = card(cx)
			.id(("browser", place.1))
			.shadow(inner_line(theme.line_2, 1.))
			.child(head)
			.child(page);
		if steps.did.is_empty() {
			return all.into_any_element();
		}
		let (line, arrow) = self.opens("steps", place, cx);
		let line = line
			.gap(px(9.))
			.h(px(34.))
			.pl(px(11.))
			.pr(px(14.))
			.text_color(theme.text_2)
			.child(arrow)
			.child(text::steps(steps.did.len(), cx))
			.child(
				div()
					.ml_auto()
					.type_size(12., 16.)
					.text_color(theme.text_3)
					.child(text::took(steps.seconds(), cx)),
			);
		all.child(line)
			.when(self.opened.contains(&place), |all| {
				all.child(
					div()
						.pl(px(32.))
						.pr(px(14.))
						.pb(px(10.))
						.children(steps.did.iter().map(|did| done(did, cx))),
				)
			})
			.into_any_element()
	}

	fn question(&self, place: Place, question: &Choices, cx: &mut Context<Self>) -> Stateful<Div> {
		let theme = cx.theme();
		let id = question.id;
		let when = question.job.as_ref().map(|job| {
			let when = self.whens.get(&id).copied();
			when.unwrap_or(job.when)
		});
		let job = question.job.clone().zip(when);
		let job = job.map(|(job, when)| NewJob { when, ..job });
		let public = self.will_be_public(id, question.power.as_ref());
		let answers = question.options.iter().enumerate().map(|(index, option)| {
			let (answer, job) = (option.clone(), job.clone());
			// What a yes begins is not left to the words of the bot, which may say something else.
			let begins = job.clone().filter(|_| index == 0);
			let answer = button(("answer", index), option.clone())
				.kind(if index == 0 {
					ButtonKind::Main
				} else {
					ButtonKind::Flat
				})
				.height(28.)
				.on_click(cx.listener(move |this, _, _, cx| {
					let (bot, question, answer) = (this.bot, id, answer.clone());
					this.state.read(cx).send_bots(match public {
						Some(public) => BotCommand::Upload {
							bot,
							question,
							answer,
							public,
						},
						None => BotCommand::Answer {
							bot,
							question,
							answer,
							job: job.clone(),
						},
					});
				}));
			match begins {
				Some(job) => hint(("begins", index), job.name)
					.says(job.what)
					.side(HintSide::Above)
					.align(HintAlign::Left)
					.child(answer)
					.into_any_element(),
				None => answer.into_any_element(),
			}
		});
		let when = when.map(|when| {
			let this = cx.entity().downgrade();
			div()
				.ml_auto()
				.flex()
				.items_center()
				.gap(px(8.))
				.child(icon(IconName::Clock).size(14.).color(theme.text_3))
				.child(schedule_menu(
					"when",
					when,
					move |when, _, cx| {
						this.update(cx, |this, cx| {
							this.whens.insert(id, when);
							cx.notify();
						})
						.ok();
					},
					cx,
				))
		});
		let answers = div()
			.debug_selector(|| "answers".into())
			.flex()
			.flex_wrap()
			.items_center()
			.gap(px(6.))
			.children(answers)
			.children(when)
			.children(public.map(|public| self.who_sees(id, public, cx)));
		let lets = question.power.as_ref().map(|power| {
			div()
				.flex()
				.items_center()
				.gap(px(8.))
				.type_size(13., 18.)
				.text_color(theme.text_2)
				.child(icon(sign_of(power)).size(14.).color(theme.text_3))
				.child(div().min_w_0().child(self.says(power, cx)))
		});
		let bot = question.bot.as_ref().map(|bot| self.new_bot(bot, cx));
		let waits = question.answer.is_none();
		let agent = question.agent.as_ref();
		let agent = agent.map(|agent| self.new_agent(agent, waits, cx));
		div()
			.id(("question", place.1))
			.flex()
			.flex_col()
			.gap(px(12.))
			.children(lets)
			.children(bot)
			.children(agent)
			.when(waits, |question| question.child(answers))
	}

	fn says(&self, power: &Power, cx: &App) -> String {
		text::power(power, &self.state.read(cx).world, cx)
	}

	/// The bot that a yes makes, with all that the yes lets it do.
	fn new_bot(&self, bot: &NewBot, cx: &App) -> Div {
		let theme = cx.theme();
		let abilities = bot.abilities.iter().filter_map(|ability| {
			let power = ability.power.as_ref()?;
			let asks = (ability.leave == Leave::Ask).then(|| {
				div()
					.flex_none()
					.type_size(12., 16.)
					.text_color(theme.text_3)
					.child(text::asks_first(cx))
			});
			(ability.leave != Leave::Never)
				.then(|| row(sign_of(power), self.says(power, cx), cx).children(asks))
		});
		let never = bot.abilities.iter().filter(|it| it.leave == Leave::Never);
		let never = never.map(|ability| {
			let what = match &ability.power {
				Some(power) if ability.text.is_empty() => self.says(power, cx),
				_ => ability.text.clone(),
			};
			row(IconName::Close, what, cx).child(
				div()
					.flex_none()
					.type_size(12., 16.)
					.text_color(theme.text_3)
					.child(text::not_its_thing(cx)),
			)
		});
		let job = bot.job.as_ref().map(|job| {
			let when = row(IconName::Clock, job.name.clone(), cx).child(
				div()
					.flex_none()
					.type_size(12., 16.)
					.text_color(theme.text_3)
					.child(text::schedule(job.when, cx)),
			);
			div().child(when).child(
				div()
					.pl(px(40.))
					.pr(px(14.))
					.pb(px(11.))
					.type_size(13., 18.)
					.text_color(theme.text_2)
					.child(job.what.clone()),
			)
		});
		card(cx)
			.rounded(px(10.))
			.child(named(bot.name.clone(), bot.sentence.clone(), cx))
			.children(abilities)
			.children(never)
			.children(job)
	}

	/// The card stays once the person says yes, as it says what the bot does from then on.
	fn wants(&self, place: Place, request: &Request, cx: &mut Context<Self>) -> Stateful<Div> {
		let theme = cx.theme();
		let (id, asks) = (request.id, request.given.is_none());
		let per_day = match self.per_day.get(&id) {
			Some(chosen) => *chosen,
			None => request.per_day,
		};
		let row = |glyph, label: String| row(glyph, label, cx);
		let amount = |amount: Option<u32>| {
			amount.map_or_else(
				|| text::any_number(cx).to_owned(),
				|amount| amount.to_string(),
			)
		};
		let counts = matches!(request.power, Power::OpenTasks { .. });
		// What a yes lets is said in our words, unless the card already says it: that it is about
		// opening tasks is there, and the bot has named the project.
		let is_said = counts && request.also.is_empty() && self.names_project(request, cx);
		let lets = iter::once(&request.power).chain(&request.also);
		let lets: Vec<_> = lets
			.filter(|_| !is_said)
			.map(|power| row(sign_of(power), self.says(power, cx)))
			.collect();
		let counts = counts.then(|| {
			let choice = asks.then(|| {
				let mut amounts = vec![Some(1), Some(2), Some(3), Some(5), Some(10), None];
				if !amounts.contains(&per_day) {
					amounts.push(per_day);
					// Any number of them goes last.
					amounts.sort_by_key(|amount| amount.unwrap_or(u32::MAX));
				}
				let items = amounts.into_iter().map(|this_many| {
					let this = cx.entity().downgrade();
					menu_item(amount(this_many), move |_, cx| {
						this.update(cx, |this, cx| {
							this.per_day.insert(id, this_many);
							cx.notify();
						})
						.ok();
					})
					.chosen(this_many == per_day)
				});
				select("per-day", text::per_day(cx), amount(per_day), cx)
					.width(120.)
					.items(items)
					.into_any_element()
			});
			let given = (!asks).then(|| {
				div()
					.pr(px(4.))
					.tabular()
					.text_color(theme.text_2)
					.child(amount(request.per_day))
					.into_any_element()
			});
			row(IconName::Tasks, text::per_day(cx).to_owned()).children(choice.or(given))
		});
		let all = card(cx)
			.rounded(px(10.))
			.child(
				div()
					.flex()
					.items_center()
					.gap(px(11.))
					.min_h(px(46.))
					.px(px(14.))
					.child(
						div()
							.min_w_0()
							.py(px(6.))
							.type_size(14., 20.)
							.weight(600.)
							.child(request.title.clone()),
					)
					.when(!asks, |head| {
						head.child(
							div()
								.ml_auto()
								.child(icon(IconName::Check).size(15.).color(theme.ok)),
						)
					}),
			)
			.when(!request.only.is_empty(), |all| {
				let only = row(IconName::SearchCheck, request.only.clone());
				let says_why = iter::once(&request.power)
					.chain(&request.also)
					.any(|power| !matches!(power, Power::Read { .. }));
				all.child(match says_why {
					true => hint(("only", id.0 as u64), text::says_why(cx))
						.side(HintSide::Above)
						.align(HintAlign::Left)
						.child(only)
						.into_any_element(),
					false => only.into_any_element(),
				})
			})
			.children(lets)
			.children(counts);
		let (yes, no) = request
			.options
			.clone()
			.unwrap_or_else(|| (text::give_yes(cx).to_owned(), text::give_no(cx).to_owned()));
		let answers = [(true, yes), (false, no)].map(|(given, answer)| {
			button(("give", usize::from(given)), answer.clone())
				.kind(if given {
					ButtonKind::Main
				} else {
					ButtonKind::Flat
				})
				.height(28.)
				.on_click(cx.listener(move |this, _, _, cx| {
					this.state.read(cx).send_bots(BotCommand::Give {
						bot: this.bot,
						request: id,
						given,
						per_day,
						answer: answer.clone(),
					});
				}))
		});
		div()
			.id(("wants", place.1))
			.flex()
			.flex_col()
			.gap(px(12.))
			.child(all)
			.when(asks, |all| {
				all.child(div().flex().flex_wrap().gap(px(6.)).children(answers))
			})
	}

	fn names_project(&self, request: &Request, cx: &App) -> bool {
		let world = &self.state.read(cx).world;
		let project = request.power.project().and_then(|it| world.project(it));
		project.is_some_and(|project| {
			let words = format!("{} {}", request.title, request.only).to_lowercase();
			words.contains(&project.name.to_lowercase())
		})
	}
}

/// What a yes makes: what it is called and, under it, what it does.
fn named(name: String, does: String, cx: &App) -> Div {
	div()
		.px(px(14.))
		.py(px(11.))
		.child(div().type_size(14., 20.).weight(600.).child(name))
		.child(
			div()
				.type_size(13., 18.)
				.text_color(cx.theme().text_2)
				.child(does),
		)
}

pub(super) fn row(glyph: IconName, label: String, cx: &App) -> Div {
	let theme = cx.theme();
	div()
		.flex()
		.items_center()
		.gap(px(11.))
		.min_h(px(41.))
		.pl(px(14.))
		.pr(px(10.))
		.border_t_1()
		.border_color(theme.line_1)
		.child(icon(glyph).size(15.).color(theme.text_3))
		.child(
			div()
				.flex_1()
				.min_w_0()
				.py(px(4.))
				.type_size(14., 20.)
				.child(label),
		)
}

fn sign_of(power: &Power) -> IconName {
	match power {
		Power::Read { .. } => IconName::File,
		Power::Run { .. } => IconName::Terminal,
		Power::OpenTasks { .. } => IconName::Tasks,
		Power::Browse { .. } => IconName::Globe,
		Power::Tool { .. } => IconName::Box,
		Power::AddProject { .. } => IconName::Folder,
		Power::BringProject { .. } => IconName::PullRequest,
		Power::Everywhere { deed } => match deed {
			Deed::Read => IconName::File,
			Deed::Run => IconName::Terminal,
			Deed::OpenTasks => IconName::Tasks,
			Deed::Browse => IconName::Globe,
		},
		Power::UploadProject { .. } => IconName::Branch,
	}
}

/// Something it did, with the command it ran for it.
pub(super) fn done(did: &Did, cx: &App) -> Div {
	let theme = cx.theme();
	let (glyph, color) = if did.good {
		(IconName::Check, theme.ok)
	} else {
		(IconName::Close, theme.bad)
	};
	let row = || div().flex().items_center().gap(px(9.)).min_h(px(26.));
	div()
		.child(
			row()
				.text_color(theme.text_2)
				.child(icon(glyph).size(13.).color(color))
				.child(div().min_w_0().child(did.text.clone()))
				.child(
					div()
						.flex_none()
						.ml_auto()
						.type_size(12., 16.)
						.tabular()
						.text_color(theme.text_3)
						.child(text::took(did.seconds, cx)),
				),
		)
		.children(did.command.clone().map(|command| {
			row()
				.text_color(theme.text_3)
				.child(
					div()
						.flex_none()
						.w(px(13.))
						.flex()
						.justify_center()
						.child(icon(IconName::Terminal).size(12.)),
				)
				.child(
					div()
						.min_w_0()
						.truncate()
						.font_family(MONO)
						.type_size(12.5, 18.)
						.child(command),
				)
		}))
}

fn note(says: &'static str, glyph: IconName, what: &str, cx: &App) -> Div {
	let theme = cx.theme();
	div()
		.flex()
		.items_start()
		.gap(px(6.))
		.type_size(12., 18.)
		.text_color(theme.text_3)
		.child(div().flex_none().child(says))
		.child(
			div()
				.min_w_0()
				.flex()
				.items_start()
				.gap(px(5.))
				.text_color(theme.text_2)
				.child(
					div()
						.flex_none()
						.h(rems(18. / 16.))
						.flex()
						.items_center()
						.child(icon(glyph).size(13.)),
				)
				.child(div().min_w_0().child(what.to_owned())),
		)
}

/// A failure with the lines around it.
fn found(finding: &Finding, cx: &App) -> Div {
	let theme = cx.theme();
	let path = finding.lines.first().map(|line| {
		let (folder, name) = match line.path.rfind('/') {
			Some(end) => line.path.split_at(end + 1),
			None => ("", line.path.as_str()),
		};
		div()
			.px(px(14.))
			.pb(px(5.))
			.type_size(12., 18.)
			.truncate()
			.child(rich([
				piece(folder.to_owned()).color(theme.text_3),
				piece(name.to_owned()).color(theme.text_2),
			]))
	});
	let lines = finding.lines.iter().map(|line| {
		let (code, tokens) = look::code(&line.code);
		code_line(line.number, code, tokens)
			.height(20.)
			.fails(finding.fails == Some(line.number))
	});
	card(cx)
		.rounded(px(10.))
		.overflow_hidden()
		.child(
			div()
				.flex()
				.items_start()
				.gap(px(12.))
				.pt(px(12.))
				.pr(px(12.))
				.pb(px(10.))
				.pl(px(14.))
				.child(
					div()
						.flex_1()
						.min_w_0()
						.child(
							div()
								.type_size(14., 19.)
								.weight(600.)
								.child(finding.title.clone()),
						)
						.child(
							div()
								.mt(px(2.))
								.type_size(13., 17.)
								.text_color(theme.text_3)
								.child(finding.detail.clone()),
						),
				)
				.when(finding.new, |head| {
					head.child(chip(text::new_finding(cx), Tone::Bad, cx).h(px(20.)))
				}),
		)
		.children(path.map(|path| {
			div()
				.border_t_1()
				.border_color(theme.line_1)
				.pt(px(6.))
				.pb(px(8.))
				.child(path)
				.children(lines)
		}))
}

/// A task it opened, as it is now.
fn opened_task(task: TaskId, state: &gpui::Entity<AppState>, cx: &App) -> Option<Stateful<Div>> {
	let theme = cx.theme();
	let world = &state.read(cx).world;
	let task = world.task(task)?;
	let project = world.project(task.project)?;
	let words: AnyElement = match &task.state {
		TaskState::Working { doing } if !doing.is_empty() => {
			sheen(div().truncate().child(doing.clone())).into_any_element()
		}
		other => {
			let words = match other {
				TaskState::Working { .. } => text::thinking(cx),
				TaskState::Waiting(Need::Answer) => text::needs_answer(cx),
				TaskState::Waiting(Need::Plan) => text::needs_plan(cx),
				TaskState::Waiting(Need::Review { .. }) => text::needs_review(cx),
				TaskState::Paused => sidebar::paused(cx),
				TaskState::Sent => sidebar::sent(cx),
				TaskState::Done => text::task_done(cx),
			};
			div().truncate().child(words).into_any_element()
		}
	};
	let (id, state) = (task.id, state.clone());
	Some(
		card(cx)
			.id(("task", id.0 as u64))
			.rounded(px(10.))
			.flex()
			.items_center()
			.gap(px(11.))
			.py(px(10.))
			.pr(px(10.))
			.pl(px(12.))
			.child(tile(look::tile(project.look), 28.))
			.child(
				div()
					.flex_1()
					.min_w_0()
					.child(
						div()
							.flex()
							.items_center()
							.gap(px(7.))
							.weight(550.)
							.child(agent_mark(look::mark(task.agent), 14., false, cx))
							.child(div().min_w_0().truncate().child(task.title.clone())),
					)
					.child(
						div()
							.mt(px(2.))
							.type_size(12., 16.)
							.text_color(theme.text_3)
							.child(words),
					),
			)
			.child(
				button("open-task", text::open_task(cx)).on_click(move |_, _, cx| {
					state.update(cx, |state, cx| state.open(Screen::Task(id), cx));
				}),
			),
	)
}

/// Things to choose from.
fn to_choose(place: Place, rows: &[Row], cx: &App) -> Stateful<Div> {
	let theme = cx.theme();
	let rows =
		rows.iter().enumerate().map(|(index, row)| {
			// What a bot writes could be the address of anything, such as a file.
			let link = row.link.as_ref().filter(|link| is_page(link)).cloned();
			div()
				.id(index)
				.flex()
				.items_center()
				.gap(px(12.))
				.min_h(px(if index == 0 { 54. } else { 55. }))
				.pl(px(14.))
				.pr(px(10.))
				.when(index > 0, |row| row.border_t_1().border_color(theme.line_1))
				.child(
					div()
						.flex_1()
						.min_w_0()
						.child(
							div()
								.flex()
								.items_center()
								.gap(px(8.))
								.type_size(14., 19.)
								.weight(550.)
								.child(div().min_w_0().truncate().child(row.title.clone()))
								.children(row.best.clone().map(|best| {
									chip(best, Tone::Good, cx).h(px(20.)).weight(550.)
								})),
						)
						.when(!row.detail.is_empty(), |words| {
							words.child(
								div()
									.mt(px(1.))
									.type_size(13., 17.)
									.truncate()
									.text_color(theme.text_3)
									.child(row.detail.clone()),
							)
						}),
				)
				.child(
					div()
						.flex_none()
						.type_size(16., 20.)
						.weight(600.)
						.tabular()
						.child(row.value.clone()),
				)
				.children(link.map(|link| {
					// The start is what says where it goes.
					let goes: String = link.chars().take(90).collect();
					hint("goes", goes)
						.side(HintSide::Above)
						.align(HintAlign::Right)
						.child(
							button("open", text::open_link(cx))
								.on_click(move |_, _, cx| cx.open_url(&link)),
						)
				}))
		});
	card(cx)
		.id(("rows", place.1))
		.rounded(px(10.))
		.children(rows)
}

fn is_page(link: &str) -> bool {
	link.starts_with("https://") || link.starts_with("http://")
}

fn source(picture: &Picture, cx: &App) -> ImageSource {
	match picture {
		Picture::File(path) => far::picture(path, cx),
		Picture::Bytes(bytes) => Arc::new(image(bytes.to_vec())).into(),
	}
}
