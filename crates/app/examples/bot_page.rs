//! Draws the page of a bot and compares it with its place in the drawings of the bots.
//!
//! Each leaves `<name>-page.png` in `target/capture`, and another in light colours.

use std::{path::Path, sync::Arc};

use astreo::browser::{Fit, Mark, PageView};
use astreo_engine::{browser::Page, sample};
use astreo_ui::{ActiveTheme, Appearance};
use gpui::{
	AppContext, Context, Corners, Entity, HeadlessAppContext, Render, Window, div, prelude::*, px,
	rgb, size,
};
use image::{GenericImageView, RgbaImage};

struct Stand(Entity<PageView>);

impl Render for Stand {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		div().size_full().bg(cx.theme().page).child(self.0.clone())
	}
}

struct Piece {
	/// The name of its drawing.
	name: &'static str,
	/// Where it is there.
	place: [f32; 4],
	page: fn() -> Arc<Page>,
	fit: Fit,
	corner: f32,
}

const PIECES: [Piece; 2] = [
	Piece {
		name: "BotNavegador",
		place: [506., 300., 680., 392.],
		page: sample::flights,
		fit: Fit::Small(0.8),
		corner: 0.,
	},
	Piece {
		name: "BotAlLado",
		place: [774., 118., 660., 776.],
		page: sample::payment,
		fit: Fit::Fill,
		corner: 12.,
	},
];

fn main() {
	std::fs::create_dir_all("target/capture").unwrap();
	for piece in &PIECES {
		let save = |image: &RgbaImage, of: &str| {
			image
				.save(format!("target/capture/{}-{of}.png", piece.name))
				.unwrap();
		};
		let image = capture(piece, Appearance::Dark);
		save(&image, "page");
		compare(piece, &image);
		save(&capture(piece, Appearance::Light), "page-light");
	}
}

fn capture(piece: &Piece, appearance: Appearance) -> RgbaImage {
	let mut cx = HeadlessAppContext::with_platform(
		gpui_platform::current_platform(true).text_system(),
		Arc::new(astreo_ui::Assets),
		gpui_platform::current_headless_renderer,
	);
	cx.allow_parking();
	cx.update(|cx| {
		astreo::prepare(cx);
		astreo::speak_spanish(cx);
		cx.set_reduce_motion(true);
	});
	let [_, _, width, height] = piece.place;
	let (page, fit, corner) = ((piece.page)(), piece.fit, px(piece.corner));
	let window = cx
		.open_window(size(px(width), px(height)), |window, cx| {
			astreo_ui::set_appearance(appearance, window, cx);
			let view = cx.new(|cx| {
				let mut view = PageView::new(page, window, cx);
				view.set_bot(
					Mark {
						name: "Brújula".into(),
						color: rgb(0xcfa63a).into(),
						ink: rgb(0x1a1406).into(),
					},
					cx,
				);
				view.set_fit(fit, cx);
				view.set_corners(Corners {
					bottom_left: corner,
					bottom_right: corner,
					..Corners::default()
				});
				view
			});
			cx.new(|_| Stand(view))
		})
		.unwrap();
	cx.run_until_parked();
	cx.update_window(window.into(), |_, window, cx| {
		for _ in 0..3 {
			window.refresh();
			window.draw(cx).clear(cx);
		}
	})
	.unwrap();
	cx.capture_screenshot(window.into()).unwrap()
}

fn compare(piece: &Piece, ours: &RgbaImage) {
	let drawing = image::open(Path::new("design").join(format!("{}.png", piece.name))).unwrap();
	let [x, y, width, height] = piece.place.map(|long| (long * 2.) as u32);
	let theirs = drawing.view(x, y, width, height).to_image();
	assert_eq!(ours.dimensions(), theirs.dimensions());
	let far = |ours: &image::Rgba<u8>, theirs: &image::Rgba<u8>| {
		let apart = ours.0.iter().zip(theirs.0).map(|(a, b)| a.abs_diff(b));
		apart.max().unwrap_or_default() > 8
	};
	let differ = ours
		.pixels()
		.zip(theirs.pixels())
		.filter(|(a, b)| far(a, b))
		.count();
	let share = 100. * differ as f32 / (width * height) as f32;
	println!("{}: {share:.2} % of the pixels differ", piece.name);
}
