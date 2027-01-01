//! Bots: a shape of glass with liquid inside and two eyes.
//!
//! The level says how a bot is: almost empty when it is paused, half full at its own things, full
//! when it has something for the person. They are drawn here pixel by pixel because nothing else
//! in the app clips a wave with a cloud.

use std::{cell::RefCell, collections::HashMap, ops::Range, rc::Rc, sync::Arc, time::Duration};

use gpui::{
	App, Bounds, Corners, ElementId, Film, Hsla, IntoElement, RenderImage, RenderOnce, Rgba,
	Window, canvas, div, point, prelude::*, px,
};
use image::{Frame, RgbaImage};
use smallvec::SmallVec;
use tiny_skia::{
	Color, FillRule, GradientStop, LineCap, LinearGradient, Mask, Paint, Path, PathBuilder, Pixmap,
	Point, Rect, Shader, SpreadMode, Stroke, Transform,
};

use crate::{ActiveTheme, curve};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BotShape {
	Ball,
	Hexagon,
	Drop,
	Cloud,
	Capsule,
	Peak,
	Box,
	Egg,
}

/// The colour of the liquid, as 0xRRGGBB.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BotColor(pub u32);

impl BotColor {
	pub const LAVENDER: Self = Self(0x8b78ff);
	pub const PINK: Self = Self(0xee5f9f);
	pub const BLUE: Self = Self(0x38a3ea);
	pub const YELLOW: Self = Self(0xe3ab2f);
	pub const VIOLET: Self = Self(0xbb5fd6);
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BotMood {
	#[default]
	Calm,
	Paused,
	/// It has something for the person.
	News,
	Working,
}

#[derive(IntoElement)]
pub struct Bot {
	id: ElementId,
	face: Face,
	size: f32,
	flows: bool,
	stretched: Option<f32>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Face {
	shape: BotShape,
	color: BotColor,
	mood: BotMood,
	/// How far the eyes are turned from where the shape has them, in tenths of the 32.
	gaze: (i8, i8),
}

pub fn bot(id: impl Into<ElementId>, shape: BotShape, color: BotColor, size: f32) -> Bot {
	Bot {
		id: id.into(),
		face: Face {
			shape,
			color,
			mood: BotMood::default(),
			gaze: (0, 0),
		},
		size,
		flows: false,
		stretched: None,
	}
}

impl Bot {
	pub fn mood(mut self, mood: BotMood) -> Self {
		self.face.mood = mood;
		self
	}

	/// Moves its liquid, as in a bot at work, without moving its eyes.
	pub fn flowing(mut self, flows: bool) -> Self {
		self.flows = flows;
		self
	}

	/// Turns its eyes towards something, in units of the square of 32 its shape is drawn in.
	pub fn looking(mut self, x: f32, y: f32) -> Self {
		self.face.gaze = ((x * 10.).round() as i8, (y * 10.).round() as i8);
		self
	}

