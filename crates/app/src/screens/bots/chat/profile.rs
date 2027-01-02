//! Who a bot is: its name and face, what it can do, what it remembers and who it has talked with.

use astreo_engine::{
	BotId, LineId, World,
	bots::{Ability, BotCommand, Deed, Friend, Held, Hold, Inside, Leave, Owner, Power},
};
use astreo_ui::{
	ActiveTheme, Field, FieldEvent, HintAlign, HintSide, IconName, Menu, MenuHandle, TextExt,
	button, hint, icon, icon_button, menu, menu_item,
};
use gpui::{
	AnyElement, App, Context, Div, Entity, Focusable, Render, Role, SharedString, Stateful,
	Subscription, Window, div, prelude::*, px,
};

use super::{
	face::{change, choices, face_of, give_face},
	inner_line,
	jobs::writing,
};
use crate::{
	AppState, Changed, Screen, look,
	screens::bots::acts,
	text::{bots as text, time},
};

/// A line of what it remembers, while the person corrects it.
struct Correction {
	line: LineId,
	/// What the line said when the person began, to know what is of them.
	was: String,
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
			let mut known = self.corrections.iter_mut();
			if let Some(known) = known.find(|known| known.line == line.id) {
				let text = known.field.read(cx).text();
				if text == known.was && text != line.text {
					known
						.field
						.update(cx, |field, cx| field.set_text(&line.text, window, cx));
				}
				if text == known.was || text.trim() == line.text {
					known.was = line.text.clone();
				}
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
			let subscription = cx.subscribe(&field, move |this, _, event, cx| match event {
				FieldEvent::Blurred | FieldEvent::Sent => {
					let known = this.corrections.iter().find(|known| known.line == id);
					if let Some(known) = known {
						this.correct(known, cx);
					}
				}
				FieldEvent::Cancelled => this.stop_correcting(cx),
				_ => {}
			});
			self.corrections.push(Correction {
				line: id,
				was: line.text.clone(),
				field,
				_subscription: subscription,
			});
		}
		if self.corrections.is_empty() {
			self.correcting = false;
		}
	}

	/// Only what the person wrote: the line may say something newer than what they see.
	fn correct(&self, correction: &Correction, cx: &App) {
		let state = self.state.read(cx);
		let owner = Owner::Bot(self.bot);
		let line = correction.line;
		let known = state.memory.of(owner).find(|known| known.id == line);
		let text = correction.field.read(cx).text();
		let text = text.trim();
		if known.is_some_and(|known| known.text != text)
			&& text != correction.was
			&& !text.is_empty()
		{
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
			self.correct(correction, cx);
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

	/// What it can or can't do. By talking with the bot it only gets less, and so it does here, except
	/// that what is not its thing can be asked about again.
	fn ability(
		&self,
		index: usize,
		ability: &Ability,
		inside: &Inside,
		world: &World,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Stateful<Div> {
		let group = SharedString::from(format!("ability-{index}"));
		let (acts, shows) = acts(group.clone(), window, cx);
		let menu = window.use_keyed_state(("lowers", index), cx, |_, cx| MenuHandle::new(cx));
		let menu = menu.read(cx).clone();
		let shows = shows || menu.is_open(cx);
		let lowers = self.lowers(&menu, ability, inside, world, cx);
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
				let since = time::on(since, cx);
				Some(match per_day {
					Some(times) => format!("{}, {since}", text::times_a_day(times as usize, cx)),
					None => since,
				})
			}
			_ => None,
		};
		// The words of a bot can say less than what it is let to do, so ours are always at hand.
		let words = match lets {
			Some(lets) if ability.text.is_empty() || lets == ability.text => {
				div().child(lets).into_any_element()
			}
			Some(lets) => hint(("lets", index), lets)
				.side(HintSide::Above)
				.align(HintAlign::Left)
				.child(div().child(ability.text.clone()))
				.into_any_element(),
			None => div().child(ability.text.clone()).into_any_element(),
		};
		let only = (!ability.only.is_empty()).then(|| {
			div()
				.mt(px(1.))
				.type_size(12., 16.)
				.text_color(theme.text_3)
				.child(ability.only.clone())
		});
		div()
			.id(("ability", index))
			.group(group.clone())
			.relative()
			.flex()
			.items_center()
			.gap(px(10.))
			.min_h(px(30.))
			.py(px(6.))
			.when(ability.leave == Leave::Never, |row| {
				row.text_color(theme.text_2)
			})
			.child(sign)
			.child(
				div()
					.flex_1()
					.min_w_0()
					.type_size(13., 18.)
					.child(words)
					.children(only),
			)
			.children(note.map(|note| {
				div()
					.flex_none()
					.type_size(12., 16.)
					.tabular()
					.text_color(theme.text_3)
					.when(shows, |note| note.opacity(0.))
					.group_hover(group.clone(), |style| style.opacity(0.))
					.child(note)
			}))
			.child(
				div()
					.id("acts")
					.debug_selector(move || format!("lower-{index}"))
					.track_focus(&acts)
					.absolute()
					.right(px(-6.))
					.top_0()
					.bottom_0()
					.flex()
					.items_center()
					.when(!shows, |acts| acts.opacity(0.))
					.group_hover(group, |style| style.opacity(1.))
					.child(lowers),
			)
	}

	fn lowers(
		&self,
		open: &MenuHandle,
		ability: &Ability,
		inside: &Inside,
		world: &World,
		cx: &App,
	) -> Menu {
		let what = match &ability.power {
			Some(power) => Held::Power(power.clone()),
			None => Held::Said(ability.text.clone()),
		};
		let holds = |label: String, what: Held, hold: Hold| {
			let (state, bot) = (self.state.clone(), self.bot);
			menu_item(label, move |_, cx| {
				state.read(cx).send_bots(BotCommand::Hold {
					bot,
					what: what.clone(),
					hold,
				});
			})
		};
		// Of all of them, it can also be only one.
		let apart = match ability.power {
			Some(Power::Everywhere { deed }) if ability.leave != Leave::Never => {
				let one = |project| match deed {
					Deed::Read => Some(Power::Read { project }),
					Deed::Run => Some(Power::Run { project }),
					Deed::OpenTasks => Some(Power::OpenTasks { project }),
					Deed::Browse => None,
				};
				let all = world.projects.iter().filter_map(|project| {
					let power = one(project.id)?;
					let never = |it: &Ability| {
						it.leave == Leave::Never && it.power.as_ref() == Some(&power)
					};
					let name = text::never_in(&project.name, cx);
					(!inside.abilities.iter().any(never))
						.then(|| holds(name, Held::Power(power), Hold::Never))
				});
				all.collect()
			}
			_ => Vec::new(),
		};
		let apart = apart.into_iter().enumerate();
		let apart = apart.map(|(at, item)| if at == 0 { item.apart() } else { item });
		menu(
			"lowers",
			text::change_what_it_may(cx),
			icon_button("lower", IconName::More, text::change_what_it_may(cx))
				.size(24., 13.)
				.hint(HintSide::Above, HintAlign::Right),
		)
		.handle(open)
		.place(HintSide::Below, HintAlign::Right)
		.item(
			holds(text::ask_each_time(cx).into(), what.clone(), Hold::Ask)
				.chosen(ability.leave == Leave::Ask),
		)
		.item(
			holds(text::never(cx).into(), what, Hold::Never).chosen(ability.leave == Leave::Never),
		)
		.items(apart)
	}
}

