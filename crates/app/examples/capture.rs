//! Draws the screens of the design and compares each with its drawing.
//!
//! `capture Main Cerrado` draws those two; without names, all. Each leaves `<name>.png` and
//! `<name>.diff.png`, where what differs is red, in `target/capture`. It opens no window, so it
//! works anywhere and always draws the same.
//!
//! `capture --size 960x640 Main` draws it in a window of that size, as `Main-960x640.png`, with
//! `--light` in light and with `--english` in English. Those have no drawing to be compared with.

use std::{
	path::Path,
	sync::Arc,
	time::{Duration, SystemTime},
};

use astreo::{Workspace, boards};
use astreo_engine::Engine;
use astreo_ui::Appearance;
use chrono::{Local, NaiveDate};
use gpui::{AppContext, HeadlessAppContext, px, size};
use image::{Rgba, RgbaImage};

fn main() {
	let (mut names, mut size) = (Vec::new(), None);
	let (mut light, mut english) = (false, false);
	let mut arguments = std::env::args().skip(1);
	while let Some(argument) = arguments.next() {
		match &*argument {
			"--size" => {
				let given = arguments.next().unwrap_or_default();
				let (width, height) = given.split_once('x').expect("a size, as 960x640");
				size = Some((width.parse().unwrap(), height.parse().unwrap()));
			}
			"--light" => light = true,
			"--english" => english = true,
			_ => names.push(argument),
		}
	}
	std::fs::create_dir_all("target/capture").unwrap();
	for mut board in boards::all() {
		if !names.is_empty() && !names.iter().any(|name| name == board.name) {
			continue;
		}
		let mut name = board.name.to_owned();
		if let Some((width, height)) = size {
			board.size = (width, height);
			name += &format!("-{width}x{height}");
		}
		if light {
			board.appearance = Appearance::Light;
			name += "-light";
		}
		if english {
			name += "-english";
		}
		let image = capture(&board, english);
		image.save(format!("target/capture/{name}.png")).unwrap();
		if name == board.name {
			compare(board.name, &image);
		}
	}
}

fn capture(board: &boards::Board, english: bool) -> RgbaImage {
	let mut cx = HeadlessAppContext::with_platform(
		gpui_platform::current_platform(true).text_system(),
		Arc::new(astreo_ui::Assets),
		gpui_platform::current_headless_renderer,
	);
	// The engine answers from its own thread.
	cx.allow_parking();
	// The drawings say «9:00» and «2 min», and the days of a month: it is always this moment in them.
	let day = board.day.or(NaiveDate::from_ymd_opt(2026, 12, 31));
	let now = day.and_then(|day| day.and_hms_opt(11, 0, 0));
	let now = now.and_then(|now| now.and_local_timezone(Local).single());
	let now = SystemTime::from(now.expect("a morning like any other"));
	let state = cx.update(|cx| {
		astreo::prepare(cx);
		if !english {
			astreo::speak_spanish(cx);
		}
		cx.set_reduce_motion(true);
		cx.set_global(boards::Drawing);
		let state = astreo::start(Engine::start((board.data)(now)), cx);
		state.update(cx, |state, cx| state.set_now(now, cx));
		state
	});
	let (width, height) = board.size;
	let window = cx
		.open_window(size(px(width), px(height)), |window, cx| {
			let workspace = cx.new(|cx| Workspace::new(state, window, cx));
			astreo_ui::set_appearance(board.appearance, window, cx);
			workspace
		})
		.unwrap();
	let workspace = window.entity(&cx).unwrap();
	settle(&cx);
	cx.update(|cx| boards::open_sample_task(&workspace, cx));
	settle(&cx);
	cx.update_window(window.into(), |_, window, cx| {
		(board.set)(&workspace, window, cx);
	})
	.unwrap();
	settle(&cx);
	cx.update_window(window.into(), |_, window, cx| {
		// The second time, lists know how tall their rows are.
		for _ in 0..3 {
			window.refresh();
			window.draw(cx).clear(cx);
		}
		window.render_to_image().unwrap()
	})
	.unwrap()
}

/// Waits for the engine and lets the views hear it.
fn settle(cx: &HeadlessAppContext) {
	for _ in 0..10 {
		cx.run_until_parked();
		std::thread::sleep(Duration::from_millis(5));
	}
	cx.run_until_parked();
}

fn compare(name: &str, image: &RgbaImage) {
	let path = Path::new("design").join(format!("{name}.png"));
	let Ok(drawing) = image::open(&path) else {
		println!("{name}: no drawing at {}", path.display());
		return;
	};
	let drawing = drawing.to_rgba8();
	if drawing.dimensions() != image.dimensions() {
		println!(
			"{name}: is {:?} and its drawing {:?}",
			image.dimensions(),
			drawing.dimensions()
		);
		return;
	}
	let mut diff = drawing.clone();
	let (mut some, mut much) = (0u32, 0u32);
	for ((ours, theirs), out) in image.pixels().zip(drawing.pixels()).zip(diff.pixels_mut()) {
		let apart = (0..3).map(|i| ours[i].abs_diff(theirs[i])).max().unwrap();
		some += u32::from(apart > 8);
		much += u32::from(apart > 24);
		*out = if apart > 24 {
			Rgba([255, 40, 40, 255])
		} else {
			Rgba([theirs[0] / 3, theirs[1] / 3, theirs[2] / 3, 255])
		};
	}
	diff.save(format!("target/capture/{name}.diff.png"))
		.unwrap();
	let share = |count: u32| f64::from(count) * 100. / f64::from(image.width() * image.height());
	println!(
		"{name}: {:.2} % of the pixels differ, {:.2} % clearly",
		share(some),
		share(much)
	);
}