	/// Paints the same picture at another width, for the moments when it grows or shrinks.
	pub fn stretched(mut self, width: f32) -> Self {
		self.stretched = Some(width);
		self
	}
}

/// The same face is the same picture everywhere, so each is drawn once.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Seen {
	face: Face,
	pixels: u32,
	large: bool,
	dark: bool,
}

thread_local! {
	static STILL: RefCell<HashMap<Seen, Arc<RenderImage>>> = RefCell::default();
	static ALIVE: RefCell<HashMap<Seen, Rc<Alive>>> = RefCell::default();
}

/// How often a bot that moves changes, per second. Its liquid goes a pixel or two at a time.
const FRAMES: f32 = 24.;

/// The layers of a bot that moves. Each is only as tall as what is in it, and the window takes the
/// ones that move from one frame to the next, so nothing is drawn nor rendered again for it.
struct Alive {
	layers: Vec<Layer>,
}

struct Layer {
	/// The rows it takes, in pixels from the top of the bot.
	rows: Range<u32>,
	film: Film,
}

impl RenderOnce for Bot {
	fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
		let Self {
			id,
			face,
			size,
			flows,
			stretched,
		} = self;
		let moves = (flows || face.mood == BotMood::Working) && !cx.reduce_motion();
		let picture = canvas(
			|_, _, _| (),
			move |bounds, _, window, cx| {
				let pixels = ((size * window.scale_factor()).round() as u32).max(1);
				let theme = cx.theme();
				let seen = Seen {
					face,
					pixels,
					large: size > 40.,
					dark: theme.is_dark,
				};
				let painter = || Painter::new(seen, theme.glass, theme.eye);
				if moves {
					let alive = ALIVE.with_borrow_mut(|alive| {
						let alive = alive.entry(seen);
						alive.or_insert_with(|| Rc::new(painter().alive())).clone()
					});
					let pixel = bounds.size.height / pixels as f32;
					for layer in &alive.layers {
						let rows = &layer.rows;
						let place = Bounds::from_corners(
							point(bounds.left(), bounds.top() + pixel * rows.start as f32),
							point(bounds.right(), bounds.top() + pixel * rows.end as f32),
						);
						window.paint_film(place, &layer.film).ok();
					}
					return;
				}
				let image = STILL.with_borrow_mut(|still| {
					let still = still.entry(seen);
					still.or_insert_with(|| painter().still()).clone()
				});
				window
					.paint_image(bounds, bounds, Corners::default(), image, 0, false)
					.ok();
			},
		);
		div()
			.id(id)
			.flex_none()
			.size(px(stretched.unwrap_or(size)))
			.child(picture.size_full())
	}
}

/// A face has its shape in a square of 32, its centre, where it looks, and how high the liquid
/// is when it is paused, calm and with news.
struct Body {
	outline: Path,
	center: (f32, f32),
	eyes: (f32, f32),
	levels: [f32; 3],
}

fn body(shape: BotShape) -> Body {
	let circles = |circles: &[(f32, f32, f32)]| {
		let mut path = PathBuilder::new();
		for &(x, y, radius) in circles {
			path.push_circle(x, y, radius);
		}
		path.finish()
	};
	let (outline, center, eyes, levels) = match shape {
		BotShape::Ball => (
			circles(&[(16., 16., 14.)]),
			(16., 16.),
			(18.4, 12.4),
			[27.2, 17., 6.2],
		),
		BotShape::Hexagon => (
			rounded_polygon(
				&[
					(16., 4.7),
					(25.6, 10.3),
					(25.6, 21.7),
					(16., 27.3),
					(6.4, 21.7),
					(6.4, 10.3),
				],
				2.5,
			),
			(16., 16.),
			(17.8, 12.9),
			[27., 17.3, 6.8],
		),
		BotShape::Drop => {
			let mut path = PathBuilder::new();
			path.move_to(16., 1.5);
			path.cubic_to(19.2, 6.5, 28., 12.3, 28., 19.2);
			arc(&mut path, (16., 19.2), 12., 0., 180.);
			path.cubic_to(4., 12.3, 12.8, 6.5, 16., 1.5);
			path.close();
			(path.finish(), (16., 17.), (17.2, 15.9), [28., 20.3, 8.9])
		}
		BotShape::Cloud => (
			circles(&[
				(16., 11.5, 8.5),
				(8.5, 16.5, 7.),
				(23.5, 16.5, 7.),
				(12.5, 21.5, 7.),
				(19.5, 21.5, 7.),
			]),
			(16., 17.),
			(17.8, 13.9),
			[26., 18.2, 6.8],
		),
		BotShape::Capsule => (
			rounded_box(1.5, 6.5, 29., 19., 9.5),
			(16., 16.),
			(18.6, 13.),
			[23.6, 18., 8.4],
		),
		BotShape::Peak => (
			rounded_polygon(&[(16., 6.5), (26.5, 25.), (5.5, 25.)], 2.5),
			(16., 18.),
			(16.4, 17.6),
			[25.2, 21.6, 10.6],
		),
		BotShape::Box => (
			rounded_box(3., 3., 26., 26., 8.),
			(16., 16.),
			(18.3, 12.4),
			[26.6, 17.2, 6.9],
		),
		BotShape::Egg => {
			let mut path = PathBuilder::new();
			if let Some(oval) = Rect::from_xywh(1.5, 4.5, 29., 24.) {
				path.push_oval(oval);
			}
			(path.finish(), (16., 16.5), (18.5, 13.2), [26.2, 18., 7.6])
		}
	};
	Body {
		outline: outline.expect("the shapes are not empty"),
		center,
		eyes,
		levels,
	}
}

