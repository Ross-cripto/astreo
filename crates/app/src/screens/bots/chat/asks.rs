//! What a bot asks the person, and what a yes to it lets it do.

use std::iter;

use astreo_engine::bots::{BotCommand, Choices, Deed, Leave, NewBot, NewJob, Power, Request};
use astreo_ui::{
	ActiveTheme, ButtonKind, HintAlign, HintSide, IconName, TextExt, button, card, hint, icon,
	menu_item, select,
};
use gpui::{App, Context, Div, Stateful, div, prelude::*, px};

use super::{
	jobs::schedule_menu,
	pieces::row,
	talk::{Place, TalkView},
};
use crate::text::bots as text;

impl TalkView {
	pub(super) fn question(
		&self,
		place: Place,
		question: &Choices,
		cx: &mut Context<Self>,
	) -> Stateful<Div> {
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
	pub(super) fn wants(
		&self,
		place: Place,
		request: &Request,
		cx: &mut Context<Self>,
	) -> Stateful<Div> {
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
