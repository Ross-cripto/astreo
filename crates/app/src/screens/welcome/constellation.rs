//! Thirty stars that come together and build something around the bot, which is always a piece of
//! it: the moon of the bridge, the axle of the wheel, the light of the lighthouse, the window of
//! the rocket.

use std::{collections::BTreeSet, f32::consts::PI};

use astreo_ui::{launch, swell};
use gpui::{
	Bounds, Hsla, LineCap, PathBuilder, PathStyle, Pixels, Point, StrokeOptions, Window, point, px,
	rgb, white,
};

/// A place, or how far one is from another.
type Spot = (f32, f32);

const STARS: usize = 30;
const LIGHT: u32 = 0xcec7ff;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Figure {
	Bridge,
	Wheel,
	Lighthouse,
	Rocket,
}

/// The end of a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
	Bot,
	Point(usize),
}

/// Measured from the centre of a bot 184 wide.
struct Shape {
	points: Vec<Spot>,
	lines: Vec<(End, End)>,
}

/// Each point twice: at the left and at the right.
fn mirrored(points: &[Spot]) -> impl Iterator<Item = Spot> {
	points.iter().flat_map(|&(x, y)| [(-x, y), (x, y)])
}

/// A line through several points.
fn through(points: &[usize]) -> impl Iterator<Item = (End, End)> {
	points
		.windows(2)
		.map(|pair| (End::Point(pair[0]), End::Point(pair[1])))
}

impl Figure {
	/// In the order they are built.
	pub const ALL: [Self; 4] = [Self::Bridge, Self::Wheel, Self::Lighthouse, Self::Rocket];

	fn shape(self) -> Shape {
		match self {
			Self::Bridge => Shape {
				points: vec![
					(-640., 160.),
					(-470., 160.),
					(-300., 160.),
					(-210., 160.),
					(-110., 160.),
					(0., 160.),
					(110., 160.),
					(210., 160.),
					(300., 160.),
					(470., 160.),
					(640., 160.),
					(-470., 12.),
					(-300., -170.),
					(-210., -14.),
					(-112., 86.),
					(0., 124.),
					(112., 86.),
					(210., -14.),
					(300., -170.),
					(470., 12.),
					(-300., 262.),
					(300., 262.),
				],
				lines: through(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10])
					.chain(through(&[20, 2, 12]))
					.chain(through(&[21, 8, 18]))
					.chain(through(&[0, 11, 12, 13, 14, 15, 16, 17, 18, 19, 10]))
					.chain(
						[
							[11, 1],
							[13, 3],
							[14, 4],
							[15, 5],
							[16, 6],
							[17, 7],
							[19, 9],
						]
						.iter()
						.flat_map(|pair| through(pair)),
					)
					.collect(),
			},
			Self::Wheel => {
				let around = |down: f32| {
					(0..12).map(move |i| {
						let (sin, cos) = (i as f32 * PI / 6.).sin_cos();
						(sin * 226., down - cos * 226.)
					})
				};
				let spoke = |to| (End::Bot, End::Point(to));
				Shape {
					points: around(0.)
						.chain(around(27.))
						.chain([(-150., 276.), (150., 276.), (-250., 276.), (250., 276.)])
						.collect(),
					lines: [spoke(24), spoke(25)]
						.into_iter()
						.chain(through(&[26, 24, 25, 27]))
						.chain((0..12).map(spoke))
						.chain(through(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 0]))
						.chain((0..12).flat_map(|i| through(&[i, i + 12]).collect::<Vec<_>>()))
						.collect(),
				}
			}
			Self::Lighthouse => Shape {
				points: [(0., -244.), (0., -198.)]
					.into_iter()
					.chain(mirrored(&[
						(108., -98.),
						(108., 104.),
						(138., 104.),
						(122., 166.),
						(136., 228.),
						(150., 288.),
						(330., 288.),
						(108., -34.),
						(660., -196.),
						(108., 34.),
						(660., 130.),
					]))
					.collect(),
				lines: [
					&[14, 12, 10, 8, 4][..],
					&[15, 13, 11, 9, 5],
					&[12, 13],
					&[10, 11],
					&[8, 9],
					&[6, 4, 5, 7],
					&[4, 2, 3, 5],
					&[2, 1, 3],
					&[1, 0],
					&[16, 18],
					&[20, 22],
					&[17, 19],
					&[21, 23],
				]
				.into_iter()
				.flat_map(through)
				.collect(),
			},
			Self::Rocket => Shape {
				points: [(0., -296.)]
					.into_iter()
					.chain(mirrored(&[
						(74., -206.),
						(122., -104.),
						(130., 10.),
						(130., 120.),
						(88., 190.),
						(222., 150.),
						(236., 246.),
						(46., 190.),
						(30., 242.),
					]))
					.chain([(0., 280.)])
					.collect(),
				lines: [
					&[9, 7, 5, 3, 1, 0][..],
					&[10, 8, 6, 4, 2, 0],
					&[1, 2],
					&[7, 8],
					&[9, 15],
					&[15, 16],
					&[16, 10],
					&[5, 11, 13, 7],
					&[6, 12, 14, 8],
					&[15, 17, 19, 18, 16],
				]
				.into_iter()
				.flat_map(through)
				.collect(),
			},
		}
	}

	/// How much the fire moves a point.
	fn burns(self, node: usize) -> f32 {
		match (self, node) {
			(Self::Rocket, 17 | 18) => 0.6,
			(Self::Rocket, 19) => 1.,
			_ => 0.,
		}
	}
}