/// An arc around `center` from one angle to another, in degrees that grow clockwise.
fn arc(path: &mut PathBuilder, center: (f32, f32), radius: f32, from: f32, to: f32) {
	let steps = ((to - from).abs() / 90.).ceil().max(1.) as usize;
	let step = (to - from).to_radians() / steps as f32;
	let handle = 4. / 3. * (step / 4.).tan() * radius;
	for index in 0..steps {
		let (start, end) = (
			from.to_radians() + step * index as f32,
			from.to_radians() + step * (index + 1) as f32,
		);
		let at = |angle: f32| {
			(
				center.0 + radius * angle.cos(),
				center.1 + radius * angle.sin(),
			)
		};
		let ((x0, y0), (x1, y1)) = (at(start), at(end));
		path.cubic_to(
			x0 - handle * start.sin(),
			y0 + handle * start.cos(),
			x1 + handle * end.sin(),
			y1 - handle * end.cos(),
			x1,
			y1,
		);
	}
}

/// A polygon grown by `radius`, which rounds its corners. Its points go clockwise.
fn rounded_polygon(points: &[(f32, f32)], radius: f32) -> Option<Path> {
	let mut path = PathBuilder::new();
	for (index, &corner) in points.iter().enumerate() {
		let before = points[(index + points.len() - 1) % points.len()];
		let after = points[(index + 1) % points.len()];
		// The sides are seen from outside, so their normals turn clockwise around each corner.
		let start = normal(before, corner);
		let mut end = normal(corner, after);
		while end < start {
			end += 360.;
		}
		let first = start.to_radians();
		let (x, y) = (
			corner.0 + radius * first.cos(),
			corner.1 + radius * first.sin(),
		);
		if index == 0 {
			path.move_to(x, y)
		} else {
			path.line_to(x, y)
		}
		arc(&mut path, corner, radius, start, end);
	}
	path.close();
	path.finish()
}

/// The direction that leaves a side, in degrees.
fn normal(from: (f32, f32), to: (f32, f32)) -> f32 {
	(-(to.0 - from.0)).atan2(to.1 - from.1).to_degrees()
}

fn rounded_box(x: f32, y: f32, width: f32, height: f32, radius: f32) -> Option<Path> {
	let (left, top, right, bottom) = (
		x + radius,
		y + radius,
		x + width - radius,
		y + height - radius,
	);
	let mut path = PathBuilder::new();
	path.move_to(left, y);
	path.line_to(right, y);
	arc(&mut path, (right, top), radius, -90., 0.);
	path.line_to(x + width, bottom);
	arc(&mut path, (right, bottom), radius, 0., 90.);
	path.line_to(left, y + height);
	arc(&mut path, (left, bottom), radius, 90., 180.);
	path.line_to(x, top);
	arc(&mut path, (left, top), radius, 180., 270.);
	path.close();
	path.finish()
}

/// The surface of the liquid at `level`, wide enough to slide 32 units either way.
fn wave(level: f32, height: f32, start: f32) -> Option<Path> {
	let mut path = PathBuilder::new();
	path.move_to(start, level);
	for index in 0..9 {
		let x = start + 16. * index as f32;
		let bend = if index % 2 == 0 {
			-2. * height
		} else {
			2. * height
		};
		path.quad_to(x + 8., level + bend, x + 16., level);
	}
	path.line_to(start + 144., 40.);
	path.line_to(start, 40.);
	path.close();
	path.finish()
}

fn rgb(hex: u32) -> [f32; 3] {
	[16, 8, 0].map(|shift| ((hex >> shift) & 0xff) as f32 / 255.)
}

/// `share` of a colour over another.
fn blend(color: [f32; 3], under: [f32; 3], share: f32) -> Color {
	let [r, g, b] = std::array::from_fn(|i| {
		((color[i] * share + under[i] * (1. - share)) * 255.).round() / 255.
	});
	Color::from_rgba(r, g, b, 1.).unwrap_or(Color::BLACK)
}

