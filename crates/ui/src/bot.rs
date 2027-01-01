//! Bots: a shape of glass with liquid inside and two eyes.
//!
//! The level says how a bot is: almost empty when it is paused, half full at its own things, full
//! when it has something for the person. They are drawn here pixel by pixel because nothing else
//! in the app clips a wave with a cloud.

use std::{
	cell::RefCell,
	collections::HashMap,
	sync::Arc,
	time::{Duration, Instant},
};

use gpui::{
	App, Corners, ElementId, Hsla, IntoElement, RenderImage, RenderOnce, Rgba, Task, Window,
	canvas, div, prelude::*, px,
};
use image::{Frame, RgbaImage};
use smallvec::smallvec;
use tiny_skia::{
	Color, FillRule, GradientStop, LineCap, LinearGradient, Mask, Paint, Path, PathBuilder, Pixmap,
	Point, Rect, Shader, SpreadMode, Stroke, Transform,
};

use crate::ActiveTheme;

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
	}
}

impl Bot {
	pub fn mood(mut self, mood: BotMood) -> Self {
		self.face.mood = mood;
		self
	}

	/// Turns its eyes towards something, in units of the square of 32 its shape is drawn in.
	pub fn looking(mut self, x: f32, y: f32) -> Self {
		self.face.gaze = ((x * 10.).round() as i8, (y * 10.).round() as i8);
		self
	}
}

/// Still faces are the same picture everywhere, so each is drawn once.
type StillFaces = HashMap<(Face, u32, bool, bool), Arc<RenderImage>>;

thread_local! {
	static STILL: RefCell<StillFaces> = RefCell::default();
}

/// A bot at work repaints itself a few times per second while it is on screen.
struct Alive {
	since: Instant,
	image: Option<Arc<RenderImage>>,
	_ticks: Task<()>,
}

const FRAME: Duration = Duration::from_millis(33);

impl RenderOnce for Bot {
	fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
		let Self { id, face, size } = self;
		let large = size > 40.;
		let alive = (face.mood == BotMood::Working && !cx.reduce_motion()).then(|| {
			window.use_keyed_state(id, cx, |_, cx| Alive {
				since: Instant::now(),
				image: None,
				_ticks: cx.spawn(async move |alive, cx| {
					loop {
						cx.background_executor().timer(FRAME).await;
						if alive.update(cx, |_, cx| cx.notify()).is_err() {
							return;
						}
					}
				}),
			})
		});
		let picture = canvas(
			|_, _, _| (),
			move |bounds, _, window, cx| {
				let pixels = (size * window.scale_factor()).round() as u32;
				let theme = cx.theme();
				let image = match alive {
					Some(alive) => alive.update(cx, |alive, _| {
						let image = draw(
							face,
							pixels,
							large,
							Some(alive.since.elapsed()),
							theme.glass,
							theme.eye,
						);
						if let Some(old) = alive.image.replace(image.clone()) {
							// An image that was never painted is not in the atlas, and that is fine.
							window.drop_image(old).ok();
						}
						image
					}),
					None => STILL.with_borrow_mut(|still| {
						still
							.entry((face, pixels, large, theme.is_dark))
							.or_insert_with(|| {
								draw(face, pixels, large, None, theme.glass, theme.eye)
							})
							.clone()
					}),
				};
				window
					.paint_image(bounds, bounds, Corners::default(), image, 0, false)
					.ok();
			},
		);
		div().flex_none().size(px(size)).child(picture.size_full())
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

fn draw(
	face: Face,
	pixels: u32,
	large: bool,
	time: Option<Duration>,
	glass: Hsla,
	eye: Hsla,
) -> Arc<RenderImage> {
	let picture = paint(face, pixels, large, time, glass, eye);
	Arc::new(RenderImage::new(smallvec![Frame::new(picture)]))
}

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
	let mut picture = paint(face, pixels, large, None, theme.glass, theme.eye);
	// The window wants blue first.
	for pixel in picture.pixels_mut() {
		pixel.0.swap(0, 2);
	}
	picture
}