impl Render for Profile {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let world = self.state.read(cx).world.clone();
		let inside = self.state.read(cx).inside(self.bot);
		let (never, can): (Vec<_>, Vec<_>) =
			(inside.all_abilities().into_iter()).partition(|ability| ability.leave == Leave::Never);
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
				.text_color(cx.theme().text_3)
				.child(text::since(cx))
				.into_any_element()
		});
		let mut rows = |abilities: &[Ability], first: usize| -> Vec<_> {
			let rows = abilities.iter().enumerate();
			rows.map(|(index, ability)| {
				self.ability(first + index, ability, &inside, &world, window, cx)
			})
			.collect()
		};
		let (can, never) = (rows(&can, 0), rows(&never, can.len()));
		div()
			.id("profile")
			.size_full()
			.overflow_y_scroll()
			.children(self.head(cx))
			.when(!can.is_empty(), |all| {
				all.child(section(text::can(cx), since, cx).children(can))
			})
			.when(!never.is_empty(), |all| {
				all.child(section(text::not_its_thing(cx), None, cx).children(never))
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

#[cfg(test)]
mod tests {
	use std::time::{Duration, Instant, SystemTime};

	use astreo_engine::{
		Engine,
		sample::{self, BotScene},
	};
	use gpui::{Modifiers, TestAppContext};

	use super::*;

	#[gpui::test]
	fn what_a_bot_may_do_is_taken_back_on_its_row(cx: &mut TestAppContext) {
		// The engine answers from its own thread.
		cx.executor().allow_parking();
		let (data, bot) = sample::bot_scene(BotScene::Grows, SystemTime::now());
		let state = cx.update(|cx| {
			crate::prepare(cx);
			crate::start(Engine::start(data), cx)
		});
		let of_window = state.clone();
		let (_, cx) = cx.add_window_view(|window, cx| Profile::new(bot, of_window, window, cx));
		let start = Instant::now();
		let leave = |at: usize, wanted: Leave, cx: &mut gpui::VisualTestContext| {
			loop {
				cx.run_until_parked();
				let inside = state.read_with(cx, |state, _| state.inside(bot));
				if inside.abilities.get(at).map(|it| it.leave) == Some(wanted) {
					break;
				}
				assert!(
					start.elapsed() < Duration::from_secs(5),
					"{wanted:?} never came"
				);
				std::thread::sleep(Duration::from_millis(2));
			}
		};
		// The fourth one is to open tasks, and it asks for each.
		leave(3, Leave::Ask, cx);
		let button = cx.debug_bounds("lower-3").expect("it is drawn");
		cx.simulate_click(button.center(), Modifiers::none());
		cx.run_until_parked();
		cx.simulate_keystrokes("down enter");
		leave(3, Leave::Never, cx);
	}

	#[gpui::test]
	fn a_correction_writes_only_over_what_the_person_read(cx: &mut TestAppContext) {
		cx.executor().allow_parking();
		let (data, bot) = sample::bot_scene(BotScene::Grows, SystemTime::now());
		let state = cx.update(|cx| {
			crate::prepare(cx);
			crate::start(Engine::start(data), cx)
		});
		let of_window = state.clone();
		let (profile, cx) =
			cx.add_window_view(|window, cx| Profile::new(bot, of_window, window, cx));
		let owner = Owner::Bot(bot);
		let start = Instant::now();
		let says = |line: LineId, text: &str, cx: &mut gpui::VisualTestContext| {
			loop {
				cx.run_until_parked();
				let now = state.read_with(cx, |state, _| state.memory.line(line).cloned());
				if now.is_some_and(|line| line.text == text) {
					break;
				}
				assert!(
					start.elapsed() < Duration::from_secs(5),
					"{text} never came"
				);
				std::thread::sleep(Duration::from_millis(2));
			}
		};
		let write = |line: LineId, text: &str, cx: &mut gpui::VisualTestContext| {
			let (line, text) = (Some(line), text.to_owned());
			state.read_with(cx, |state, _| {
				state.send_bots(BotCommand::Write { owner, line, text });
			});
		};
		let (read, written) = loop {
			cx.run_until_parked();
			let lines: Vec<_> = state.read_with(cx, |state, _| {
				state.memory.of(owner).map(|line| line.id).collect()
			});
			if let [read, written, ..] = lines[..] {
				break (read, written);
			}
			assert!(start.elapsed() < Duration::from_secs(5), "no memory came");
			std::thread::sleep(Duration::from_millis(2));
		};
		profile.update_in(cx, |profile, window, cx| {
			profile.start_correcting(window, cx);
			let known = &profile.corrections[1];
			assert_eq!(known.line, written);
			known.field.update(cx, |field, cx| {
				field.set_text("It is of the person", window, cx)
			});
		});
		write(read, "It is newer", cx);
		write(written, "It is newer too", cx);
		says(written, "It is newer too", cx);
		profile.update(cx, |profile, cx| profile.finish_correcting(cx));
		says(written, "It is of the person", cx);
		says(read, "It is newer", cx);
	}
}
