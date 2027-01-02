//! Who a bot is: its name and face, what it can do, what it remembers and who it has talked with.

use astreo_engine::{
	BotId, LineId, World,
	bots::{Ability, BotCommand, Friend, Leave, Owner},
};
use astreo_ui::{
	ActiveTheme, Field, FieldEvent, HintAlign, HintSide, IconName, TextExt, button, hint, icon,
	icon_button,
};
use gpui::{
	AnyElement, App, Context, Div, Entity, Focusable, Render, Role, Stateful, Subscription, Window,
	div, prelude::*, px,
};

use super::{
	face::{change, choices, face_of, give_face},
	inner_line,
	jobs::writing,
};
use crate::{AppState, Changed, Screen, look, text::bots as text};

/// A line of what it remembers, while the person corrects it.
struct Correction {
	line: LineId,
	field: Entity<Field>,
	_subscription: Subscription,
}

pub(super) struct Profile {
	bot: BotId,
	state: Entity<AppState>,
	name: Entity<Field>,
	purpose: Entity<Field>,
	changing: bool,
	/// Empty while it is only read.
	corrections: Vec<Correction>,
	correcting: bool,
	_subscriptions: [Subscription; 3],
}

impl Profile {
	pub(super) fn new(
		bot: BotId,
		state: Entity<AppState>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let name = cx.new(|cx| {
			Field::new(window, cx)
				.placeholder(text::name(cx))
				.type_size(13., 20.)
		});
		let purpose = cx.new(|cx| {
			Field::new(window, cx)
				.placeholder(text::what_for(cx))
				.type_size(13., 20.)
				.rows(2, 6)
				.enter_sends()
		});
		let follow = |this: &mut Self,
		              _: Entity<Field>,
		              event: &FieldEvent,
		              cx: &mut Context<_>| {
			match event {
				FieldEvent::Sent => this.finish_changing(cx),
				FieldEvent::Cancelled => {
					this.changing = false;
					cx.notify();
				}
				_ => {}
			}
		};
		let subscriptions = [
			cx.subscribe_in(
				&state,
				window,
				move |this, _, event, window, cx| match event {
					Changed::Memory => this.follow_memory(window, cx),
					Changed::Settings => {
						let (name, purpose) = (text::name(cx), text::what_for(cx));
						this.name
							.update(cx, |field, cx| field.set_placeholder(name, cx));
						this.purpose
							.update(cx, |field, cx| field.set_placeholder(purpose, cx));
						cx.notify();
					}
					Changed::World | Changed::Time => cx.notify(),
					Changed::Bot(id) if *id == bot => cx.notify(),
					_ => {}
				},
			),
			cx.subscribe(&name, follow),
			cx.subscribe(&purpose, follow),
		];
		Self {
			bot,
			state,
			name,
			purpose,
			changing: false,
			corrections: Vec::new(),
			correcting: false,
			_subscriptions: subscriptions,
		}
	}