/// What the stars are built around.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stage {
	pub width: f32,
	pub height: f32,
	/// The centre of the bot.
	pub x: f32,
	pub y: f32,
	/// How much bigger than a bot 184 wide this one is.
	pub scale: f32,
}

#[derive(Clone, Copy, Default)]
struct Star {
	from: Spot,
	to: Spot,
	left: f32,
	/// The point of the figure it is, or none while it is loose.
	node: Option<usize>,
	/// When a line reaches it.
	lit: f32,
}

#[derive(Clone, Copy)]
struct Line {
	/// The stars it joins, or the bot.
	from: End,
	to: End,
	starts: f32,
	lasts: f32,
	/// When its figure was taken apart.
	ended: f32,
}

/// Every time here is in seconds of the clock of who keeps it.
pub struct Constellation {
	stage: Stage,
	still: bool,
	figure: Option<Figure>,
	stars: [Star; STARS],
	lines: Vec<Line>,
	old_lines: Vec<Line>,
	/// From how hot to how hot the fire goes, and since when.
	fire: (f32, f32, f32),
	left: Option<f32>,
	done: f32,
}

const LONG_AGO: f32 = -9.;

impl Constellation {
	pub fn new(stage: Stage, still: bool) -> Self {
		let mut this = Self {
			stage,
			still,
			figure: None,
			stars: [Star {
				left: LONG_AGO,
				..Star::default()
			}; STARS],
			lines: Vec::new(),
			old_lines: Vec::new(),
			fire: (0., 0., LONG_AGO),
			left: None,
			done: 0.,
		};
		this.set_stage(stage);
		this
	}

	/// The figure being built, or built.
	pub fn figure(&self) -> Option<Figure> {
		self.figure
	}

	/// When the figure is or will be finished.
	pub fn done(&self) -> f32 {
		self.done
	}

	pub fn set_stage(&mut self, stage: Stage) {
		self.stage = stage;
		for i in 0..STARS {
			if self.stars[i].node.is_none() {
				let loose = self.loose(i);
				(self.stars[i].from, self.stars[i].to) = (loose, loose);
			}
		}
	}

	/// Where a star is while it is no part of anything: at any side, and never over the words.
	fn loose(&self, star: usize) -> Spot {
		let i = star as f32;
		let (across, down) = ((i * 0.618 + 0.07) % 1., 0.04 + (i * 0.377) % 1. * 0.62);
		let Stage {
			width,
			height,
			x,
			y,
			scale,
		} = self.stage;
		((across * width - x) / scale, (down * height - y) / scale)
	}

	fn place(&self, star: &Star, now: f32) -> Spot {
		let share = if self.still {
			1.
		} else {
			swell(((now - star.left) / 1.15).clamp(0., 1.))
		};
		let between = |from: f32, to: f32| from + (to - from) * share;
		(
			between(star.from.0, star.to.0),
			between(star.from.1, star.to.1),
		)
	}

