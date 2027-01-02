//! How the person left the panel of each task, so it begins like that also the next time the app
//! opens. It is kept in a small file next to the database: it is of this computer and of the
//! window, not of what the person does.

use std::{
	fs,
	path::{Path, PathBuf},
	time::Duration,
};

use astreo_engine::{Readers, TaskId, replace};
use gpui::{App, Global, Task};
use serde::{Deserialize, Serialize};

use super::panel::PanelView;

const SETTLES: Duration = Duration::from_millis(500);
/// The tasks that are kept: the last ones whose panel moved.
const MOST: usize = 200;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Left {
	pub(super) open: bool,
	pub(super) view: PanelView,
	pub(super) below: Option<PanelView>,
}

#[derive(Default)]
struct Kept {
	/// None when nothing outlives the window, as in the sample.
	file: Option<PathBuf>,
	/// The last one that moved is at the end.
	tasks: Vec<(TaskId, Left)>,
	/// Writes a while after the last change.
	writing: Option<Task<()>>,
}

impl Global for Kept {}

/// From here on the panels are kept, next to `database`.
pub fn init(database: &Path, cx: &mut App) {
	let file = database.with_file_name("panels.json");
	let tasks = fs::read(&file)
		.ok()
		.and_then(|written| serde_json::from_slice(&written).ok())
		.unwrap_or_default();
	cx.set_global(Kept {
		file: Some(file),
		tasks,
		writing: None,
	});
	cx.on_app_quit(|cx| {
		write(cx);
		async {}
	})
	.detach();
}

/// The first time, it is closed.
pub(super) fn of(task: TaskId, cx: &App) -> Left {
	cx.try_global::<Kept>()
		.and_then(|kept| kept.tasks.iter().find(|(id, _)| *id == task))
		.map(|(_, left)| *left)
		.unwrap_or_default()
}

/// As in the drawings, which have it open.
#[cfg(feature = "sample")]
pub fn open_first(task: TaskId, cx: &mut App) {
	let left = Left {
		open: true,
		..of(task, cx)
	};
	keep(task, left, cx);
}

pub(super) fn keep(task: TaskId, left: Left, cx: &mut App) {
	if of(task, cx) == left {
		return;
	}
	let writing = cx.spawn(async move |cx| {
		cx.background_executor().timer(SETTLES).await;
		cx.update(write);
	});
	let kept = cx.default_global::<Kept>();
	kept.tasks.retain(|(id, _)| *id != task);
	kept.tasks.push((task, left));
	let over = kept.tasks.len().saturating_sub(MOST);
	kept.tasks.drain(..over);
	kept.writing = Some(writing);
}

fn write(cx: &mut App) {
	let Some(kept) = cx.try_global::<Kept>() else {
		return;
	};
	let (Some(file), Ok(written)) = (&kept.file, serde_json::to_vec(&kept.tasks)) else {
		return;
	};
	// Losing it only means that they begin closed.
	if let Err(error) = replace(file, &written, Readers::Private) {
		eprintln!("astreo: how the panels were left was not kept: {error}");
	}
}

#[cfg(test)]
mod tests {
	use gpui::TestAppContext;

	use super::*;

	#[gpui::test]
	fn a_panel_begins_as_it_was_left_the_last_time(cx: &mut TestAppContext) {
		let folder = tempfile::tempdir().unwrap();
		let database = folder.path().join("astreo.db");
		let (moved, other) = (TaskId(1), TaskId(2));
		let left = Left {
			open: true,
			view: PanelView::Terminal,
			below: Some(PanelView::Changes),
		};
		cx.update(|cx| {
			init(&database, cx);
			assert!(!of(moved, cx).open);
			keep(moved, left, cx);
		});
		cx.executor().advance_clock(SETTLES);
		cx.run_until_parked();
		cx.update(|cx| {
			// The app opens again.
			init(&database, cx);
			assert_eq!(of(moved, cx), left);
			assert_eq!(of(other, cx), Left::default());
		});
	}

	#[gpui::test]
	fn what_can_not_be_read_begins_closed(cx: &mut TestAppContext) {
		let folder = tempfile::tempdir().unwrap();
		fs::write(folder.path().join("panels.json"), "[[1, {\"open\":").unwrap();
		cx.update(|cx| {
			init(&folder.path().join("astreo.db"), cx);
			assert_eq!(of(TaskId(1), cx), Left::default());
		});
	}
}
