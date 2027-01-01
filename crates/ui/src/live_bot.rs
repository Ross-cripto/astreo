//! A bot as big as a hand, alive: its liquid falls behind when it moves, and its eyes follow things.
//!
//! [`bot`](crate::bot) is the same face, small and still. This one is the ball only, and it is not
//! an element: who shows it keeps it, tells it where to be and what time it is, and paints it.

use std::f32::consts::{PI, TAU};

use gpui::{
	Bounds, ContentMask, Corners, Hsla, LineCap, Path, PathBuilder, PathStyle, Pixels, Point,
	StrokeOptions, Window, fill, linear_color_stop, linear_gradient_stops, point, px, size, white,
};

use crate::{BotColor, Theme, bot::blend_over};

/// How high the liquid is when the bot has little, some and a lot of it, in a face 32 tall.
pub const LITTLE: f32 = 27.2;
pub const HALF: f32 = 17.;
pub const FULL: f32 = 6.2;

/// The centre of a bot and how wide it is, in pixels from a corner that is always the same.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BotPlace {
	pub x: f32,
	pub y: f32,
	pub size: f32,
}

/// How a bot goes from one place to another.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BotMotion {
	/// It slows down for as many seconds as it takes.
	Ease { seconds: f32 },
	/// It passes its place and comes back, once every `period` seconds, less with more `damping`.
	Spring {
		period: f32,
		damping: f32,
		seconds: f32,
	},
	/// It leaves, faster and faster.
	Launch { seconds: f32 },
}

impl BotMotion {
	fn seconds(self) -> f32 {
		match self {
			Self::Ease { seconds } | Self::Spring { seconds, .. } | Self::Launch { seconds } => {
				seconds
			}
		}
	}

	fn share(self, passed: f32) -> f32 {
		if passed >= self.seconds() {
			return match self {
				Self::Launch { seconds } => launch(seconds),
				_ => 1.,
			};
		}
		match self {
			Self::Ease { seconds } => 1. - (1. - clamp(passed / seconds)).powi(3),
			Self::Spring {
				period, damping, ..
			} => {
				let turn = TAU / period;
				let damped = turn * (1. - damping * damping).sqrt();
				let fade = (-damping * turn * passed).exp();
				1. - fade
					* ((damped * passed).cos() + damping * turn / damped * (damped * passed).sin())
			}
			Self::Launch { .. } => launch(passed),
		}
	}
}

/// How far something that takes off is after some seconds, as a share of where it goes.
pub fn launch(seconds: f32) -> f32 {
	const TO_LEAVE: f32 = 1.15;
	clamp(seconds / TO_LEAVE).powf(2.4) * (1. + (seconds - TO_LEAVE).max(0.) * 2.)
}

/// Slow at both ends.
pub fn swell(share: f32) -> f32 {
	if share < 0.5 {
		2. * share * share
	} else {
		1. - (2. - 2. * share).powi(2) / 2.
	}
}

fn clamp(share: f32) -> f32 {
	share.clamp(0., 1.)
}

/// A number on its way to another.
#[derive(Clone, Copy, Debug)]
struct Change {
	from: f32,
	to: f32,
	since: f32,
	seconds: f32,
}

impl Change {
	fn done(value: f32) -> Self {
		Self {
			from: value,
			to: value,
			since: f32::NEG_INFINITY,
			seconds: 1.,
		}
	}

	fn at(&self, now: f32) -> f32 {
		self.from + (self.to - self.from) * swell(clamp((now - self.since) / self.seconds))
	}

	fn moves(&self, now: f32) -> bool {
		now - self.since < self.seconds + 0.1
	}
}

struct Trip {
	from: BotPlace,
	motion: BotMotion,
	since: f32,
}

/// Where the bot was in the last picture, to know how the liquid takes it.
struct Before {
	x: f32,
	y: f32,
	now: f32,
	speed: (f32, f32),
}

