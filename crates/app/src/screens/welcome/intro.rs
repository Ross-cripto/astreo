//! The first thing Astreo shows: the bot, and the stars that build something around it.

use std::time::Duration;

use astreo_ui::{BotColor, BotMotion, BotPlace, FULL, LITTLE, LiveBot, TextExt, Theme};
use gpui::{
	App, Context, EventEmitter, FocusHandle, Hsla, MouseButton, MouseMoveEvent, Pixels, Point,
	Render, Role, StyleRefinement, Subscription, Task, Window, canvas, div, linear_color_stop,
	linear_gradient_stops, prelude::*, px, relative, rgb, white,
};

use super::{
	constellation::{Constellation, Figure, Stage, circle},
	motion::{Clock, Glide, paint_again},
};
use crate::{chrome::is_drawing, text::welcome as text};

/// The person wants to begin.
pub struct Begin;

pub struct Intro {
	clock: Clock,
	bot: LiveBot,
	constellation: Constellation,
	sky: gpui::Entity<Sky>,
	/// Which of [`Figure::ALL`] is or was built last.
	figure: usize,
	stage: Stage,
	/// What happens later, and when.
	plans: Vec<(f32, Plan)>,
	/// Where the pointer was seen last, and when.
	pointer: Option<(Point<Pixels>, f32)>,
	button: FocusHandle,
	button_size: Glide,
	over: bool,
	focused: bool,
	leaving: bool,
	still: bool,
	/// Wakes the screen for what comes after a while with nothing moving.
	wake: Option<Task<()>>,
	_activation: Subscription,
}

impl EventEmitter<Begin> for Intro {}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Plan {
	Wink,
	Build,
	BuildNext,
	/// It is built: the bot jumps and looks at the person.
	Rejoice,
	Land,
	Leave,
}

const BOT: f32 = 172.;
/// The height the scene was drawn for. In less, everything around the bot is smaller.
const ROOM: f32 = 800.;
const INK: u32 = 0xf5f5f7;
const RING: u32 = 0xcec7ff;