	/// Takes apart what there is and builds another figure. Each point is for the star nearest to it.
	pub fn build(&mut self, figure: Figure, hurried: bool, now: f32) {
		let mut shape = figure.shape();
		let room = self.stage.width / 2. / self.stage.scale;
		if figure == Figure::Bridge && room < 340. {
			let narrow = (room - 44.) / 300.;
			shape.points.iter_mut().for_each(|point| point.0 *= narrow);
		}
		let today = self.stars.map(|star| self.place(&star, now));
		self.old_lines = std::mem::take(&mut self.lines);
		self.old_lines.iter_mut().for_each(|line| line.ended = now);
		self.figure = Some(figure);

		let mut free: BTreeSet<usize> = (0..STARS).collect();
		let mut takers = Vec::with_capacity(shape.points.len());
		self.stars.iter_mut().for_each(|star| star.node = None);
		for (node, point) in shape.points.iter().enumerate() {
			let far = |star: usize| (today[star].0 - point.0).hypot(today[star].1 - point.1);
			let nearest = free
				.iter()
				.copied()
				.min_by(|a, b| far(*a).total_cmp(&far(*b)))
				.expect("no figure has more points than there are stars");
			free.remove(&nearest);
			takers.push(nearest);
			self.stars[nearest].node = Some(node);
		}
		for (i, from) in today.into_iter().enumerate() {
			let to = match self.stars[i].node {
				Some(node) => shape.points[node],
				None => self.loose(i),
			};
			self.stars[i] = Star {
				from,
				to,
				left: now + (i % 7) as f32 * 0.03,
				node: self.stars[i].node,
				lit: f32::INFINITY,
			};
		}

		let (pace, wait) = if hurried { (0.45, 0.5) } else { (1., 0.85) };
		let lasts = 1.9 * pace;
		let spot = |end: End| match end {
			End::Bot => (0., 0.),
			End::Point(node) => shape.points[node],
		};
		let length = |&(from, to): &(End, End)| {
			let (from, to) = (spot(from), spot(to));
			(from.0 - to.0).hypot(from.1 - to.1)
		};
		let total: f32 = shape.lines.iter().map(length).sum();
		let mut drawn = 0.;
		let star = |end: End| match end {
			End::Bot => End::Bot,
			End::Point(node) => End::Point(takers[node]),
		};
		for ends in &shape.lines {
			let long = length(ends);
			let line = Line {
				from: star(ends.0),
				to: star(ends.1),
				starts: now + wait + drawn / total * lasts,
				lasts: (0.16 * pace).max(long / total * lasts),
				ended: f32::INFINITY,
			};
			drawn += long;
			for (end, lit) in [
				(line.from, line.starts),
				(line.to, line.starts + line.lasts),
			] {
				if let End::Point(star) = end {
					self.stars[star].lit = self.stars[star].lit.min(lit);
				}
			}
			self.lines.push(line);
		}
		self.done = if self.still {
			now
		} else {
			now + wait + lasts + 0.1
		};
	}

	/// Lights the fire of the rocket, or puts it out.
	pub fn burn(&mut self, on: bool, now: f32) {
		self.fire = (self.heat(now), if on { 1. } else { 0. }, now);
	}

	fn heat(&self, now: f32) -> f32 {
		let (from, to, since) = self.fire;
		from + (to - from) * ((now - since) / 0.3).clamp(0., 1.)
	}

	pub fn take_off(&mut self, now: f32) {
		self.left = Some(now);
	}

	fn risen(&self, now: f32) -> f32 {
		self.left
			.map_or(0., |left| launch(now - left) * self.stage.height * 1.3)
	}

	/// Where the line being drawn is, which is what the bot looks at.
	pub fn tip(&self, now: f32) -> Option<Spot> {
		if self.still {
			return None;
		}
		let line = self
			.lines
			.iter()
			.find(|line| now >= line.starts && now < line.starts + line.lasts)?;
		let share = (now - line.starts) / line.lasts;
		let [from, to] = [line.from, line.to].map(|end| match end {
			End::Bot => (0., 0.),
			End::Point(star) => self.place(&self.stars[star], now),
		});
		Some((
			from.0 + (to.0 - from.0) * share,
			from.1 + (to.1 - from.1) * share,
		))
	}

	/// Whether the next picture will be another one.
	pub fn moves(&self, now: f32) -> bool {
		let burns = self.heat(now) > 0. && self.figure == Some(Figure::Rocket);
		let flies = self.left.is_some() && self.risen(now) < self.stage.height * 2.;
		!self.still
			&& (now < self.done + 0.4
				|| !self.old_lines.is_empty()
				|| now - self.fire.2 < 0.4
				|| burns
				|| flies)
	}

	/// Forgets what can no longer be seen. It goes before each picture.
	pub fn step(&mut self, now: f32) {
		let still = self.still;
		self.old_lines
			.retain(|line| !still && now - line.ended < FADES);
	}

