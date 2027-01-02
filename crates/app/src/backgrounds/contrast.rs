//! Whether everything written over a picture can be read. It makes, small and without a screen, what
//! the window paints, and looks for the worst place of each area with words.

use std::{path::PathBuf, sync::Arc};

use astreo_ui::Theme;
use gpui::{Bounds, Hsla, Rgba, SvgRenderer, point, px, size};
use image::{RgbaImage, imageops};

use super::{
	behind::{FRAME, GALLERY, Glass, MENU},
	catalog,
	develop::{Developed, Source, develop},
};
use crate::far::Kept;

const LEAST: f32 = 4.5;
/// How many pixels of a window are one here: about the width of a letter.
const CELL: f32 = 5.;

type Color = [f32; 3];

fn color(color: Hsla) -> Color {
	let Rgba { r, g, b, .. } = color.into();
	[r, g, b]
}

fn mix(under: Color, over: Color, opacity: f32) -> Color {
	std::array::from_fn(|i| under[i] + (over[i] - under[i]) * opacity)
}

fn contrast(a: Color, b: Color) -> f32 {
	let light = |color: Color| {
		let [r, g, b] = color.map(|v| {
			if v <= 0.040_45 {
				v / 12.92
			} else {
				((v + 0.055) / 1.055).powf(2.4)
			}
		});
		0.2126 * r + 0.7152 * g + 0.0722 * b
	};
	let (a, b) = (light(a), light(b));
	(a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// What is painted in a window, a cell for every few pixels.
#[derive(Clone)]
struct Shot {
	across: usize,
	cells: Vec<Color>,
}

fn pixels(picture: &gpui::RenderImage) -> RgbaImage {
	let size = picture.size(0).map(|side| side.0 as u32);
	let bytes = picture.as_bytes(0).unwrap().to_vec();
	RgbaImage::from_raw(size.width, size.height, bytes).unwrap()
}

/// From the order of the screen: blue, green, red.
fn of(pixel: &image::Rgba<u8>) -> Color {
	[pixel[2], pixel[1], pixel[0]].map(|v| f32::from(v) / 255.)
}

impl Shot {
	/// The picture and its veil, as `Developed::paint` does.
	fn behind(picture: &Developed, (width, height): (f32, f32)) -> Self {
		let (across, down) = ((width / CELL) as usize, (height / CELL) as usize);
		let base = color(picture.look.base(picture.dark));
		let mut cells = vec![base; across * down];
		let window = Bounds::new(point(px(0.), px(0.)), size(px(width), px(height)));
		let place = picture.look.place.of(&picture.whole, window);
		let cell = |side: gpui::Pixels| (f32::from(side) / CELL).round();
		let small = imageops::thumbnail(
			&pixels(&picture.whole),
			cell(place.size.width) as u32,
			cell(place.size.height) as u32,
		);
		let (left, top) = (cell(place.left()) as i64, cell(place.top()) as i64);
		for (x, y, pixel) in small.enumerate_pixels() {
			let (x, y) = (i64::from(x) + left, i64::from(y) + top);
			if (0..across as i64).contains(&x) && (0..down as i64).contains(&y) {
				cells[y as usize * across + x as usize] = of(pixel);
			}
		}
		for (i, cell) in cells.iter_mut().enumerate() {
			let y = ((i / across) as f32 + 0.5) * CELL;
			let stops = picture.look.veil.stops();
			let after = stops.iter().position(|stop| stop.0 > y);
			let hides = match after {
				_ if stops.is_empty() => 0.,
				Some(0) => stops[0].1,
				Some(i) => {
					let ((from, a), (to, b)) = (stops[i - 1], stops[i]);
					a + (b - a) * (y - from) / (to - from)
				}
				None => stops[stops.len() - 1].1,
			};
			*cell = mix(*cell, base, hides);
		}
		Self { across, cells }
	}

	fn through(&self, glass: Glass, tint: Hsla, opacity: f32) -> Self {
		let down = self.cells.len() / self.across;
		let picture = image::Rgb32FImage::from_fn(self.across as u32, down as u32, |x, y| {
			image::Rgb(self.cells[y as usize * self.across + x as usize])
		});
		let blurred = imageops::blur(&picture, glass.blur / CELL);
		let tint = color(tint);
		let cells = blurred.pixels().map(|pixel| {
			let [r, g, b] = pixel.0;
			let grey = 0.213 * r + 0.715 * g + 0.072 * b;
			let vivid = pixel
				.0
				.map(|v| (grey + (v - grey) * glass.saturation).clamp(0., 1.));
			mix(vivid, tint, opacity)
		});
		Self {
			across: self.across,
			cells: cells.collect(),
		}
	}

	/// The least contrast of a colour in an area, in pixels of the window.
	fn worst(&self, ink: Hsla, x: (f32, f32), y: (f32, f32)) -> f32 {
		let cell = |side: f32| (side / CELL) as usize;
		let down = self.cells.len() / self.across;
		(cell(y.0)..cell(y.1).min(down))
			.flat_map(|y| (cell(x.0)..cell(x.1).min(self.across)).map(move |x| (x, y)))
			.map(|(x, y)| contrast(color(ink), self.cells[y * self.across + x]))
			.fold(f32::MAX, f32::min)
	}
}

fn check(name: &str, source: &Source, dark: bool, svg: &SvgRenderer) -> Vec<String> {
	let picture = develop(source, dark, svg).unwrap();
	let theme = Theme::over_picture(dark);
	let base = picture.look.base(dark);
	let sheet = picture.look.sheet(dark);
	let mut wrong = Vec::new();
	let mut see = |place: &str, ink: &str, found: f32| {
		if found < LEAST {
			let window = if dark { "dark" } else { "light" };
			wrong.push(format!("{name}, {window}: {ink} on {place} has {found:.2}"));
		}
	};
	let greys = [
		("text_1", theme.text_1),
		("text_2", theme.text_2),
		("text_3", theme.text_3),
	];
	for (width, height) in [(1440., 900.), (960., 600.), (2560., 1440.)] {
		let shot = Shot::behind(&picture, (width, height));
		let middle = (258. + width) / 2.;
		let title = shot.worst(theme.text_1, (middle - 130., middle + 130.), (148., 182.));
		see("the title", "text_1", title);

		let frame = shot.through(FRAME, base, picture.look.frame);
		let gallery = shot.through(GALLERY, sheet, GALLERY.hides);
		let menu = shot.through(MENU, sheet, MENU.hides);
		let signs = [
			("warn_ink", theme.warn_ink),
			("ok_ink", theme.ok_ink),
			("bad_ink", theme.bad_ink),
		];
		for (ink, color) in greys.into_iter().chain(signs) {
			see(
				"the sidebar",
				ink,
				frame.worst(color, (0., 258.), (0., height)),
			);
			see("the bar", ink, frame.worst(color, (258., width), (0., 40.)));
		}
		for (ink, color) in &greys[..2] {
			let all = gallery.worst(*color, (258., width - 6.), (40., height - 6.));
			see("the gallery", ink, all);
			let all = menu.worst(*color, (262., 566.), (height - 222., height - 12.));
			see("the menu", ink, all);
		}
	}

	// The strongest of the drawing, wherever it falls in a pane.
	let faint = picture.drawing(gpui::Edges::default()).picture;
	let faint = pixels(&faint);
	let words = [
		("number", theme.number),
		("comment", theme.syntax.comment),
		("punctuation", theme.syntax.punctuation),
		("keyword", theme.syntax.keyword),
		("string", theme.syntax.string),
	];
	for (ink, ink_color) in greys.into_iter().chain(words) {
		// A light pane never stands on the colour of the page.
		let grounds = [theme.pane, if dark { theme.page } else { theme.pane }];
		let worst = grounds
			.into_iter()
			.flat_map(|ground| {
				faint.pixels().step_by(5).map(move |pixel| {
					let under = mix(color(ground), of(pixel), f32::from(pixel[3]) / 255.);
					contrast(color(ink_color), under)
				})
			})
			.fold(f32::MAX, f32::min);
		see("the drawing", ink, worst);
	}
	wrong
}

/// A photo with the lightest and the darkest there can be, in stripes.
fn hard_photo() -> PathBuf {
	let path = std::env::temp_dir().join(format!("astreo-photo-{}.jpg", std::process::id()));
	let stripes = image::RgbImage::from_fn(1600, 1000, |x, _| {
		image::Rgb([if x / 200 % 2 == 0 { 255 } else { 0 }; 3])
	});
	stripes.save(&path).unwrap();
	path
}

#[test]
fn what_is_written_over_every_picture_can_be_read() {
	let svg = SvgRenderer::new(Arc::new(astreo_ui::Assets));
	let photo = hard_photo();
	let pictures = catalog::GROUPS.iter().flat_map(|group| group.pictures);
	let sources: Vec<(&str, Source)> = pictures
		.map(|picture| (picture.id, Source::Picture(picture)))
		.chain([("a photo", Source::Photo(Kept::here(photo.clone())))])
		.collect();
	let wrong: Vec<String> = std::thread::scope(|scope| {
		let parts: Vec<_> = sources
			.chunks(sources.len().div_ceil(6))
			.map(|part| {
				let svg = &svg;
				scope.spawn(move || {
					part.iter()
						.flat_map(|(name, source)| {
							[true, false].map(|dark| check(name, source, dark, svg))
						})
						.flatten()
						.collect::<Vec<_>>()
				})
			})
			.collect();
		parts
			.into_iter()
			.flat_map(|part| part.join().unwrap())
			.collect()
	});
	std::fs::remove_file(photo).unwrap();
	assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