impl Intro {
	pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
		let still = cx.reduce_motion();
		let mut bot = LiveBot::new(BotColor::LAVENDER, LITTLE);
		bot.set_still(still);
		let mut clock = Clock::default();
		clock.run(window.is_window_active());
		Self {
			clock,
			bot,
			constellation: Constellation::new(Stage::default(), still),
			sky: cx.new(|_| Sky),
			figure: 0,
			stage: Stage::default(),
			plans: if still {
				Vec::new()
			} else {
				vec![(0.25, Plan::Wink), (0.45, Plan::Build)]
			},
			pointer: None,
			button: cx.focus_handle().tab_stop(true),
			button_size: Glide::new(1., 0.2),
			over: false,
			focused: false,
			leaving: false,
			still,
			wake: None,
			_activation: cx.observe_window_activation(window, |this, window, cx| {
				this.clock.run(window.is_window_active());
				cx.notify();
			}),
		}
	}

	fn bot_place(&self, higher: f32) -> BotPlace {
		BotPlace {
			x: self.stage.x,
			y: self.stage.y - higher,
			size: self.stage.scale * 184.,
		}
	}

	fn fit(&mut self, window: &Window, now: f32) {
		let size = window.viewport_size();
		let (width, height) = (f32::from(size.width), f32::from(size.height));
		let stage = Stage {
			width,
			height,
			x: width / 2.,
			y: height * 0.36,
			scale: BOT / 184. * (height / ROOM).min(1.),
		};
		if stage == self.stage {
			return;
		}
		self.stage = stage;
		self.constellation.set_stage(stage);
		self.bot.stand(self.bot_place(0.));
		if self.still && self.constellation.figure().is_none() {
			self.figure = Figure::ALL.len() - 1;
			self.constellation.build(Figure::Rocket, false, now);
			self.rise(1., now);
		}
	}

	fn plan(&mut self, seconds: f32, plan: Plan, now: f32) {
		self.plans.push((now + seconds, plan));
	}

	/// There is more liquid with each thing it builds.
	fn rise(&mut self, seconds: f32, now: f32) {
		let share = (self.figure + 1) as f32 / Figure::ALL.len() as f32;
		self.bot
			.fill(LITTLE + (FULL - LITTLE) * share, seconds, now);
	}

	fn build(&mut self, hurried: bool, now: f32) {
		self.constellation
			.build(Figure::ALL[self.figure], hurried, now);
		self.rise(if hurried { 1. } else { 2.2 }, now);
		if self.still {
			return;
		}
		let lasts = self.constellation.done() - now;
		self.plan(lasts + 0.06, Plan::Rejoice, now);
		// It shows them once and stays with the rocket.
		if !hurried && self.figure + 1 < Figure::ALL.len() {
			self.plan(lasts + 1.9, Plan::BuildNext, now);
		}
	}

	fn jump(&mut self, share: f32, now: f32) {
		let higher = self.bot_place(0.).size * share;
		self.bot.wink(now);
		self.bot.go(
			self.bot_place(higher),
			BotMotion::Ease { seconds: 0.2 },
			now,
		);
		self.plan(0.18, Plan::Land, now);
	}

	/// It looks at what is being built and, if nothing is, at whoever moves the pointer.
	fn look(&mut self, now: f32) {
		if let Some((x, y)) = self.constellation.tip(now) {
			self.bot.look(x / 260., y / 240.);
		} else if let Some((pointer, seen)) = self.pointer
			&& !self.still
			&& now - seen < 4.
		{
			let BotPlace { x, y, size } = self.bot_place(0.);
			let far = size * 1.7;
			self.bot.look(
				(f32::from(pointer.x) - x) / far,
				(f32::from(pointer.y) - y) / far,
			);
		}
	}

	fn carry_out(&mut self, plan: Plan, now: f32, cx: &mut Context<Self>) {
		match plan {
			Plan::Wink => self.bot.wink(now),
			Plan::Build => self.build(false, now),
			Plan::BuildNext => {
				self.figure += 1;
				self.build(false, now);
			}
			Plan::Rejoice => {
				self.bot.look(0., 0.);
				self.jump(0.1, now);
			}
			Plan::Land => self.bot.go(
				self.bot_place(0.),
				BotMotion::Spring {
					period: 0.5,
					damping: 0.45,
					seconds: 1.3,
				},
				now,
			),
			Plan::Leave => cx.emit(Begin),
		}
	}

	fn step(&mut self, now: f32, cx: &mut Context<Self>) {
		while let Some(next) = self.plans.iter().position(|(at, _)| *at <= now) {
			let (_, plan) = self.plans.remove(next);
			self.carry_out(plan, now, cx);
		}
		if now < self.constellation.done() {
			self.look(now);
		}
		self.constellation.step(now);
		self.bot.step(now);
	}

	/// Another picture at once while something moves, and if not when something will.
	fn go_on(&mut self, now: f32, window: &mut Window, cx: &mut Context<Self>) {
		self.wake = None;
		if self.still || !self.clock.runs() {
			return;
		}
		if self.constellation.moves(now) || self.bot.moves(now) || self.button_size.moves(now) {
			paint_again(cx.entity_id(), window);
			return;
		}
		let next = self
			.plans
			.iter()
			.map(|(at, _)| *at)
			.chain(self.bot.wakes_at())
			.fold(f32::INFINITY, f32::min);
		if next.is_finite() {
			let wait = Duration::from_secs_f32((next - now).max(0.));
			self.wake = Some(cx.spawn(async move |this, cx| {
				cx.background_executor().timer(wait).await;
				this.update(cx, |_, cx| cx.notify()).ok();
			}));
		}
	}

	fn build_another(&mut self, cx: &mut Context<Self>) {
		if self.leaving {
			return;
		}
		let now = self.clock.now();
		self.plans.clear();
		self.figure = (self.figure + 1) % Figure::ALL.len();
		if !self.still {
			self.jump(0.2, now);
		}
		self.build(true, now);
		cx.notify();
	}

	/// The person is about to begin: the rocket lights its fire.
	fn get_ready(&mut self, ready: bool, cx: &mut Context<Self>) {
		if self.leaving {
			return;
		}
		let now = self.clock.now();
		if ready {
			self.plans.clear();
			if self.constellation.figure() != Some(Figure::Rocket) {
				self.figure = Figure::ALL.len() - 1;
				self.build(true, now);
			}
			self.bot.stand(self.bot_place(0.));
		}
		self.constellation.burn(ready, now);
		self.bot.look(0., if ready { 1. } else { 0. });
		cx.notify();
	}

	/// The rocket goes, with the bot inside.
	pub fn begin(&mut self, cx: &mut Context<Self>) {
		if self.leaving {
			return;
		}
		self.leaving = true;
		// A clock that is stopped would never get there.
		if self.still || !self.clock.runs() {
			cx.emit(Begin);
			return;
		}
		let now = self.clock.now();
		self.plans.clear();
		if self.constellation.figure() != Some(Figure::Rocket) {
			self.figure = Figure::ALL.len() - 1;
			self.constellation.build(Figure::Rocket, true, now);
			self.rise(1., now);
		}
		self.constellation.burn(true, now);
		self.constellation.take_off(now);
		self.bot.stand(self.bot_place(0.));
		self.bot.look(0., -1.);
		self.bot.go(
			self.bot_place(self.stage.height * 1.3),
			BotMotion::Launch { seconds: 1.5 },
			now,
		);
		self.plan(1.15, Plan::Leave, now);
		cx.notify();
	}

	fn size_button(&mut self, size: f32, cx: &mut Context<Self>) {
		if !self.still {
			self.button_size.go(size, self.clock.now());
			cx.notify();
		}
	}

	fn button(&mut self, now: f32, cx: &mut Context<Self>) -> impl IntoElement {
		let size = self.button_size.at(now);
		// It grows from its centre, and what is around it does not move.
		div()
			.flex()
			.items_center()
			.justify_center()
			.h(px(48.))
			.child(
				div()
					.id("begin")
					.role(Role::Button)
					.aria_label(text::begin(cx))
					.track_focus(&self.button)
					.flex_none()
					.flex()
					.items_center()
					.justify_center()
					.h(px(48. * size))
					.px(px(28. * size))
					.rounded(px(24. * size))
					.bg(if self.over {
						white()
					} else {
						Hsla::from(rgb(0xf4f3f8))
					})
					.text_color(rgb(0x0a0a0e))
					.type_size(16. * size, 20. * size)
					.weight(600.)
					.whitespace_nowrap()
					.cursor_pointer()
					.focus_visible(|style| style.shadow(ring()))
					.on_hover(cx.listener(|this, over, _, cx| {
						this.over = *over;
						this.size_button(if *over { 1.04 } else { 1. }, cx);
						this.get_ready(*over, cx);
					}))
					.on_mouse_down(
						MouseButton::Left,
						cx.listener(|this, _, _, cx| this.size_button(0.97, cx)),
					)
					.on_mouse_up(
						MouseButton::Left,
						cx.listener(|this, _, _, cx| this.size_button(1.04, cx)),
					)
					.on_click(cx.listener(|this, _, _, cx| this.begin(cx)))
					.child(text::begin(cx)),
			)
	}
}