/// Every time here is in seconds of the same clock, which whoever keeps the bot may stop.
pub struct LiveBot {
	color: BotColor,
	place: BotPlace,
	trip: Option<Trip>,
	level: Change,
	gaze: (f32, f32),
	looks_at: (f32, f32),
	winked: f32,
	next_wink: f32,
	winks: u32,
	before: Option<Before>,
	/// How much the liquid leans, and how fast that changes.
	lean: (f32, f32),
	/// How rough the liquid is, and how far its waves went.
	rough: f32,
	phase: f32,
	still: bool,
	last_step: Option<f32>,
}

impl LiveBot {
	pub fn new(color: BotColor, level: f32) -> Self {
		Self {
			color,
			place: BotPlace::default(),
			trip: None,
			level: Change::done(level),
			gaze: (0., 0.),
			looks_at: (0., 0.),
			winked: f32::NEG_INFINITY,
			next_wink: wait_to_wink(0),
			winks: 0,
			before: None,
			lean: (0., 0.),
			rough: 0.,
			phase: 0.,
			still: false,
			last_step: None,
		}
	}

	/// A still bot is at once where it should be, with its eyes open and its liquid flat.
	pub fn set_still(&mut self, still: bool) {
		self.still = still;
	}

	pub fn stand(&mut self, place: BotPlace) {
		self.place = place;
		self.trip = None;
		self.before = None;
	}

	pub fn go(&mut self, place: BotPlace, motion: BotMotion, now: f32) {
		self.trip = Some(Trip {
			from: self.place(now),
			motion,
			since: now,
		});
		self.place = place;
	}

	pub fn place(&self, now: f32) -> BotPlace {
		let Some(trip) = self.trip.as_ref().filter(|_| !self.still) else {
			return self.place;
		};
		let share = trip.motion.share(now - trip.since);
		let between = |from: f32, to: f32| from + (to - from) * share;
		BotPlace {
			x: between(trip.from.x, self.place.x),
			y: between(trip.from.y, self.place.y),
			size: between(trip.from.size, self.place.size).max(1.),
		}
	}

	/// Takes the liquid to a level: [`LITTLE`], [`HALF`], [`FULL`] or what is between.
	pub fn fill(&mut self, level: f32, seconds: f32, now: f32) {
		if self.level.to == level {
			return;
		}
		self.level = Change {
			from: self.level_at(now),
			to: level,
			since: now,
			seconds,
		};
		self.rough = self.rough.max(0.7);
	}

	fn level_at(&self, now: f32) -> f32 {
		if self.still {
			self.level.to
		} else {
			self.level.at(now)
		}
	}

	pub fn wink(&mut self, now: f32) {
		self.winked = now;
		self.winks += 1;
		self.next_wink = now + wait_to_wink(self.winks);
	}

	/// Where it looks, from -1 to 1 across and down. `(0., 0.)` is its rest, at the front.
	pub fn look(&mut self, across: f32, down: f32) {
		self.looks_at = (across.clamp(-1., 1.), down.clamp(-1., 1.));
	}

	/// Takes the liquid and the eyes to `now`. It goes before each picture.
	pub fn step(&mut self, now: f32) {
		let passed = now - self.last_step.replace(now).unwrap_or(now);
		if self.still {
			(self.lean, self.rough, self.before) = ((0., 0.), 0., None);
			self.gaze = self.looks_at;
			return;
		}
		if now >= self.next_wink {
			self.wink(now);
		}
		// The share that is left after a sixtieth of a second.
		let left = 0.86_f32.powf(passed * 60.);
		self.gaze.0 = self.looks_at.0 + (self.gaze.0 - self.looks_at.0) * left;
		self.gaze.1 = self.looks_at.1 + (self.gaze.1 - self.looks_at.1) * left;
		self.sway(now);
		if !self.moves(now) {
			self.before = None;
		}
	}

