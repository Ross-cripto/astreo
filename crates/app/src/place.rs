//! Where the window was and how big, so it opens there the next time. It is kept in a small file
//! next to the database: it is of this computer and of the window, not of what the person does.

use std::{
	fs, io,
	path::{Path, PathBuf},
	time::Duration,
};

use gpui::{
	App, Bounds, Context, Global, Pixels, Task, Window, WindowBounds, WindowOptions, point, px,
	size,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Place {
	/// Which screen, on the systems that can say. On macOS the rest counts from its corner.
	display: Option<String>,
	x: f32,
	y: f32,
	width: f32,
	height: f32,
	filling: Filling,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Filling {
	None,
	Maximized,
	Fullscreen,
}

struct Kept {
	file: PathBuf,
	place: Option<Place>,
	/// Writes a while after the window stops moving.
	writing: Option<Task<()>>,
}

impl Global for Kept {}

const SETTLES: Duration = Duration::from_millis(500);
/// How much of the window has to stay on the screen to take hold of it.
const HOLD: f32 = 120.;
const BAR: f32 = 40.;

/// From here on the window is kept, next to `database`.
pub fn init(database: &Path, cx: &mut App) {
	let file = database.with_file_name("window.json");
	let place = fs::read(&file)
		.ok()
		.and_then(|written| serde_json::from_slice(&written).ok());
	cx.set_global(Kept {
		file,
		place,
		writing: None,
	});
	cx.on_app_quit(|cx| {
		write(cx);
		async {}
	})
	.detach();
}

/// Opens the window where it was, if that is still somewhere on a screen.
pub fn restore(options: &mut WindowOptions, cx: &App) {
	let Some(place) = cx.try_global::<Kept>().and_then(|kept| kept.place.clone()) else {
		return;
	};
	let displays = cx.displays();
	let same = displays.iter().find(|display| {
		display.uuid().ok().map(|uuid| uuid.to_string()) == place.display && place.display.is_some()
	});
	let Some(display) = same.cloned().or_else(|| cx.primary_display()) else {
		return;
	};
	let whole = display.bounds();
	// macOS counts from the corner of the screen and the others from the corner of them all.
	let screen = if cfg!(target_os = "macos") {
		Bounds::new(point(px(0.), px(0.)), whole.size)
	} else {
		whole
	};
	let least = options.window_min_size.unwrap_or_default();
	let bounds = fit(
		&place,
		screen,
		(least.width.as_f32(), least.height.as_f32()),
	);
	options.display_id = Some(display.id());
	options.window_bounds = Some(match place.filling {
		Filling::None => WindowBounds::Windowed(bounds),
		Filling::Maximized => WindowBounds::Maximized(bounds),
		Filling::Fullscreen => WindowBounds::Fullscreen(bounds),
	});
}

/// The kept rectangle on `screen`: never smaller than the window can be, and centered when what
/// was kept would leave no bar to take it by.
fn fit(place: &Place, screen: Bounds<Pixels>, least: (f32, f32)) -> Bounds<Pixels> {
	let (left, top) = (screen.origin.x.as_f32(), screen.origin.y.as_f32());
	let (across, down) = (screen.size.width.as_f32(), screen.size.height.as_f32());
	let width = place.width.min(across).max(least.0);
	let height = place.height.min(down).max(least.1);
	let held = place.x + width >= left + HOLD
		&& place.x <= left + across - HOLD
		&& place.y >= top
		&& place.y <= top + down - BAR;
	let (x, y) = if held {
		(place.x, place.y)
	} else {
		(
			left + ((across - width) / 2.).max(0.),
			top + ((down - height) / 2.).max(0.),
		)
	};
	Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
}

/// Keeps the place of the window of this view as it changes.
pub fn watch<T: 'static>(window: &mut Window, cx: &mut Context<T>) {
	if !cx.has_global::<Kept>() {
		return;
	}
	cx.observe_window_bounds(window, |_, window, cx| {
		let (bounds, filling) = match window.window_bounds() {
			WindowBounds::Windowed(bounds) => (bounds, Filling::None),
			WindowBounds::Maximized(bounds) => (bounds, Filling::Maximized),
			WindowBounds::Fullscreen(bounds) => (bounds, Filling::Fullscreen),
		};
		let place = Place {
			display: window
				.display(cx)
				.and_then(|display| display.uuid().ok())
				.map(|uuid| uuid.to_string()),
			x: bounds.origin.x.as_f32(),
			y: bounds.origin.y.as_f32(),
			width: bounds.size.width.as_f32(),
			height: bounds.size.height.as_f32(),
			filling,
		};
		let writing = cx.spawn(async move |_, cx| {
			cx.background_executor().timer(SETTLES).await;
			cx.update(write);
		});
		let kept = cx.global_mut::<Kept>();
		kept.place = Some(place);
		kept.writing = Some(writing);
	})
	.detach();
}

fn write(cx: &mut App) {
	let Some(kept) = cx.try_global::<Kept>() else {
		return;
	};
	let Some(Ok(written)) = kept.place.as_ref().map(serde_json::to_vec) else {
		return;
	};
	// Losing it only means the window opens in the middle.
	if let Err(error) = replace(&kept.file, &written) {
		eprintln!("astreo: the place of the window was not kept: {error}");
	}
}

/// Never leaves half a file, also if the computer goes off.
pub fn replace(file: &Path, written: &[u8]) -> io::Result<()> {
	let fresh = file.with_extension("json.new");
	fs::write(&fresh, written)?;
	fs::rename(&fresh, file)
}

#[cfg(test)]
mod tests {
	use super::*;

	fn place(x: f32, y: f32, width: f32, height: f32) -> Place {
		Place {
			display: None,
			x,
			y,
			width,
			height,
			filling: Filling::None,
		}
	}

	#[test]
	fn a_window_comes_back_where_it_can_be_reached() {
		let screen = Bounds::new(point(px(0.), px(0.)), size(px(1920.), px(1080.)));
		let fit = |place: Place| {
			let bounds = super::fit(&place, screen, (960., 600.));
			(
				bounds.origin.x.as_f32(),
				bounds.origin.y.as_f32(),
				bounds.size.width.as_f32(),
				bounds.size.height.as_f32(),
			)
		};
		assert_eq!(
			fit(place(40., 60., 1200., 800.)),
			(40., 60., 1200., 800.),
			"as it was"
		);
		assert_eq!(
			fit(place(-900., 0., 1000., 700.)),
			(460., 190., 1000., 700.),
			"off to a side"
		);
		assert_eq!(
			fit(place(0., 1070., 1000., 700.)),
			(460., 190., 1000., 700.),
			"under the screen"
		);
		assert_eq!(
			fit(place(0., 0., 5000., 100.)),
			(0., 0., 1920., 600.),
			"a bigger screen before"
		);
	}
}