	pub(super) fn start_changing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let state = self.state.read(cx);
		let Some(bot) = state.world.bot(self.bot).cloned() else {
			return;
		};
		let purpose = match &state.inside(self.bot).purpose {
			whole if !whole.is_empty() => whole.clone(),
			_ => bot.purpose.clone(),
		};
		self.changing = true;
		self.name.update(cx, |field, cx| {
			field.set_text(&bot.name, window, cx);
			field.select_all(window, cx);
			field.focus_handle(cx).focus(window, cx);
		});
		self.purpose
			.update(cx, |field, cx| field.set_text(&purpose, window, cx));
		cx.notify();
	}

	fn finish_changing(&mut self, cx: &mut Context<Self>) {
		let (name, purpose) = (self.name.read(cx).text(), self.purpose.read(cx).text());
		change(&self.state, self.bot, name, Some(purpose), cx);
		self.changing = false;
		cx.notify();
	}

	fn start_correcting(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		self.correcting = true;
		self.follow_memory(window, cx);
	}

	fn follow_memory(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		cx.notify();
		if !self.correcting {
			return;
		}
		let memory = self.state.read(cx).memory.clone();
		let lines: Vec<_> = memory.of(Owner::Bot(self.bot)).cloned().collect();
		self.corrections
			.retain(|known| lines.iter().any(|line| line.id == known.line));
		for line in &lines {
			if self.corrections.iter().any(|known| known.line == line.id) {
				continue;
			}
			let field = cx.new(|cx| {
				Field::new(window, cx)
					.label(text::correct(cx))
					.type_size(13., 19.)
					.rows(1, 6)
					.enter_sends()
					.text_to_edit(&line.text)
			});
			let id = line.id;
			let subscription = cx.subscribe(&field, move |this, field, event, cx| match event {
				FieldEvent::Blurred | FieldEvent::Sent => {
					let text = field.read(cx).text();
					this.correct(id, &text, cx);
				}
				FieldEvent::Cancelled => this.stop_correcting(cx),
				_ => {}
			});
			self.corrections.push(Correction {
				line: id,
				field,
				_subscription: subscription,
			});
		}
		if self.corrections.is_empty() {
			self.correcting = false;
		}
	}

	fn correct(&self, line: LineId, text: &str, cx: &App) {
		let state = self.state.read(cx);
		let owner = Owner::Bot(self.bot);
		let known = state.memory.of(owner).find(|known| known.id == line);
		let text = text.trim();
		if known.is_some_and(|known| known.text != text) && !text.is_empty() {
			state.send_bots(BotCommand::Write {
				owner,
				line: Some(line),
				text: text.to_owned(),
			});
		}
	}

	fn stop_correcting(&mut self, cx: &mut Context<Self>) {
		self.correcting = false;
		self.corrections.clear();
		cx.notify();
	}

	fn finish_correcting(&mut self, cx: &mut Context<Self>) {
		for correction in &self.corrections {
			let text = correction.field.read(cx).text();
			self.correct(correction.line, &text, cx);
		}
		self.stop_correcting(cx);
	}

	fn head(&self, cx: &mut Context<Self>) -> Option<Div> {
		let theme = cx.theme();
		let state = self.state.read(cx);
		let bot = state.world.bot(self.bot)?.clone();
		let inside = state.inside(self.bot);
		if self.changing {
			let (state, id) = (self.state.clone(), self.bot);
			let choose = move |face, _: &mut Window, cx: &mut App| give_face(&state, id, face, cx);
			let (colors, shapes) = choices(face_of(&bot), 36., choose, cx);
			return Some(
				div()
					.flex()
					.flex_col()
					.gap(px(10.))
					.p(px(16.))
					.child(
						div()
							.flex()
							.items_center()
							.gap(px(14.))
							.child(look::bot(&bot, 52., true))
							.child(div().flex_1().min_w_0().child(
								writing(&self.name, cx).py(px(6.)).child(self.name.clone()),
							)),
					)
					.child(writing(&self.purpose, cx).child(self.purpose.clone()))
					.child(colors.justify_between().py(px(6.)).px(px(8.)))
					.child(shapes.justify_between())
					.child(
						div().flex().justify_end().child(
							button("done", text::done_correcting(cx))
								.on_click(cx.listener(|this, _, _, cx| this.finish_changing(cx))),
						),
					),
			);
		}
		let purpose = if inside.purpose.is_empty() {
			bot.purpose.clone()
		} else {
			inside.purpose.clone()
		};
		Some(
			div()
				.flex()
				.items_center()
				.gap(px(14.))
				.pt(px(16.))
				.pr(px(10.))
				.pb(px(14.))
				.pl(px(16.))
				.child(look::bot(&bot, 52., true))
				.child(
					div()
						.flex_1()
						.min_w_0()
						.child(
							div()
								.type_size(15., 20.)
								.weight(600.)
								.child(bot.name.clone()),
						)
						.when(!purpose.is_empty(), |words| {
							words.child(
								div()
									.mt(px(2.))
									.type_size(14., 20.)
									.text_pretty()
									.text_color(theme.text_2)
									.child(purpose),
							)
						}),
				)
				.child(
					icon_button("change", IconName::Pencil, text::change_bot(cx))
						.size(28., 13.)
						.on_click(
							cx.listener(|this, _, window, cx| this.start_changing(window, cx)),
						),
				),
		)
	}

	fn remembers(&self, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let memory = self.state.read(cx).memory.clone();
		let lines: Vec<_> = memory.of(Owner::Bot(self.bot)).cloned().collect();
		let tool = (!lines.is_empty()).then(|| {
			if self.correcting {
				button("corrected", text::done_correcting(cx))
					.height(24.)
					.on_click(cx.listener(|this, _, _, cx| this.finish_correcting(cx)))
					.into_any_element()
			} else {
				icon_button("correct", IconName::Pencil, text::correct(cx))
					.size(24., 13.)
					.hint(HintSide::Above, HintAlign::Right)
					.on_click(cx.listener(|this, _, window, cx| this.start_correcting(window, cx)))
					.into_any_element()
			}
		});
		let section = section(text::remembers(cx), tool, cx);
		if lines.is_empty() {
			return section.child(
				div()
					.py(px(4.))
					.type_size(13., 19.)
					.text_color(theme.text_3)
					.child(text::knows_nothing(cx)),
			);
		}
		if !self.correcting {
			return section.children(lines.iter().map(|line| {
				div()
					.py(px(4.))
					.type_size(13., 19.)
					.child(line.text.clone())
			}));
		}
		let corrections = lines.iter().filter_map(|line| {
			let known = self
				.corrections
				.iter()
				.find(|known| known.line == line.id)?;
			let id = line.id;
			Some(
				div()
					.id(("line", id.0 as u64))
					.flex()
					.items_start()
					.gap(px(4.))
					.py(px(3.))
					.child(
						div().flex_1().min_w_0().child(
							writing(&known.field, cx)
								.py(px(5.))
								.child(known.field.clone()),
						),
					)
					.child(
						icon_button("forget", IconName::Close, text::forget(cx))
							.size(28., 13.)
							.hint(HintSide::Above, HintAlign::Right)
							.on_click(cx.listener(move |this, _, _, cx| {
								this.state.read(cx).send_bots(BotCommand::Forget(id));
							})),
					),
			)
		});
		section.children(corrections)
	}

	fn friend(&self, index: usize, friend: &Friend, cx: &App) -> Option<Stateful<Div>> {
		let theme = cx.theme();
		let now = self.state.read(cx).now;
		let bot = self.state.read(cx).world.bot(friend.bot)?;
		let (id, state) = (friend.bot, self.state.clone());
		Some(
			div()
				.id(("friend", index))
				.role(Role::Link)
				.aria_label(bot.name.clone())
				.tab_index(0)
				.flex()
				.items_center()
				.gap(px(10.))
				.min_h(px(42.))
				.mx(px(-8.))
				.px(px(8.))
				.rounded(px(7.))
				.hover(|style| style.bg(theme.fill_1))
				.focus_visible(|style| style.shadow(inner_line(theme.accent, 2.)))
				.child(look::bot(bot, 24., true))
				.child(
					div()
						.flex_1()
						.min_w_0()
						.child(div().truncate().child(bot.name.clone()))
						.child(
							div()
								.mt(px(1.))
								.truncate()
								.type_size(12., 16.)
								.text_color(theme.text_3)
								.child(friend.about.clone()),
						),
				)
				.child(
					div()
						.flex_none()
						.type_size(12., 16.)
						.text_color(theme.text_3)
						.child(text::talked_at(friend.at, now, cx)),
				)
				.on_click(move |_, _, cx| {
					state.update(cx, |state, cx| state.open(Screen::Bot(id), cx));
				}),
		)
	}
}