	/// When the bot moves, its liquid stays behind, leans and takes a while to be flat again.
	fn sway(&mut self, now: f32) {
		let BotPlace { x, y, size } = self.place(now);
		let mut next = Before {
			x,
			y,
			now,
			speed: (0., 0.),
		};
		if let Some(before) = &self.before {
			if now <= before.now {
				return;
			}
			let passed = (now - before.now).min(0.034);
			next.speed = (
				(x - before.x) / passed / size,
				(y - before.y) / passed / size,
			);
			let push = ((next.speed.0 - before.speed.0) / passed).clamp(-60., 60.);
			let bump = ((next.speed.1 - before.speed.1).abs() / passed).min(60.);
			self.lean.1 += (-95. * self.lean.0 - 5.5 * self.lean.1 + push * 0.55) * passed;
			self.lean.0 = (self.lean.0 + self.lean.1 * passed).clamp(-0.6, 0.6);
			self.rough =
				(self.rough * (-1.5 * passed).exp() + (bump + push.abs()) * 0.05 * passed).min(1.5);
			self.phase += passed * (self.rough * 2.5).min(1.) * 3.2;
		}
		self.before = Some(next);
	}

	/// Whether the next picture will be another one.
	pub fn moves(&self, now: f32) -> bool {
		if self.still {
			return false;
		}
		let travels = self
			.trip
			.as_ref()
			.is_some_and(|trip| now - trip.since < trip.motion.seconds());
		let gaze = (self.looks_at.0 - self.gaze.0).hypot(self.looks_at.1 - self.gaze.1);
		travels
			|| self.level.moves(now)
			|| now - self.winked < 0.24
			|| self.rough > 0.02
			|| self.lean.0.abs() > 0.002
			|| self.lean.1.abs() > 0.01
			|| gaze > 0.01
	}

	/// When it will move again by itself, if nothing makes it move before.
	pub fn wakes_at(&self) -> Option<f32> {
		(!self.still).then_some(self.next_wink)
	}

	/// Paints it, with `origin` as the corner its places are measured from.
	pub fn paint(&self, now: f32, origin: Point<Pixels>, theme: &Theme, window: &mut Window) {
		let place = self.place(now);
		// The ball is 28 wide inside a face of 32.
		let unit = place.size / 28.;
		let at = |x: f32, y: f32| {
			origin
				+ point(
					px(place.x + (x - 16.) * unit),
					px(place.y + (y - 16.) * unit),
				)
		};
		let circle = |radius: f32| {
			let mut path = PathBuilder::fill();
			path.move_to(at(16. - radius, 16.));
			let radii = point(px(radius * unit), px(radius * unit));
			path.arc_to(radii, px(0.), false, true, at(16. + radius, 16.));
			path.arc_to(radii, px(0.), false, true, at(16. - radius, 16.));
			path.close();
			path.build().ok()
		};
		let large = place.size > 35.;
		let level = self.level_at(now);
		let height = 1.4 + self.rough * 1.1;
		let surface = |level: f32, phase: f32| {
			move |x: f32| level + self.lean.0 * (x - 16.) - height * (TAU * x / 32. + phase).sin()
		};
		let slow = surface(level - 1.3, 2.5 - self.phase * 0.7);
		let front = surface(level, self.phase);

		let ball = Bounds::new(at(2., 2.), size(px(28. * unit), px(28. * unit)));
		// The edge is soft, and where the ball ends inside a pixel part of it is out of its box.
		let mask = ContentMask::rounded(ball, Corners::all(px(14. * unit)))
			.with_bounds(ball.dilate(px(1.)));
		window.with_content_mask(Some(mask), |window| {
			window.paint_quad(fill(
				ball.dilate(px(1.)),
				blend_over(self.color, theme.glass, 0.62),
			));
			if let Some(inside) = circle(14. * if large { 0.925 } else { 0.87 }) {
				window.paint_path(inside, blend_over(self.color, theme.glass, 0.2));
			}
			let mut pour = |surface: &dyn Fn(f32) -> f32, color: gpui::Background| {
				let (path, _) = liquid(surface, at);
				if let Some(path) = path {
					window.paint_path(path, color);
				}
			};
			pour(
				&slow,
				blend_over(self.color, theme.glass, 1.).opacity(0.4).into(),
			);
			// The gradient goes from just over the liquid to the bottom, wherever the waves are.
			let (_, top) = liquid(&front, at);
			let share = |y: f32| (y - top) / (BOTTOM - top);
			pour(
				&front,
				linear_gradient_stops(
					180.,
					&[
						linear_color_stop(blend_over(self.color, white(), 0.8), share(level - 2.)),
						linear_color_stop(
							blend_over(self.color, gpui::rgb(crate::bot::DEPTH).into(), 0.8),
							share(31.),
						),
					],
				),
			);
			let closed = match now - self.winked {
				passed if (0. ..0.2).contains(&passed) && !self.still => (passed - 0.1).abs() / 0.1,
				_ => 1.,
			};
			let tall = 6.2 * closed.max(0.08);
			let (x, y) = (18.4 + self.gaze.0 * 3.6, 12.4 + self.gaze.1 * 4.2);
			for side in [-3.5, 3.5] {
				let eye = eye((x + side, y), tall);
				if let Some(eye) = polygon(&eye, at) {
					window.paint_path(eye, white());
				}
				// Light out of the liquid and dark inside it.
				if let Some(eye) = polygon(&under(&eye, &front), at) {
					window.paint_path(eye, Hsla::from(gpui::rgb(crate::bot::NIGHT)));
				}
			}
			if large {
				let mut shine = PathBuilder::fill().with_style(PathStyle::Stroke(StrokeOptions {
					line_width: 1.1 * unit,
					line_cap: LineCap::Round,
					..Default::default()
				}));
				shine.move_to(at(7.5, 11.5));
				shine.curve_to(at(12.5, 6.2), at(9.1, 7.8));
				if let Ok(shine) = shine.build() {
					window.paint_path(shine, white().opacity(0.5));
				}
			}
		});
	}
}