fn paint(
	face: Face,
	pixels: u32,
	large: bool,
	time: Option<Duration>,
	glass: Hsla,
	eye: Hsla,
) -> RgbaImage {
	let body = body(face.shape);
	let unit = pixels as f32 / 32.;
	let base = Transform::from_scale(unit, unit);
	let color = rgb(face.color.0);
	let glass = {
		let Rgba { r, g, b, .. } = glass.into();
		[r, g, b]
	};
	let eye = {
		let Rgba { r, g, b, .. } = eye.into();
		[r, g, b]
	};
	let level = body.levels[match face.mood {
		BotMood::Paused => 0,
		BotMood::Calm | BotMood::Working => 1,
		BotMood::News => 2,
	}];
	let (height, inner) = if large { (1.5, 0.925) } else { (1.3, 0.87) };
	let seconds = time.map_or(0., |time| time.as_secs_f32());
	let share = |period: f32| (seconds / period).fract();

	let mut picture = Pixmap::new(pixels.max(1), pixels.max(1)).expect("a bot has a size");
	let mut mask = Mask::new(pixels.max(1), pixels.max(1)).expect("a bot has a size");
	mask.fill_path(&body.outline, FillRule::Winding, true, base);
	let solid = |color: Color| Paint {
		shader: Shader::SolidColor(color),
		..Default::default()
	};
	let mut fill = |path: &Path, paint: &Paint, transform: Transform| {
		picture.fill_path(path, paint, FillRule::Winding, transform, Some(&mask));
	};

	let everything = PathBuilder::from_rect(Rect::from_xywh(0., 0., 32., 32.).expect("a square"));
	fill(&everything, &solid(blend(color, glass, 0.62)), base);
	let (cx, cy) = body.center;
	let shrunk = base
		.pre_translate(cx, cy)
		.pre_scale(inner, inner)
		.pre_translate(-cx, -cy);
	fill(&body.outline, &solid(blend(color, glass, 0.2)), shrunk);
	if large && let Some(slow) = wave(((level - 1.3) * 10.).round() / 10., height, -77.) {
		let slide = if time.is_some() {
			-32. + 32. * share(3.7)
		} else {
			0.
		};
		let mut back = blend(color, glass, 1.);
		back.set_alpha(0.4);
		fill(&slow, &solid(back), base.pre_translate(slide, 0.));
	}
	if let Some(front) = wave(level, height, -64.) {
		let slide = if time.is_some() {
			-32. * share(2.4)
		} else {
			0.
		};
		let stops = vec![
			GradientStop::new(0., blend(color, [1.; 3], 0.8)),
			GradientStop::new(1., blend(color, rgb(DEPTH), 0.8)),
		];
		let liquid = LinearGradient::new(
			Point::from_xy(0., level - 2.),
			Point::from_xy(0., 31.),
			stops,
			SpreadMode::Pad,
			Transform::identity(),
		)
		.unwrap_or(Shader::SolidColor(blend(color, glass, 1.)));
		fill(
			&front,
			&Paint {
				shader: liquid,
				..Default::default()
			},
			base.pre_translate(slide, 0.),
		);
	}

	let (x, y) = body.eyes;
	let closed = face.mood == BotMood::Paused;
	let (width, tall, top) = if closed {
		(3.4, 1.5, y + 0.8)
	} else {
		(2.8, 6.2, y - 3.1)
	};
	let (look_x, look_y) = if time.is_some() {
		glance(share(2.8))
	} else {
		(0., 0.)
	};
	let color = if level < y { rgb(NIGHT) } else { eye };
	for side in [-3.5, 3.5] {
		let Some(pupil) = rounded_box(
			x + side - width / 2.,
			top,
			width,
			tall,
			(tall / 2.).min(1.3),
		) else {
			continue;
		};
		let turned = base
			.pre_translate(
				look_x + f32::from(face.gaze.0) / 10.,
				look_y + f32::from(face.gaze.1) / 10.,
			)
			.pre_concat(Transform::from_rotate_at(9., x + side, y));
		fill(&pupil, &solid(blend(color, color, 1.)), turned);
	}

	if large && face.shape == BotShape::Ball {
		let mut shine = PathBuilder::new();
		shine.move_to(7.5, 11.5);
		shine.quad_to(9.1, 7.8, 12.5, 6.2);
		let light = Paint {
			shader: Shader::SolidColor(Color::from_rgba(1., 1., 1., 0.5).expect("a colour")),
			..Default::default()
		};
		let stroke = Stroke {
			width: 1.1,
			line_cap: LineCap::Round,
			..Default::default()
		};
		if let Some(shine) = shine.finish() {
			picture.stroke_path(&shine, &light, &stroke, base, Some(&mask));
		}
	}

	let fade = if closed { 0.6 } else { 1. };
	let bytes = picture
		.pixels()
		.iter()
		.flat_map(|pixel| {
			let pixel = pixel.demultiply();
			[
				pixel.blue(),
				pixel.green(),
				pixel.red(),
				(pixel.alpha() as f32 * fade).round() as u8,
			]
		})
		.collect();
	RgbaImage::from_raw(pixels.max(1), pixels.max(1), bytes).expect("as many bytes as pixels")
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
	let eased = ease((share - from_at) / (to_at - from_at));
	(
		from.0 + (to.0 - from.0) * eased,
		from.1 + (to.1 - from.1) * eased,
	)
}

/// `cubic-bezier(.6, 0, .2, 1)`.
fn ease(x: f32) -> f32 {
	let curve = |a: f32, b: f32, t: f32| {
		3. * a * t * (1. - t).powi(2) + 3. * b * t * t * (1. - t) + t.powi(3)
	};
	let (mut low, mut high) = (0., 1.);
	for _ in 0..16 {
		let middle = (low + high) / 2.;
		if curve(0.6, 0.2, middle) < x {
			low = middle
		} else {
			high = middle
		}
	}
	curve(0., 1., (low + high) / 2.)
}