impl Render for Profile {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let world = self.state.read(cx).world.clone();
		let theme = cx.theme();
		let inside = self.state.read(cx).inside(self.bot);
		let (never, can): (Vec<_>, Vec<_>) = inside
			.abilities
			.iter()
			.partition(|ability| ability.leave == Leave::Never);
		let friends: Vec<_> = inside
			.friends
			.iter()
			.enumerate()
			.filter_map(|(index, friend)| self.friend(index, friend, cx))
			.collect();
		let dated = can
			.iter()
			.any(|ability| matches!(ability.leave, Leave::Given { .. }));
		let since = dated.then(|| {
			div()
				.relative()
				.top(px(0.5))
				.mr(px(6.))
				.type_size(12., 16.)
				.text_color(theme.text_3)
				.child(text::since(cx))
				.into_any_element()
		});
		div()
			.id("profile")
			.size_full()
			.overflow_y_scroll()
			.children(self.head(cx))
			.when(!can.is_empty(), |all| {
				all.child(section(text::can(cx), since, cx).children(rows(&can, &world, cx)))
			})
			.when(!never.is_empty(), |all| {
				all.child(
					section(text::not_its_thing(cx), None, cx).children(rows(&never, &world, cx)),
				)
			})
			.child(self.remembers(cx))
			.when(!friends.is_empty(), |all| {
				all.child(section(text::has_talked_with(cx), None, cx).children(friends))
			})
	}
}