/// The ring of what the keyboard is on, two pixels thick and four away.
fn ring() -> Vec<gpui::BoxShadow> {
	let ring = |spread: f32, color: Hsla| {
		gpui::BoxShadow::new(px(0.), px(0.), color).spread_radius(px(spread))
	};
	vec![ring(6., rgb(RING).into()), ring(4., rgb(0x221b57).into())]
}

impl Render for Intro {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let now = self.clock.now();
		self.fit(window, now);
		let focused = self.button.is_focused(window) && window.last_input_was_keyboard();
		if focused != self.focused {
			self.focused = focused;
			self.get_ready(focused, cx);
		}
		self.step(now, cx);
		self.go_on(now, window, cx);

		let place = self.bot_place(0.);
		let this = cx.entity();
		let scene = canvas(
			|_, _, _| {},
			move |bounds, _, window, cx: &mut App| {
				let intro = this.read(cx);
				intro.constellation.paint(now, bounds, window);
				// The sky is dark in every theme.
				intro.bot.paint(now, bounds.origin, Theme::dark(), window);
			},
		)
		.absolute()
		.size_full();
		let name_top = if is_drawing(cx) { 24. } else { 44. };
		div()
			.size_full()
			.relative()
			.overflow_hidden()
			.on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
				let now = this.clock.now();
				this.pointer = Some((event.position, now));
				if !this.leaving {
					this.look(now);
					cx.notify();
				}
			}))
			.child(
				self.sky
					.clone()
					.cached(StyleRefinement::default().absolute().size_full()),
			)
			.child(scene)
			.child(
				div()
					.absolute()
					.left(px(28.))
					.top(px(name_top))
					.type_size(18., 24.)
					.weight(600.)
					.letter_spacing(-0.02)
					.text_color(rgb(INK))
					.child("Astreo"),
			)
			.child(
				div()
					.id("build-another")
					.role(Role::Button)
					.aria_label(text::build_another(cx))
					.absolute()
					.left(px(place.x - place.size / 2.))
					.top(px(place.y - place.size / 2.))
					.size(px(place.size))
					.rounded_full()
					.cursor_pointer()
					.on_click(cx.listener(|this, _, _, cx| this.build_another(cx))),
			)
			.child(
				div()
					.absolute()
					.left_0()
					.right_0()
					.top(relative(0.7))
					.flex()
					.flex_col()
					.items_center()
					.gap(px(30.))
					.px(px(24.))
					.child(
						div()
							.text_center()
							.h(px(70.4))
							.type_size(64., 69.4)
							.weight(600.)
							.letter_spacing(-0.035)
							.text_color(rgb(INK))
							.child("Build something great"),
					)
					.child(self.button(now, cx)),
			)
	}
}