/// `share` of the colour of a bot over another.
pub(crate) fn blend_over(color: BotColor, under: Hsla, share: f32) -> Hsla {
	let Rgba { r, g, b, .. } = under.into();
	let mixed = blend(rgb(color.0), [r, g, b], share);
	Rgba {
		r: mixed.red(),
		g: mixed.green(),
		b: mixed.blue(),
		a: 1.,
	}
	.into()
}

pub(crate) const NIGHT: u32 = 0x0b0914;
pub(crate) const DEPTH: u32 = 0x120a3c;

/// A still bot as a picture on its own, for the icon of the app: dark glass, red, green, blue and
/// alpha. `large` adds the details only a big one has room for.
pub fn bot_picture(
	shape: BotShape,
	color: BotColor,
	mood: BotMood,
	pixels: u32,
	large: bool,
) -> RgbaImage {
	let face = Face {
		shape,
		color,
		mood,
		gaze: (0, 0),
	};
	let theme = crate::Theme::dark();
	let seen = Seen {
		face,
		pixels: pixels.max(1),
		large,
		dark: true,
	};
	let (drawn, fade) = Painter::new(seen, theme.glass, theme.eye).drawn();
	let mut picture = frame(drawn, fade);
	// The window wants blue first.
	for pixel in picture.pixels_mut() {
		pixel.0.swap(0, 2);
	}
	picture
}

/// Draws a face, or some rows of it.
struct Painter {
	seen: Seen,
	body: Body,
	glass: [f32; 3],
	eye: [f32; 3],
	/// How high the liquid is, and how high its waves.
	level: f32,
	wave: f32,
}

impl Painter {
	fn new(seen: Seen, glass: Hsla, eye: Hsla) -> Self {
		let channels = |color: Hsla| {
			let Rgba { r, g, b, .. } = color.into();
			[r, g, b]
		};
		let body = body(seen.face.shape);
		let level = body.levels[match seen.face.mood {
			BotMood::Paused => 0,
			BotMood::Calm | BotMood::Working => 1,
			BotMood::News => 2,
		}];
		Self {
			seen,
			body,
			glass: channels(glass),
			eye: channels(eye),
			level,
			wave: if seen.large { 1.5 } else { 1.3 },
		}
	}

	fn look(&self) -> (f32, f32) {
		let (x, y) = self.seen.face.gaze;
		(f32::from(x) / 10., f32::from(y) / 10.)
	}

	fn still(&self) -> Arc<RenderImage> {
		let (drawn, fade) = self.drawn();
		picture([drawn], fade)
	}

	/// The whole face without moving, and how much of it is seen.
	fn drawn(&self) -> (Pixmap, f32) {
		let mut sheet = self.sheet(0..self.seen.pixels);
		self.glass(&mut sheet);
		if self.seen.large {
			self.back_wave(&mut sheet, 0.);
		}
		self.liquid(&mut sheet, 0.);
		self.eyes(&mut sheet, self.look());
		self.shine(&mut sheet);
		let fade = if self.seen.face.mood == BotMood::Paused {
			0.6
		} else {
			1.
		};
		(sheet.pixmap, fade)
	}

	fn alive(&self) -> Alive {
		let all = 0..self.seen.pixels;
		// The liquid only changes where its waves are. Under them it is always the same.
		let waves = self.rows(self.level - self.wave, self.level + self.wave);
		let under = waves.end.min(all.end)..all.end;
		let mut layers = vec![self.layer(all.clone(), 1., 1, |sheet, _| self.glass(sheet))];
		if self.seen.large {
			let rows = self.rows(self.back_level() - self.wave, self.level + self.wave);
			layers.push(self.layer(rows, 3.7, steps(3.7), |sheet, share| {
				self.back_wave(sheet, -32. + 32. * share);
			}));
		}
		layers.push(self.layer(waves, 2.4, steps(2.4), |sheet, share| {
			self.liquid(sheet, -32. * share);
		}));
		if !under.is_empty() {
			layers.push(self.layer(under, 1., 1, |sheet, _| self.liquid(sheet, 0.)));
		}
		layers.push(self.moving_eyes());
		if self.seen.large && self.seen.face.shape == BotShape::Ball {
			layers.push(self.layer(all, 1., 1, |sheet, _| self.shine(sheet)));
		}
		Alive { layers }
	}