fn section(name: &'static str, tool: Option<AnyElement>, cx: &App) -> Div {
	div()
		.pt(px(14.))
		.px(px(16.))
		.pb(px(15.))
		.border_t_1()
		.border_color(cx.theme().line_1)
		.child(
			div()
				.flex()
				.items_center()
				.min_h(px(24.))
				.mb(px(5.))
				.child(div().weight(600.).child(name))
				.children(tool.map(|tool| div().ml_auto().mr(px(-6.)).child(tool))),
		)
}

fn rows(abilities: &[&Ability], world: &World, cx: &App) -> Vec<Stateful<Div>> {
	let rows = abilities.iter().enumerate();
	rows.map(|(index, ability)| self::ability(index, ability, world, cx))
		.collect()
}

/// What it can or can't do. It changes only by talking with the bot, so nothing here is a button.
fn ability(index: usize, ability: &Ability, world: &World, cx: &App) -> Stateful<Div> {
	let theme = cx.theme();
	let lets = ability
		.power
		.as_ref()
		.map(|power| text::power(power, world, cx));
	let (glyph, size, color) = match ability.leave {
		Leave::Given { .. } => (IconName::Check, 13., theme.ok),
		Leave::Ask => (IconName::Question, 15., theme.text_2),
		Leave::Never => (IconName::Close, 13., theme.text_3),
	};
	let sign = div()
		.flex_none()
		.w(px(15.))
		.flex()
		.justify_center()
		.child(icon(glyph).size(size).color(color));
	let sign = if ability.leave == Leave::Ask {
		hint(("asks", index), text::asks_first(cx))
			.side(HintSide::Above)
			.align(HintAlign::Left)
			.child(sign)
			.into_any_element()
	} else {
		sign.into_any_element()
	};
	let note = match ability.leave {
		Leave::Given { since, per_day } => {
			let since = text::short_date(since, cx);
			Some(match per_day {
				Some(times) => format!("{}, {since}", text::times_a_day(times as usize, cx)),
				None => since,
			})
		}
		_ => None,
	};
	// The words of a bot can say less than what it is let to do, so ours are always at hand.
	let words = match lets {
		Some(lets) if ability.text.is_empty() => div().child(lets).into_any_element(),
		Some(lets) => hint(("lets", index), lets)
			.side(HintSide::Above)
			.align(HintAlign::Left)
			.child(div().child(ability.text.clone()))
			.into_any_element(),
		None => div().child(ability.text.clone()).into_any_element(),
	};
	div()
		.id(("ability", index))
		.flex()
		.items_center()
		.gap(px(10.))
		.min_h(px(30.))
		.py(px(6.))
		.when(ability.leave == Leave::Never, |row| {
			row.text_color(theme.text_2)
		})
		.child(sign)
		.child(div().flex_1().min_w_0().type_size(13., 18.).child(words))
		.children(note.map(|note| {
			div()
				.flex_none()
				.type_size(12., 16.)
				.tabular()
				.text_color(theme.text_3)
				.child(note)
		}))
}