/// What is behind and never moves: the night and its far stars.
struct Sky;

impl Render for Sky {
	fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
		let night = linear_gradient_stops(
			180.,
			&[
				linear_color_stop(rgb(0x0a0a0e), 0.),
				linear_color_stop(rgb(0x141029), 0.48),
				linear_color_stop(rgb(0x251d5c), 0.82),
				linear_color_stop(rgb(0x3b2f92), 1.),
			],
		);
		div().size_full().bg(night).child(
			canvas(
				|_, _, _| {},
				|bounds, _, window, _| {
					let (width, height) =
						(f32::from(bounds.size.width), f32::from(bounds.size.height));
					// They cover the window, and what does not fit stays out at both sides.
					let scale = (width / 1440.).max(height / 900.);
					let (left, top) = ((width - 1440. * scale) / 2., (height - 900. * scale) / 2.);
					for (x, y, radius, shine) in FAR_STARS {
						circle(
							bounds,
							(left + x * scale, top + y * scale),
							radius * scale,
							white().opacity(shine),
							window,
						);
					}
				},
			)
			.size_full(),
		)
	}
}

/// Across and down in 1440 × 900, how big and how bright.
#[rustfmt::skip]
const FAR_STARS: [(f32, f32, f32, f32); 110] = [
	(656., 285., 1., 0.26), (1201., 76., 1., 0.41), (1117., 35., 0.8, 0.25), (772., 512., 0.6, 0.19),
	(579., 219., 0.6, 0.34), (1169., 23., 0.6, 0.27), (371., 12., 1., 0.33), (843., 79., 0.6, 0.42),
	(720., 352., 1., 0.28), (594., 280., 0.6, 0.33), (470., 95., 0.8, 0.19), (805., 40., 0.6, 0.51),
	(566., 562., 0.6, 0.11), (1298., 19., 1., 0.58), (581., 27., 0.6, 0.5), (408., 32., 0.8, 0.2),
	(598., 536., 0.6, 0.12), (180., 22., 1., 0.26), (800., 216., 0.6, 0.45), (1085., 199., 1., 0.19),
	(613., 87., 0.8, 0.49), (1363., 306., 0.6, 0.19), (577., 486., 0.6, 0.1), (241., 212., 0.6, 0.39),
	(488., 130., 0.6, 0.2), (326., 335., 0.6, 0.28), (546., 219., 1., 0.4), (227., 180., 0.6, 0.26),
	(352., 318., 0.6, 0.17), (895., 281., 1., 0.38), (860., 200., 0.6, 0.19), (737., 108., 1., 0.27),
	(1158., 309., 0.8, 0.27), (1301., 577., 0.6, 0.1), (800., 485., 0.6, 0.14), (1285., 83., 0.6, 0.21),
	(600., 105., 0.6, 0.24), (542., 293., 0.6, 0.16), (231., 217., 0.8, 0.35), (979., 301., 0.6, 0.29),
	(1293., 232., 0.8, 0.36), (1346., 9., 0.6, 0.39), (1032., 142., 0.6, 0.19), (782., 403., 0.6, 0.29),
	(1282., 160., 1., 0.46), (1222., 198., 0.6, 0.43), (819., 327., 1., 0.22), (60., 26., 0.6, 0.44),
	(1388., 505., 0.8, 0.16), (1038., 299., 1., 0.26), (776., 259., 0.6, 0.23), (162., 10., 0.6, 0.39),
	(875., 535., 0.8, 0.23), (541., 55., 0.6, 0.38), (1064., 155., 1., 0.33), (370., 190., 0.8, 0.22),
	(626., 452., 0.6, 0.28), (564., 300., 0.8, 0.19), (225., 160., 0.6, 0.4), (1329., 119., 0.6, 0.21),
	(681., 538., 1., 0.14), (747., 359., 1., 0.2), (1165., 120., 0.6, 0.41), (424., 161., 0.6, 0.37),
	(592., 76., 0.8, 0.27), (234., 17., 0.6, 0.37), (896., 347., 0.8, 0.36), (970., 81., 1., 0.28),
	(1010., 416., 0.6, 0.15), (412., 157., 0.6, 0.3), (1115., 524., 0.6, 0.15), (1251., 181., 1., 0.3),
	(890., 527., 1., 0.17), (927., 249., 0.8, 0.28), (925., 83., 0.6, 0.26), (1261., 579., 0.8, 0.15),
	(1114., 143., 0.6, 0.29), (155., 212., 1., 0.39), (703., 11., 0.6, 0.37), (91., 268., 0.6, 0.27),
	(1397., 520., 1., 0.24), (710., 556., 0.6, 0.19), (638., 284., 0.6, 0.28), (1185., 285., 0.8, 0.32),
	(1336., 498., 0.6, 0.14), (234., 276., 0.8, 0.3), (315., 270., 0.6, 0.31), (81., 571., 1., 0.15),
	(1382., 46., 0.6, 0.45), (132., 272., 1., 0.4), (1127., 190., 0.6, 0.31), (215., 207., 1., 0.32),
	(190., 199., 0.6, 0.44), (218., 433., 0.6, 0.11), (254., 7., 0.8, 0.33), (524., 324., 0.6, 0.26),
	(831., 484., 0.8, 0.22), (993., 504., 0.6, 0.15), (603., 266., 0.6, 0.29), (1212., 269., 0.6, 0.29),
	(1195., 319., 0.6, 0.19), (1046., 455., 0.6, 0.16), (470., 536., 0.6, 0.21), (307., 36., 0.6, 0.24),
	(163., 181., 1., 0.43), (614., 440., 0.6, 0.14), (893., 447., 0.6, 0.14), (967., 528., 0.8, 0.1),
	(728., 418., 0.6, 0.28), (696., 10., 1., 0.26),
];