	/// Whole rows of pixels that hold what is between two heights.
	fn rows(&self, top: f32, bottom: f32) -> Range<u32> {
		let unit = self.seen.pixels as f32 / 32.;
		let top = (top * unit).floor().max(1.) as u32 - 1;
		let bottom = ((bottom * unit).ceil() as u32 + 1).min(self.seen.pixels);
		top..bottom.max(top + 1)
	}

	/// A layer with `steps` pictures, each drawn with how far along it is.
	fn layer(
		&self,
		rows: Range<u32>,
		seconds: f32,
		steps: usize,
		draw: impl Fn(&mut Sheet, f32),
	) -> Layer {
		let pictures = (0..steps).map(|step| {
			let mut sheet = self.sheet(rows.clone());
			draw(&mut sheet, step as f32 / steps as f32);
			sheet.pixmap
		});
		let image = picture(pictures, 1.);
		Layer {
			rows,
			film: Film {
				image,
				steps: (0..steps).collect(),
				period: Duration::from_secs_f32(seconds),
			},
		}
	}

	/// The eyes of a bot at work look around, and rest most of the time.
	fn moving_eyes(&self) -> Layer {
		const LOOKS: f32 = 2.8;
		let (_, y) = self.body.eyes;
		let rows = self.rows(y - 5.5, y + 5.5);
		let count = if self.seen.face.mood == BotMood::Working {
			steps(LOOKS)
		} else {
			1
		};
		let (mut looks, mut order) = (Vec::new(), Vec::new());
		for step in 0..count {
			let look = match count {
				1 => self.look(),
				_ => glance(step as f32 / count as f32),
			};
			let known = looks.iter().position(|known| *known == look);
			order.push(known.unwrap_or_else(|| {
				looks.push(look);
				looks.len() - 1
			}));
		}
		let pictures = looks.into_iter().map(|look| {
			let mut sheet = self.sheet(rows.clone());
			self.eyes(&mut sheet, look);
			sheet.pixmap
		});
		let image = picture(pictures, 1.);
		Layer {
			rows,
			film: Film {
				image,
				steps: order.into(),
				period: Duration::from_secs_f32(LOOKS),
			},
		}
	}

	fn sheet(&self, rows: Range<u32>) -> Sheet {
		let (width, height) = (self.seen.pixels, rows.len().max(1) as u32);
		let unit = width as f32 / 32.;
		let base = Transform::from_translate(0., -(rows.start as f32)).pre_scale(unit, unit);
		let mut mask = Mask::new(width, height).expect("a bot has a size");
		mask.fill_path(&self.body.outline, FillRule::Winding, true, base);
		Sheet {
			pixmap: Pixmap::new(width, height).expect("a bot has a size"),
			mask,
			base,
		}
	}

	fn color(&self) -> [f32; 3] {
		rgb(self.seen.face.color.0)
	}

	fn glass(&self, sheet: &mut Sheet) {
		let everything =
			PathBuilder::from_rect(Rect::from_xywh(0., 0., 32., 32.).expect("a square"));
		let rim = solid(blend(self.color(), self.glass, 0.62));
		sheet.fill(&everything, &rim, sheet.base);
		let inner = if self.seen.large { 0.925 } else { 0.87 };
		let (x, y) = self.body.center;
		let shrunk = sheet
			.base
			.pre_translate(x, y)
			.pre_scale(inner, inner)
			.pre_translate(-x, -y);
		let inside = solid(blend(self.color(), self.glass, 0.2));
		sheet.fill(&self.body.outline, &inside, shrunk);
	}

	fn back_level(&self) -> f32 {
		((self.level - 1.3) * 10.).round() / 10.
	}

	fn back_wave(&self, sheet: &mut Sheet, slide: f32) {
		if let Some(wave) = wave(self.back_level(), self.wave, -77.) {
			let mut color = blend(self.color(), self.glass, 1.);
			color.set_alpha(0.4);
			sheet.fill(&wave, &solid(color), sheet.base.pre_translate(slide, 0.));
		}
	}