	pub fn paint(&self, now: f32, bounds: Bounds<Pixels>, window: &mut Window) {
		let Stage { x, y, scale, .. } = self.stage;
		let (heat, risen) = (self.heat(now), self.risen(now));
		let stars: Vec<Spot> = self
			.stars
			.iter()
			.enumerate()
			.map(|(i, star)| {
				let (across, down) = self.place(star, now);
				let burns = match (self.figure, star.node) {
					(Some(figure), Some(node)) => figure.burns(node),
					_ => 0.,
				};
				let shakes = if self.still {
					0.
				} else {
					9. * (now * 31. + i as f32 * 2.).sin()
				};
				let flame = burns * heat * (26. + shakes + (risen * 0.5).min(90.));
				let risen = if star.node.is_some() { risen } else { 0. };
				(x + across * scale, y + (down + flame) * scale - risen)
			})
			.collect();
		let spot = |end: End| match end {
			End::Bot => (x, y - risen),
			End::Point(star) => stars[star],
		};
		let light = Hsla::from(rgb(LIGHT));
		let mut draw = |line: &Line, share: f32, shown: f32| {
			let (from, to) = (spot(line.from), spot(line.to));
			let to = (
				from.0 + (to.0 - from.0) * share,
				from.1 + (to.1 - from.1) * share,
			);
			for (width, strength) in [(7., 0.1), (1.6, 0.82)] {
				let mut path = PathBuilder::fill().with_style(PathStyle::Stroke(StrokeOptions {
					line_width: width * scale.max(0.75),
					line_cap: LineCap::Round,
					..Default::default()
				}));
				path.move_to(at(bounds, from));
				path.line_to(at(bounds, to));
				if let Ok(path) = path.build() {
					window.paint_path(path, light.opacity(strength * shown));
				}
			}
		};
		for line in &self.old_lines {
			if line.starts < line.ended {
				let share = ((line.ended - line.starts) / line.lasts).clamp(0., 1.);
				draw(line, share, 1. - (now - line.ended) / FADES);
			}
		}
		for line in &self.lines {
			let share = if self.still {
				1.
			} else {
				((now - line.starts) / line.lasts).clamp(0., 1.)
			};
			if share > 0. {
				draw(line, share, 1.);
			}
		}
		for (star, spot) in self.stars.iter().zip(&stars) {
			let lit = match star.node {
				None => 0.,
				Some(_) if self.still => 1.,
				Some(_) => ((now - star.lit) / 0.25).clamp(0., 1.),
			};
			let radius = (1.2 + lit * 1.5) * scale.max(0.8);
			if lit > 0. {
				circle(
					bounds,
					*spot,
					radius * 3.2,
					light.opacity(0.16 * lit),
					window,
				);
			}
			circle(
				bounds,
				*spot,
				radius,
				white().opacity(0.6 + 0.4 * lit),
				window,
			);
		}
	}
}

/// How long the lines of the last figure take to go.
const FADES: f32 = 0.35;

fn at(bounds: Bounds<Pixels>, spot: Spot) -> Point<Pixels> {
	bounds.origin + point(px(spot.0), px(spot.1))
}

/// A quad would go to the nearest pixel, and a star this small would jump as it moves.
pub fn circle(
	bounds: Bounds<Pixels>,
	center: Spot,
	radius: f32,
	color: impl Into<Hsla>,
	window: &mut Window,
) {
	let mut path = PathBuilder::fill();
	let radii = point(px(radius), px(radius));
	let (left, right) = (
		at(bounds, (center.0 - radius, center.1)),
		at(bounds, (center.0 + radius, center.1)),
	);
	path.move_to(left);
	path.arc_to(radii, px(0.), false, true, right);
	path.arc_to(radii, px(0.), false, true, left);
	path.close();
	if let Ok(path) = path.build() {
		window.paint_path(path, color.into());
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	const STAGE: Stage = Stage {
		width: 1440.,
		height: 900.,
		x: 720.,
		y: 324.,
		scale: 172. / 184.,
	};

	#[test]
	fn every_line_of_every_figure_joins_points_that_are_there() {
		for figure in Figure::ALL {
			let shape = figure.shape();
			assert!(shape.points.len() <= STARS, "{figure:?} needs more stars");
			for end in shape.lines.iter().flat_map(|line| [line.0, line.1]) {
				if let End::Point(node) = end {
					assert!(node < shape.points.len(), "{figure:?} has no point {node}");
				}
			}
		}
	}

	#[test]
	fn a_figure_ends_built_and_then_nothing_moves() {
		let mut sky = Constellation::new(STAGE, false);
		sky.build(Figure::Bridge, false, 0.);
		assert!(sky.moves(0.));
		assert!(sky.tip(1.).is_some());
		let done = sky.done();
		sky.build(Figure::Wheel, true, done);
		assert!(
			!sky.old_lines.is_empty(),
			"the bridge goes little by little"
		);
		sky.step(done + 0.5);
		assert!(sky.old_lines.is_empty());
		let end = sky.done() + 0.5;
		assert!(!sky.moves(end));
		for (star, node) in sky.stars.iter().filter_map(|star| Some((star, star.node?))) {
			let (at, to) = (sky.place(star, end), Figure::Wheel.shape().points[node]);
			assert!((at.0 - to.0).hypot(at.1 - to.1) < 1e-3, "{at:?} {to:?}");
			assert!(star.lit < end, "each star of the figure gets its light");
		}
	}

	#[test]
	fn without_motion_it_is_built_at_once() {
		let mut sky = Constellation::new(STAGE, true);
		sky.build(Figure::Rocket, false, 0.);
		assert!(!sky.moves(0.));
		assert_eq!(sky.tip(0.), None);
		assert_eq!(sky.done(), 0.);
	}
}
