//! Bots at every size the app draws them, and what the ones at work cost.
//!
//! `cargo run -p astreo-ui --example bots` opens them. With `--measure <bots> <seconds>` it opens
//! that many at work, prints how much of a core they took while the window was in front and quits.
//! With `--behind` too, the window opens behind the others, where the bots stay still.

use std::{
	process::Command,
	time::{Duration, Instant},
};

use astreo_ui::{ActiveTheme, BotColor, BotMood, BotShape, bot};
use gpui::{
	App, AsyncApp, Bounds, Context, TitlebarOptions, Window, WindowBounds, WindowHandle,
	WindowOptions, div, prelude::*, px, size,
};

const SHAPES: [(BotShape, BotColor); 8] = [
	(BotShape::Ball, BotColor::LAVENDER),
	(BotShape::Hexagon, BotColor::BLUE),
	(BotShape::Drop, BotColor::YELLOW),
	(BotShape::Cloud, BotColor::PINK),
	(BotShape::Capsule, BotColor::VIOLET),
	(BotShape::Peak, BotColor(0x3fb37f)),
	(BotShape::Box, BotColor(0xe0705a)),
	(BotShape::Egg, BotColor(0x8a93a6)),
];

/// The sizes of the app. The last ones are in the panel, when one is made and in the empty screen.
const SIZES: [f32; 11] = [18., 20., 22., 24., 25., 26., 30., 40., 52., 92., 120.];

struct Bots {
	/// How many at work, for measuring. Without it, all of them at every size.
	at_work: Option<usize>,
}

impl Render for Bots {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let page = div().size_full().p(px(24.)).bg(cx.theme().pane);
		if let Some(at_work) = self.at_work {
			// As many as fit in the sidebar, and the one being talked to.
			return page.flex().gap(px(16.)).children((0..at_work).map(|index| {
				let (shape, color) = SHAPES[index % SHAPES.len()];
				let size = if index == 0 { 25. } else { 30. };
				bot(("bot", index), shape, color, size).mood(BotMood::Working)
			}));
		}
		let moods = [
			BotMood::Working,
			BotMood::Calm,
			BotMood::News,
			BotMood::Paused,
		];
		page.flex()
			.flex_col()
			.gap(px(10.))
			.children(SIZES.iter().enumerate().map(|(row, &size)| {
				let bots = (0..8).map(move |column| {
					let (shape, color) = SHAPES[column];
					bot(("bot", row * 8 + column), shape, color, size).mood(moods[column % 4])
				});
				div().flex().items_end().gap(px(14.)).children(bots)
			}))
	}
}

fn main() {
	let arguments: Vec<String> = std::env::args().skip(1).collect();
	let number = |index: usize| arguments.get(index).and_then(|number| number.parse().ok());
	let measure = (arguments.first().is_some_and(|first| first == "--measure"))
		.then(|| (number(1).unwrap_or(6), number(2).unwrap_or(20)));
	let behind = arguments.iter().any(|argument| argument == "--behind");
	gpui_platform::application().run(move |cx: &mut App| {
		astreo_ui::init(cx);
		let size = match measure {
			Some(_) => size(px(420.), px(120.)),
			None => size(px(1180.), px(780.)),
		};
		let options = WindowOptions {
			window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size, cx))),
			titlebar: Some(TitlebarOptions {
				title: Some("Bots".into()),
				..Default::default()
			}),
			focus: !behind,
			..Default::default()
		};
		cx.on_window_closed(|cx, _| cx.quit()).detach();
		let at_work = measure.map(|(bots, _)| bots);
		cx.spawn(async move |cx| {
			let window = cx
				.open_window(options, move |_, cx| cx.new(|_| Bots { at_work }))
				.await
				.expect("a window opens");
			if !behind {
				cx.update(|cx| cx.activate(true));
			}
			if let Some((_, seconds)) = measure {
				cost(window, seconds as u64, cx).await;
			}
		})
		.detach();
	});
}

async fn cost(window: WindowHandle<Bots>, seconds: u64, cx: &mut AsyncApp) {
	let timers = cx.background_executor().clone();
	let wait = |seconds| timers.timer(Duration::from_secs(seconds));
	wait(3).await;
	let (started, before) = (Instant::now(), processor_time());
	let mut in_front = 0;
	for _ in 0..seconds {
		wait(1).await;
		let active = window.update(cx, |_, window, _| window.is_window_active());
		in_front += u64::from(active.unwrap_or_default());
	}
	let spent = (processor_time() - before) / started.elapsed().as_secs_f64();
	println!(
		"{:.2} % of a core, in front {in_front} of {seconds} s",
		spent * 100.
	);
	cx.update(|cx| cx.quit());
}

/// The seconds of processor this program took, as the system counts them.
fn processor_time() -> f64 {
	let id = std::process::id().to_string();
	let output = Command::new("ps").args(["-o", "time=", "-p", &id]).output();
	let text = output.map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned());
	let parts = text.unwrap_or_default();
	parts.split(':').fold(0., |total, part| {
		total * 60. + part.parse::<f64>().unwrap_or_default()
	})
}