	fn liquid(&self, sheet: &mut Sheet, slide: f32) {
		let Some(wave) = wave(self.level, self.wave, -64.) else {
			return;
		};
		let stops = vec![
			GradientStop::new(0., blend(self.color(), [1.; 3], 0.8)),
			GradientStop::new(1., blend(self.color(), rgb(DEPTH), 0.8)),
		];
		let liquid = LinearGradient::new(
			Point::from_xy(0., self.level - 2.),
			Point::from_xy(0., 31.),
			stops,
			SpreadMode::Pad,
			Transform::identity(),
		);
		let liquid = Paint {
			shader: liquid.unwrap_or(Shader::SolidColor(blend(self.color(), self.glass, 1.))),
			..Default::default()
		};
		sheet.fill(&wave, &liquid, sheet.base.pre_translate(slide, 0.));
	}

	fn eyes(&self, sheet: &mut Sheet, (look_x, look_y): (f32, f32)) {
		let (x, y) = self.body.eyes;
		let (width, tall, top): (f32, f32, f32) = if self.seen.face.mood == BotMood::Paused {
			(3.4, 1.5, y + 0.8)
		} else {
			(2.8, 6.2, y - 3.1)
		};
		let color = if self.level < y { rgb(NIGHT) } else { self.eye };
		for side in [-3.5, 3.5] {
			let round = (tall / 2.).min(1.3);
			let Some(pupil) = rounded_box(x + side - width / 2., top, width, tall, round) else {
				continue;
			};
			let turned = sheet
				.base
				.pre_translate(look_x, look_y)
				.pre_concat(Transform::from_rotate_at(9., x + side, y));
			sheet.fill(&pupil, &solid(blend(color, color, 1.)), turned);
		}
	}

	fn shine(&self, sheet: &mut Sheet) {
		if !self.seen.large || self.seen.face.shape != BotShape::Ball {
			return;
		}
		let mut shine = PathBuilder::new();
		shine.move_to(7.5, 11.5);
		shine.quad_to(9.1, 7.8, 12.5, 6.2);
		let stroke = Stroke {
			width: 1.1,
			line_cap: LineCap::Round,
			..Default::default()
		};
		if let (Some(shine), Some(light)) = (shine.finish(), Color::from_rgba(1., 1., 1., 0.5)) {
			let Sheet { pixmap, mask, base } = sheet;
			pixmap.stroke_path(&shine, &solid(light), &stroke, *base, Some(mask));
		}
	}
}

/// Some rows of a face, where only what is inside its shape is drawn.
struct Sheet {
	pixmap: Pixmap,
	mask: Mask,
	base: Transform,
}

impl Sheet {
	fn fill(&mut self, path: &Path, paint: &Paint, transform: Transform) {
		let Self { pixmap, mask, .. } = self;
		pixmap.fill_path(path, paint, FillRule::Winding, transform, Some(mask));
	}
}

fn steps(seconds: f32) -> usize {
	(seconds * FRAMES).round() as usize
}

fn solid(color: Color) -> Paint<'static> {
	Paint {
		shader: Shader::SolidColor(color),
		..Default::default()
	}
}

/// What was drawn, as the window takes it.
fn picture(pictures: impl IntoIterator<Item = Pixmap>, fade: f32) -> Arc<RenderImage> {
	let frames = pictures
		.into_iter()
		.map(|picture| Frame::new(frame(picture, fade)));
	Arc::new(RenderImage::new(frames.collect::<SmallVec<[Frame; 1]>>()))
}

/// The pixels of what was drawn: blue, green, red and alpha.
fn frame(picture: Pixmap, fade: f32) -> RgbaImage {
	let bytes = picture.pixels().iter().flat_map(|pixel| {
		let pixel = pixel.demultiply();
		let alpha = (pixel.alpha() as f32 * fade).round() as u8;
		[pixel.blue(), pixel.green(), pixel.red(), alpha]
	});
	let (width, height) = (picture.width(), picture.height());
	RgbaImage::from_raw(width, height, bytes.collect()).expect("as many bytes as pixels")
}

