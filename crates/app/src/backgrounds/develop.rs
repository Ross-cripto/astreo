//! Opens a picture and leaves it as it goes on screen. Slow: never in the window's thread.

use std::{
	io,
	path::{Path, PathBuf},
	sync::Arc,
};

use gpui::{DevicePixels, Edges, Pixels, RenderImage, SvgRenderer, SvgSize, point, size};
use image::{
	Frame, GrayImage, Luma, Rgba, RgbaImage,
	imageops::{self, FilterType},
};

use super::catalog::{Daylight, Drawing, Look, PHOTO, Picture};

/// What can be behind the window.
#[derive(Clone, PartialEq)]
pub enum Source {
	Picture(&'static Picture),
	Photo(PathBuf),
}

impl Source {
	fn look(&self) -> Look {
		match self {
			Self::Picture(picture) => picture.look,
			Self::Photo(_) => PHOTO,
		}
	}
}

/// A picture ready to be painted, whole and as a drawing.
pub struct Developed {
	pub dark: bool,
	pub look: Look,
	pub whole: Arc<RenderImage>,
	faint: Arc<RenderImage>,
}

impl Developed {
	/// The drawing at the foot of the panes, which are this far from the edges of the window.
	pub fn drawing(&self, around: Edges<Pixels>) -> astreo_ui::Faint {
		let (width, anchor) = match self.look.drawing {
			Drawing::Middle => (1.12, point(0.5, 1.)),
			Drawing::Corner => (1.223, point(1., 1.)),
			Drawing::Words => (1.5, point(0.5, 1.)),
		};
		astreo_ui::Faint {
			picture: self.faint.clone(),
			width,
			anchor,
			around,
		}
	}
}

/// How wide a drawing made of lines is opened, which fills a big window on a dense screen.
const SHARP: u32 = 2880;
/// How wide the faint drawing is kept: it is blurred, so more would not be seen.
const FAINT: u32 = 1320;
const FAINT_BLUR: f32 = 1.2;

pub fn develop(source: &Source, dark: bool, svg: &SvgRenderer) -> io::Result<Developed> {
	let mut look = source.look();
	if !dark {
		look = look.in_daylight();
	}
	let mut whole = match source {
		Source::Picture(picture) => open(picture.full, SHARP, svg)?,
		Source::Photo(path) => open_photo(path, dark)?,
	};
	if !dark {
		daylight(&mut whole, look.daylight);
	}
	let faint = match (source, look.drawing) {
		(Source::Picture(picture), Drawing::Words) => {
			let mut words = open(picture.small, FAINT, svg)?;
			if !dark {
				daylight(&mut words, look.daylight);
			}
			faint(&words, look.faint, dark)
		}
		_ => faint(&whole, look.faint, dark),
	};
	Ok(Developed {
		dark,
		look,
		whole: image(whole),
		faint: image(faint),
	})
}

/// Tiles narrower than this get the closer cut of a picture.
const CLOSER: u32 = 240;

/// One of a gallery, for a tile of this many pixels.
pub fn develop_small(
	source: &Source,
	tile: (u32, u32),
	dark: bool,
	svg: &SvgRenderer,
) -> io::Result<Arc<RenderImage>> {
	let mut small = match source {
		Source::Picture(picture) => match picture.closer.filter(|_| tile.0 < CLOSER) {
			Some(closer) => decode(closer)?,
			None => open(picture.small, tile.0, svg)?,
		},
		Source::Photo(path) => open_photo(path, dark)?,
	};
	// Painting takes four pixels to make one, so a much bigger picture would look broken.
	let scale = (small.width() as f32 / tile.0 as f32).min(small.height() as f32 / tile.1 as f32);
	if scale > 2. {
		let scaled = |side: u32| (side as f32 / scale).round().max(1.) as u32;
		small = imageops::resize(
			&small,
			scaled(small.width()),
			scaled(small.height()),
			FilterType::CatmullRom,
		);
	}
	if !dark {
		daylight(&mut small, source.look().daylight);
	}
	Ok(image(small))
}

/// A drawing made of lines for a tile of exactly these pixels, and that measures `exact` before its
/// edges go to them.
pub fn develop_lines(
	picture: &Picture,
	tile: (u32, u32),
	exact: (f32, f32),
	dark: bool,
	svg: &SvgRenderer,
) -> io::Result<Arc<RenderImage>> {
	let lines = Lines::read(picture.small)
		.ok_or_else(|| io::Error::other("the picture is not made of lines"))?;
	let [left, top, across, down] = lines.view;
	let pixels = (tile.0 as f32, tile.1 as f32);
	let covers = stretched((across, down), pixels, exact);
	let (shown_across, shown_down) = (across * pixels.0 / covers.0, down * pixels.1 / covers.1);
	let view = [
		left + (across - shown_across) / 2.,
		top + (down - shown_down) / 2.,
		shown_across,
		shown_down,
	];
	let mut small = lines.draw(view, tile, svg)?;
	if !dark {
		daylight(&mut small, picture.look.daylight);
	}
	Ok(image(small))
}

/// How big a picture is over a tile that measures `exact` before its edges go to whole pixels: it
/// stretches as much as its tile did.
pub fn stretched(picture: (f32, f32), tile: (f32, f32), exact: (f32, f32)) -> (f32, f32) {
	let scale = (tile.0 / picture.0).max(tile.1 / picture.1);
	(
		(picture.0 * scale * tile.0 / exact.0).max(tile.0),
		(picture.1 * scale * tile.1 / exact.1).max(tile.1),
	)
}

/// Opens a picture of the app. A drawing made of lines gets as many pixels across as `width`.
fn open(bytes: &[u8], width: u32, svg: &SvgRenderer) -> io::Result<RgbaImage> {
	let Some(lines) = Lines::read(bytes) else {
		return decode(bytes);
	};
	let [_, _, across, down] = lines.view;
	let height = (width as f32 * down / across).round() as u32;
	lines.draw(lines.view, (width, height), svg)
}

/// A drawing made of lines, which is sharp at any size. Ours say first what they show and that it
/// covers its place (`slice`), which whoever draws them has already seen to.
struct Lines<'a> {
	before: &'a str,
	/// What it shows: left, top, width and height.
	view: [f32; 4],
	after: &'a str,
}

