//! What is in the place of the tasks of a bot that has none: the days of a week, which the person
//! chooses, and the bot that comes to each.

use std::time::Duration;

use astreo_engine::{
	BotId,
	bots::{Day, Days, Hour, Schedule},
};
use astreo_ui::{ActiveTheme, ButtonKind, TextExt, button, curve, edge};
use gpui::{
	Animation, AnimationExt, AnyElement, App, Context, Div, ElementId, Entity, EventEmitter,
	Render, Role, Stateful, Toggled, Window, div, linear, prelude::*, px,
};

use crate::{AppState, look, text::bots as text};

/// At what time it does what it is given here. The person changes it in the task.
const MORNING: Hour = Hour::new(9, 0);

pub(super) struct Week {
	bot: BotId,
	state: Entity<AppState>,
	days: Days,
	/// Which day the big bot looks at.
	looks: Moves<f32>,
	places: [Moves<Pose>; 7],
	over: Option<Day>,
}

/// The person wants to give it a task for those days.
pub(super) struct Given(pub Schedule);

impl EventEmitter<Given> for Week {}

/// Something that goes from how it was to how it is.
#[derive(Clone, Copy)]
struct Moves<T> {
	from: T,
	to: T,
	turns: usize,
}

impl<T: Copy + PartialEq> Moves<T> {
	fn still(at: T) -> Self {
		Self {
			from: at,
			to: at,
			turns: 0,
		}
	}

	fn go(&mut self, to: T) {
		if self.to != to {
			*self = Self {
				from: self.to,
				to,
				turns: self.turns + 1,
			};
		}
	}
}

/// How a day is: with the bot in it, with the bot about to come, or with nobody.
#[derive(Clone, Copy, PartialEq)]
struct Pose {
	opacity: f32,
	scale: f32,
	down: f32,
	/// How much is seen of the circle around nobody, and of the one behind the bot.
	around: f32,
	behind: f32,
}

impl Pose {
	const NOBODY: Self = Self {
		opacity: 0.,
		scale: 0.5,
		down: 5.,
		around: 1.,
		behind: 0.,
	};
	const COMING: Self = Self {
		opacity: 0.4,
		scale: 0.82,
		down: 0.,
		..Self::NOBODY
	};
	const THERE: Self = Self {
		opacity: 1.,
		scale: 1.,
		down: 0.,
		around: 0.,
		behind: 1.,
	};
}

const COMES: Duration = Duration::from_millis(380);
const TURNS: Duration = Duration::from_millis(300);
const EASE_OUT: [f32; 4] = [0., 0., 0.58, 1.];

fn between(from: f32, to: f32, share: f32) -> f32 {
	from + (to - from) * share
}

impl Moves<Pose> {
	/// Each part of it takes its own time.
	fn at(self, share: f32) -> Pose {
		let passed = share * COMES.as_secs_f32();
		let (from, to) = (self.from, self.to);
		let springs = curve([0.3, 1.5, 0.5, 1.], share);
		let shows = curve(EASE_OUT, passed / 0.16);
		let circles = curve(EASE_OUT, passed / 0.2);
		Pose {
			opacity: between(from.opacity, to.opacity, shows),
			scale: between(from.scale, to.scale, springs),
			down: between(from.down, to.down, springs),
			around: between(from.around, to.around, circles),
			behind: between(from.behind, to.behind, circles),
		}
	}
}

impl Week {
	pub(super) fn new(bot: BotId, state: Entity<AppState>) -> Self {
		let days: Days = [Day::Friday].into_iter().collect();
		Self {
			bot,
			state,
			days,
			looks: Moves::still(Day::Friday as u8 as f32),
			places: Day::ALL.map(|day| Moves::still(pose(days.has(day), false))),
			over: None,
		}
	}

	fn toggle(&mut self, day: Day, cx: &mut Context<Self>) {
		self.days.toggle(day);
		self.looks.go(f32::from(day as u8));
		self.follow(cx);
	}

	fn hover(&mut self, day: Day, over: bool, cx: &mut Context<Self>) {
		if over {
			self.over = Some(day);
		} else if self.over == Some(day) {
			self.over = None;
		}
		self.follow(cx);
	}

	fn follow(&mut self, cx: &mut Context<Self>) {
		for (day, place) in Day::ALL.into_iter().zip(&mut self.places) {
			place.go(pose(self.days.has(day), self.over == Some(day)));
		}
		cx.notify();
	}

	/// The bot, which turns its eyes to the last day that changed.
	fn face(&self, cx: &App) -> Option<AnyElement> {
		let bot = self.state.read(cx).world.bot(self.bot)?;
		let (looks, face) = (self.looks, look::bot(bot, 112., true));
		let gaze = |day: f32| -2.3 + 0.53 * day;
		if looks.turns == 0 || cx.reduce_motion() {
			return Some(face.looking(gaze(looks.to), 0.9).into_any_element());
		}
		let (shape, color) = (look::bot_shape(bot.shape), bot.color);
		let turning = div().size(px(112.)).with_animation(
			("looks", looks.turns),
			Animation::new(TURNS).with_easing(linear),
			move |place, share| {
				let share = curve([0.16, 1., 0.3, 1.], share);
				let day = between(looks.from, looks.to, share);
				let face = astreo_ui::bot("week-bot", shape, astreo_ui::BotColor(color), 112.);
				place.child(face.looking(gaze(day), 0.9))
			},
		);
		Some(turning.into_any_element())
	}