/// Below the lowest point of the ball.
const BOTTOM: f32 = 31.;

/// What is under a surface, and how high that gets.
fn liquid(
	surface: &dyn Fn(f32) -> f32,
	at: impl Fn(f32, f32) -> Point<Pixels>,
) -> (Option<Path>, f32) {
	let mut points: Vec<_> = (1..=31)
		.map(|x| (x as f32, surface(x as f32).min(BOTTOM)))
		.collect();
	let top = points.iter().fold(BOTTOM, |top, (_, y)| top.min(*y));
	points.extend([(31., BOTTOM), (1., BOTTOM)]);
	(polygon(&points, at), top)
}

fn polygon(points: &[(f32, f32)], at: impl Fn(f32, f32) -> Point<Pixels>) -> Option<Path> {
	let (first, rest) = points.split_first()?;
	let mut path = PathBuilder::fill();
	path.move_to(at(first.0, first.1));
	for point in rest {
		path.line_to(at(point.0, point.1));
	}
	path.close();
	path.build().ok()
}

/// The outline of an eye, with its corners round and a little turned.
fn eye(center: (f32, f32), tall: f32) -> Vec<(f32, f32)> {
	const WIDE: f32 = 2.8;
	const STEPS: usize = 8;
	let radius = (tall / 2.).min(1.3);
	let (sin, cos) = 9_f32.to_radians().sin_cos();
	let corners = [
		(1., -1., -0.5),
		(1., 1., 0.),
		(-1., 1., 0.5),
		(-1., -1., 1.),
	];
	corners
		.iter()
		.flat_map(|&(right, down, from)| {
			let corner = (right * (WIDE / 2. - radius), down * (tall / 2. - radius));
			(0..=STEPS).map(move |step| {
				let angle = PI * (from + step as f32 / STEPS as f32 / 2.);
				let (x, y) = (
					corner.0 + radius * angle.cos(),
					corner.1 + radius * angle.sin(),
				);
				(center.0 + x * cos - y * sin, center.1 + x * sin + y * cos)
			})
		})
		.collect()
}

