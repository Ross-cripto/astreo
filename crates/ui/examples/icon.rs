//! Draws the icon of Astreo, the bot on a dark tile, at every size the packages need:
//!
//! ```sh
//! cargo run -p astreo-ui --example icon -- packaging/icons
//! ```

use std::path::Path;

use astreo_ui::{BotColor, BotMood, BotShape, bot_picture};
use image::RgbaImage;
use tiny_skia::{
	Color, FillRule, GradientStop, LinearGradient, Paint, PathBuilder, Pixmap, Point, Shader,
	SpreadMode, Transform,
};

/// How a system wants its icon in a square of 1024: where the tile starts and the roundness of
/// its corners. macOS leaves more room around than Linux.
const MACOS: (f32, f32) = (100., 185.);
const LINUX: (f32, f32) = (32., 210.);

/// How much of the tile the bot takes.
const BOT: f32 = 0.68;

fn main() {
	let out = std::env::args().nth(1).expect("the folder to write to");
	let out = Path::new(&out);
	for (folder, shape, sizes) in [
		("macos", MACOS, &[16, 32, 64, 128, 256, 512, 1024][..]),
		("linux", LINUX, &[16, 32, 48, 64, 128, 256, 512][..]),
	] {
		std::fs::create_dir_all(out.join(folder)).expect("the folder can be made");
		for &size in sizes {
			icon(size, shape)
				.save(out.join(folder).join(format!("{size}.png")))
				.expect("the icon can be written");
		}
	}
}

fn icon(size: u32, (margin, radius): (f32, f32)) -> RgbaImage {
	let mut tile = Pixmap::new(size, size).expect("an icon has a size");
	let unit = size as f32 / 1024.;
	let side = 1024. - 2. * margin;
	let colour = |hex: u32| {
		let [_, r, g, b] = hex.to_be_bytes();
		Color::from_rgba8(r, g, b, 255)
	};
	let fill = LinearGradient::new(
		Point::from_xy(0., margin),
		Point::from_xy(0., margin + side),
		vec![
			GradientStop::new(0., colour(0x201f29)),
			GradientStop::new(1., colour(0x0a0a0e)),
		],
		SpreadMode::Pad,
		Transform::identity(),
	)
	.unwrap_or(Shader::SolidColor(colour(0x14131a)));
	let paint = Paint {
		shader: fill,
		..Default::default()
	};
	tile.fill_path(
		&rounded(margin, side, radius),
		&paint,
		FillRule::Winding,
		Transform::from_scale(unit, unit),
		None,
	);
	let mut picture = RgbaImage::new(size, size);
	for (pixel, out) in tile.pixels().iter().zip(picture.pixels_mut()) {
		let pixel = pixel.demultiply();
		out.0 = [pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()];
	}
	let width = (side * BOT * unit).round() as u32;
	// Below this a shine and a second wave are only noise.
	let face = bot_picture(
		BotShape::Ball,
		BotColor::LAVENDER,
		BotMood::News,
		width,
		width > 40,
	);
	let at = i64::from((size - width) / 2);
	image::imageops::overlay(&mut picture, &face, at, at);
	picture
}

fn rounded(start: f32, side: f32, radius: f32) -> tiny_skia::Path {
	let end = start + side;
	// How far the handle of a quarter of circle is from its corner.
	let handle = radius * (1. - 0.552_284_8);
	let mut path = PathBuilder::new();
	path.move_to(start + radius, start);
	path.line_to(end - radius, start);
	path.cubic_to(
		end - handle,
		start,
		end,
		start + handle,
		end,
		start + radius,
	);
	path.line_to(end, end - radius);
	path.cubic_to(end, end - handle, end - handle, end, end - radius, end);
	path.line_to(start + radius, end);
	path.cubic_to(
		start + handle,
		end,
		start,
		end - handle,
		start,
		end - radius,
	);
	path.line_to(start, start + radius);
	path.cubic_to(
		start,
		start + handle,
		start + handle,
		start,
		start + radius,
		start,
	);
	path.close();
	path.finish().expect("the tile is not empty")
}