	fn day(&self, day: Day, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let at = day as usize;
		let there = self.days.has(day);
		let place = self.places[at];
		let bot = self.state.read(cx).world.bot(self.bot);
		let bot = bot.map(|bot| (look::bot_shape(bot.shape), astreo_ui::BotColor(bot.color)));
		let around = if self.over == Some(day) {
			theme.text_2
		} else {
			theme.text_3
		};
		let behind = theme.fill_2;
		let picture = move |pose: Pose| {
			let size = 34. * pose.scale;
			let bot = bot.filter(|_| pose.opacity > 0.).map(|(shape, color)| {
				div()
					.relative()
					.top(px(pose.down))
					.opacity(pose.opacity)
					.child(astreo_ui::bot(("day-bot", at), shape, color, 34.).stretched(size))
			});
			div()
				.size(px(48.))
				.flex()
				.items_center()
				.justify_center()
				.rounded_full()
				.bg(behind.opacity(pose.behind))
				.border(px(1.5))
				.border_dashed()
				.border_color(around.opacity(pose.around))
				.children(bot)
		};
		let circle = if place.turns == 0 || cx.reduce_motion() {
			picture(place.to).into_any_element()
		} else {
			div()
				.with_animation(
					(ElementId::from(("comes", at)), place.turns.to_string()),
					Animation::new(COMES).with_easing(linear),
					move |circle, share| circle.child(picture(place.at(share))),
				)
				.into_any_element()
		};
		let button: Stateful<Div> = div()
			.id(("day", at))
			.debug_selector(|| format!("day-{at}"))
			.role(Role::Button)
			.aria_label(text::day_name(day, cx))
			.aria_toggled(if there { Toggled::True } else { Toggled::False })
			.tab_index(0)
			.size(px(48.))
			.rounded_full()
			.focus_visible(|style| style.shadow(edge(theme.accent)))
			.on_hover(cx.listener(move |this, over: &bool, _, cx| this.hover(day, *over, cx)))
			.on_click(cx.listener(move |this, _, _, cx| this.toggle(day, cx)))
			.child(circle);
		div()
			.flex()
			.flex_col()
			.items_center()
			.gap(px(8.))
			.child(
				div()
					.type_size(12., 16.)
					.text_color(theme.text_2)
					.child(text::day_letter(day, cx)),
			)
			.child(button)
	}
}

fn pose(there: bool, over: bool) -> Pose {
	match (there, over) {
		(true, _) => Pose::THERE,
		(false, true) => Pose::COMING,
		(false, false) => Pose::NOBODY,
	}
}

impl Render for Week {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let days = Day::ALL.map(|day| self.day(day, cx));
		div()
			.size_full()
			.flex()
			.flex_col()
			.items_center()
			.justify_center()
			.pb(px(30.))
			.child(div().size(px(112.)).children(self.face(cx)))
			.child(div().flex().gap(px(8.)).mt(px(30.)).children(days))
			.child(
				div()
					.mt(px(24.))
					.h(px(28.))
					.type_size(20., 28.)
					.weight(600.)
					.letter_spacing(-0.015)
					.child(text::which_days(self.days, cx)),
			)
			.child(
				div().mt(px(16.)).debug_selector(|| "give".into()).child(
					button("give-task", text::give_it_a_task(cx))
						.kind(ButtonKind::Main)
						.height(36.)
						.roomy()
						.on_click(cx.listener(|this, _, _, cx| {
							cx.emit(Given(Schedule::on(this.days, MORNING)));
						})),
				),
			)
	}
}

#[cfg(test)]
mod tests {
	use std::time::{Duration, Instant, SystemTime};

	use astreo_engine::{
		Engine,
		sample::{self, BotScene},
	};
	use gpui::{Modifiers, TestAppContext, VisualTestContext};

	use super::*;
	use crate::screens::bots::chat::jobs::Jobs;

	fn click(id: &'static str, cx: &mut VisualTestContext) {
		let bounds = cx.debug_bounds(id).expect("it is drawn");
		cx.simulate_click(bounds.center(), Modifiers::none());
	}

	#[gpui::test]
	fn the_first_task_is_for_the_days_that_were_chosen(cx: &mut TestAppContext) {
		// The engine answers from its own thread.
		cx.executor().allow_parking();
		let (data, bot) = sample::bot_scene(BotScene::Jobless, SystemTime::now());
		let state = cx.update(|cx| {
			crate::prepare(cx);
			crate::start(Engine::start(data), cx)
		});
		let of_window = state.clone();
		let (_, cx) = cx.add_window_view(|window, cx| Jobs::new(bot, of_window, window, cx));
		let start = Instant::now();
		while cx.debug_bounds("give").is_none() {
			assert!(start.elapsed() < Duration::from_secs(5), "no bot came");
			std::thread::sleep(Duration::from_millis(2));
			cx.run_until_parked();
		}
		// Friday is chosen from the start, and a day chosen twice is not.
		for day in ["day-0", "day-2", "day-2"] {
			click(day, cx);
		}
		click("give", cx);
		cx.simulate_input("Look at the flights");
		cx.simulate_keystrokes("enter");
		let days = [Day::Monday, Day::Friday].into_iter().collect();
		let given = Schedule::Days { days, at: MORNING };
		loop {
			cx.run_until_parked();
			let inside = state.read_with(cx, |state, _| state.inside(bot));
			if let [job] = &inside.jobs[..] {
				assert_eq!(job.when, given);
				break;
			}
			assert!(start.elapsed() < Duration::from_secs(5), "no task came");
			std::thread::sleep(Duration::from_millis(2));
		}
	}
}