/// Where the eyes of a bot at work are along one look around.
fn glance(share: f32) -> (f32, f32) {
	const REST: (f32, f32) = (0., 0.);
	const LEFT: (f32, f32) = (-2., 0.5);
	const RIGHT: (f32, f32) = (1.4, -0.5);
	let keys = [
		(0., REST),
		(0.2, REST),
		(0.32, LEFT),
		(0.54, LEFT),
		(0.66, RIGHT),
		(0.88, RIGHT),
		(1., REST),
	];
	let Some(pair) = keys.windows(2).find(|pair| share <= pair[1].0) else {
		return REST;
	};
	let ((from_at, from), (to_at, to)) = (pair[0], pair[1]);
	let eased = curve([0.6, 0., 0.2, 1.], (share - from_at) / (to_at - from_at));
	(
		from.0 + (to.0 - from.0) * eased,
		from.1 + (to.1 - from.1) * eased,
	)
}

#[cfg(test)]
mod tests {
	use gpui::{rgb as color, white};

	use super::*;

	const SHAPES: [BotShape; 8] = [
		BotShape::Ball,
		BotShape::Hexagon,
		BotShape::Drop,
		BotShape::Cloud,
		BotShape::Capsule,
		BotShape::Peak,
		BotShape::Box,
		BotShape::Egg,
	];

	fn painter(shape: BotShape, mood: BotMood, pixels: u32) -> Painter {
		let seen = Seen {
			face: Face {
				shape,
				color: BotColor::LAVENDER,
				mood,
				gaze: (0, 0),
			},
			pixels,
			large: pixels > 80,
			dark: true,
		};
		Painter::new(seen, color(0x202024).into(), white())
	}

	/// What the window shows of some layers at the start of their films, one over another.
	fn together(alive: &Alive, pixels: u32) -> Vec<[f32; 4]> {
		let mut shown = vec![[0.; 4]; (pixels * pixels) as usize];
		for Layer { rows, film } in &alive.layers {
			let bytes = film.image.as_bytes(film.steps[0]).unwrap();
			let below = &mut shown[(rows.start * pixels) as usize..];
			for (pixel, over) in below.iter_mut().zip(bytes.as_chunks::<4>().0) {
				let alpha = f32::from(over[3]) / 255.;
				for channel in 0..3 {
					let over = f32::from(over[channel]) * alpha;
					pixel[channel] = over + pixel[channel] * (1. - alpha);
				}
				pixel[3] = alpha + pixel[3] * (1. - alpha);
			}
		}
		shown
	}

	#[test]
	fn a_bot_starts_to_move_from_the_picture_of_a_still_one() {
		for pixels in [36, 50, 60, 104, 240] {
			for shape in SHAPES {
				let painter = painter(shape, BotMood::Calm, pixels);
				let still = painter.still();
				let still = still.as_bytes(0).unwrap().as_chunks::<4>().0.iter();
				let moving = together(&painter.alive(), pixels);
				let apart = still.zip(&moving).filter(|(still, moving)| {
					let alpha = f32::from(still[3]) / 255.;
					(0..3).any(|channel| {
						(f32::from(still[channel]) * alpha - moving[channel]).abs() > 20.
					})
				});
				// The back wave starts a whole turn away, and where layers meet an edge is soft twice.
				let share = apart.count() as f32 / (pixels * pixels) as f32;
				assert!(share < 0.01, "{shape:?} at {pixels}: {share}");
			}
		}
	}

	#[test]
	fn what_moves_is_small() {
		for pixels in [50, 60, 104, 240] {
			let alive = painter(BotShape::Cloud, BotMood::Working, pixels).alive();
			let picture = (pixels * pixels * 4) as usize;
			let (mut bytes, mut whole) = (0, 0);
			for Layer { film, .. } in &alive.layers {
				let pictures = film.steps.iter().max().unwrap() + 1;
				bytes += pictures * film.image.as_bytes(0).unwrap().len();
				whole += film.steps.len() * picture;
			}
			assert!(
				bytes * 5 < whole,
				"{pixels}: {bytes}, and {whole} with the whole bot at each step"
			);
		}
	}
}