impl<'a> Lines<'a> {
	fn read(bytes: &'a [u8]) -> Option<Self> {
		if !bytes.starts_with(b"<") {
			return None;
		}
		let (before, rest) = str::from_utf8(bytes).ok()?.split_once("viewBox=\"")?;
		let (view, rest) = rest.split_once('"')?;
		let (_, after) = rest.split_once("slice\"")?;
		let mut sides = view.split(' ').map_while(|side| side.parse().ok());
		let view = [sides.next()?, sides.next()?, sides.next()?, sides.next()?];
		Some(Self {
			before,
			view,
			after,
		})
	}

	/// Draws the part in `view`, with the edges a graphics card gives them: the mean of four points
	/// of each pixel. Each drawing takes one, so shapes that touch leave no seam between them.
	fn draw(
		&self,
		view: [f32; 4],
		(width, height): (u32, u32),
		svg: &SvgRenderer,
	) -> io::Result<RgbaImage> {
		const POINTS: [(f32, f32); 4] = [(-2., -6.), (6., -2.), (-6., 2.), (2., 6.)];
		let (before, after) = (self.before, self.after);
		let [left, top, across, down] = view;
		let pixel = across / width as f32 / 16.;
		let draw_one = |(x, y): (f32, f32)| {
			let (left, top) = (left + x * pixel, top + y * pixel);
			let drawing = format!(
				"{before}width=\"{width}\" height=\"{height}\" shape-rendering=\"crispEdges\" \
				 viewBox=\"{left} {top} {across} {down}\" preserveAspectRatio=\"none\"{after}"
			);
			let parsed = svg
				.parse_svg(drawing.as_bytes())
				.map_err(io::Error::other)?;
			let size = size(DevicePixels(width as i32), DevicePixels(height as i32));
			svg.render_parsed(&parsed, SvgSize::ExactSize(size))
				.map_err(io::Error::other)
		};
		let drawn: Vec<io::Result<Arc<RenderImage>>> = std::thread::scope(|scope| {
			let each = POINTS.map(|point| scope.spawn(move || draw_one(point)));
			each.into_iter()
				.map(|one| {
					one.join()
						.unwrap_or_else(|_| Err(io::Error::other("the drawing stopped halfway")))
				})
				.collect()
		});
		let drawn = drawn.into_iter().collect::<io::Result<Vec<_>>>()?;
		let [a, b, c, d] = [0, 1, 2, 3].map(|one| drawn[one].as_bytes(0).unwrap_or_default());
		let mean = a.iter().zip(b).zip(c).zip(d).map(|(((a, b), c), d)| {
			((u16::from(*a) + u16::from(*b) + u16::from(*c) + u16::from(*d) + 2) / 4) as u8
		});
		RgbaImage::from_raw(width, height, mean.collect())
			.ok_or_else(|| io::Error::other("the drawing is not whole"))
	}
}