/// The part of a shape that is under a surface.
fn under(shape: &[(f32, f32)], surface: impl Fn(f32) -> f32) -> Vec<(f32, f32)> {
	let depth = |point: (f32, f32)| point.1 - surface(point.0);
	let mut cut = Vec::new();
	let mut left: Option<(usize, f32)> = None;
	let mut entered: Option<(usize, f32)> = None;
	for (index, &from) in shape.iter().enumerate() {
		let to = shape[(index + 1) % shape.len()];
		let (before, after) = (depth(from), depth(to));
		if before >= 0. {
			cut.push(from);
		}
		if (before >= 0.) != (after >= 0.) {
			let share = before / (before - after);
			let x = from.0 + (to.0 - from.0) * share;
			let crossing = (cut.len(), x);
			cut.push((x, surface(x)));
			if before >= 0. {
				left = Some(crossing);
			} else {
				entered = Some(crossing);
			}
		}
	}
	// Where the surface crosses the shape, the edge is the surface's and not a straight line.
	if let (Some((at, from)), Some((_, to))) = (left, entered) {
		let between = [0.25, 0.5, 0.75].map(|share| {
			let x = from + (to - from) * share;
			(x, surface(x))
		});
		cut.splice(at + 1..at + 1, between);
	}
	cut
}

/// From 2.2 to 4.8 seconds, never the same twice in a row.
fn wait_to_wink(winks: u32) -> f32 {
	2.2 + (winks as f32 * 0.618 + 0.4).fract() * 2.6
}

#[cfg(test)]
mod tests {
	use super::*;

	const HERE: BotPlace = BotPlace {
		x: 100.,
		y: 100.,
		size: 56.,
	};

	fn settle(bot: &mut LiveBot, from: f32) -> f32 {
		let mut now = from;
		while bot.moves(now) {
			now += 1. / 60.;
			bot.step(now);
			assert!(now < from + 20., "it never stops");
		}
		now
	}

	#[test]
	fn a_trip_ends_where_it_goes_and_then_it_rests() {
		let mut bot = LiveBot::new(BotColor::LAVENDER, HALF);
		bot.stand(HERE);
		bot.go(
			BotPlace { x: 300., ..HERE },
			BotMotion::Spring {
				period: 0.75,
				damping: 0.74,
				seconds: 1.6,
			},
			0.,
		);
		bot.step(0.);
		bot.step(0.1);
		assert!(bot.moves(0.1));
		assert!(bot.lean.0 != 0., "the liquid stays behind");
		let now = settle(&mut bot, 0.1);
		assert_eq!(bot.place(now).x, 300.);
	}

	#[test]
	fn a_still_bot_is_at_once_as_it_should_be() {
		let mut bot = LiveBot::new(BotColor::LAVENDER, LITTLE);
		bot.set_still(true);
		bot.stand(HERE);
		bot.go(
			BotPlace { y: 0., ..HERE },
			BotMotion::Ease { seconds: 1. },
			0.,
		);
		bot.fill(FULL, 2., 0.);
		bot.look(0., 1.);
		bot.step(0.);
		assert!(!bot.moves(0.));
		assert_eq!(bot.place(0.).y, 0.);
		assert_eq!(bot.level_at(0.), FULL);
		assert_eq!(bot.wakes_at(), None);
	}

	#[test]
	fn the_eyes_are_dark_only_under_the_liquid() {
		let eye = eye((16., 16.), 6.2);
		assert_eq!(under(&eye, |_| 0.).len(), eye.len());
		assert!(under(&eye, |_| 30.).is_empty());
		let half = under(&eye, |x| 16. + (x - 16.) * 0.1);
		assert!(half.iter().all(|(x, y)| *y >= 16. + (x - 16.) * 0.1 - 1e-3));
		assert!(half.len() > eye.len() / 3);
	}
}