/// The pixels in the order the screen takes them: blue, green, red.
fn decode(jpeg: &[u8]) -> io::Result<RgbaImage> {
	let mut picture = image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg)
		.map_err(io::Error::other)?
		.to_rgba8();
	for pixel in picture.pixels_mut() {
		pixel.0.swap(0, 2);
	}
	Ok(picture)
}

/// A photo is brighter than any picture of the app, and words have to be read over it too.
fn open_photo(path: &Path, dark: bool) -> io::Result<RgbaImage> {
	let mut photo = decode(&std::fs::read(path)?)?;
	if dark {
		let darker: [u8; 256] =
			std::array::from_fn(|v| (255. * (v as f32 / 255.).powf(1.35) * 0.62) as u8);
		for pixel in photo.pixels_mut() {
			for channel in &mut pixel.0[..3] {
				*channel = darker[usize::from(*channel)];
			}
		}
	}
	Ok(photo)
}

fn light(pixel: &Rgba<u8>) -> u8 {
	let [blue, green, red, _] = pixel.0.map(u32::from);
	((red * 2126 + green * 7152 + blue * 722) / 10_000) as u8
}

fn daylight(picture: &mut RgbaImage, daylight: Daylight) {
	match daylight {
		Daylight::Same => {}
		Daylight::Inverted => {
			for pixel in picture.pixels_mut() {
				let [a, b, c, _] = pixel.0;
				let (most, least) = (a.max(b).max(c), a.min(b).min(c));
				// The colour stays and its lightness turns round.
				for channel in &mut pixel.0[..3] {
					*channel = 255 - most + (*channel - least);
				}
			}
		}
		Daylight::Lifted => {
			let mut count = [0u32; 256];
			for pixel in picture.pixels().step_by(7) {
				count[usize::from(light(pixel))] += 1;
			}
			let total: u32 = count.iter().sum();
			let mut seen = 0;
			let white = (0..256).find(|&v| {
				seen += count[v];
				u64::from(seen) * 100 >= u64::from(total) * 99
			});
			let white = white.unwrap_or(255).max(1) as f32;
			// Each pixel grows as a whole, so its colour stays.
			let grows: [f32; 256] = std::array::from_fn(|v| {
				let v = v.max(1) as f32;
				(0.97 * v / white).min(1.).powf(0.6) * 255. / v
			});
			for pixel in picture.pixels_mut() {
				let by = grows[usize::from(light(pixel))];
				for channel in &mut pixel.0[..3] {
					*channel = (f32::from(*channel) * by).min(255.) as u8;
				}
			}
		}
	}
}

/// Only the light of a picture, a little blurred, as strong as `strength`. In a light window it is
/// ink: what is white leaves the pane as it is.
fn faint(picture: &RgbaImage, strength: f32, dark: bool) -> RgbaImage {
	let grey = GrayImage::from_fn(picture.width(), picture.height(), |x, y| {
		Luma([light(picture.get_pixel(x, y))])
	});
	let height = (u64::from(FAINT) * u64::from(grey.height()) / u64::from(grey.width())) as u32;
	let grey = imageops::resize(&grey, FAINT, height.max(1), FilterType::Triangle);
	let grey = imageops::blur(&grey, FAINT_BLUR);
	RgbaImage::from_fn(grey.width(), grey.height(), |x, y| {
		let value = f32::from(grey.get_pixel(x, y).0[0]) / 255.;
		let value = ((value - 0.5) * 1.1 + 0.5).clamp(0., 1.);
		if dark {
			let value = (value * 255.).round() as u8;
			Rgba([value, value, value, (strength * 255.).round() as u8])
		} else {
			Rgba([
				0x20,
				0x1c,
				0x1b,
				((1. - value) * strength * 255.).round() as u8,
			])
		}
	})
}

fn image(pixels: RgbaImage) -> Arc<RenderImage> {
	Arc::new(RenderImage::new([Frame::new(pixels)]))
}
