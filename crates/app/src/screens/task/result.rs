//! What a turn left to see, which opens where the person can see it whole.

use std::{
	ffi::OsStr,
	path::{Component, Path, PathBuf},
};

use astreo_engine::{Preview, TaskId};
use astreo_ui::{ActiveTheme, HintAlign, TextExt, hint};
use gpui::{App, Context, Div, Entity, Role, Stateful, div, prelude::*, px};

use super::chat::{Chat, ChatEvent, preview};
use crate::{AppState, text::task as text};

/// Where a file of the copy is seen.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Opens {
	/// In the files of the task.
	Files,
	/// With the program of this computer.
	System(PathBuf),
}

/// What the files of the task can draw.
const DRAWN: [&str; 7] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "tiff"];

fn is_one_of(file: &Path, endings: &[&str]) -> bool {
	let end = file.extension().and_then(OsStr::to_str);
	end.is_some_and(|end| endings.contains(&&*end.to_ascii_lowercase()))
}

/// Whether a name does not lead out of the copy by itself. Its links may.
pub(super) fn stays_inside(name: &str) -> bool {
	Path::new(name)
		.components()
		.all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
}

/// The file that the system would open, once its links are followed. Nothing if it is not in the
/// copy or is not of these kinds: the agent wrote it, and the system runs some of the others.
pub(super) fn for_system(copy: &Path, name: &str, endings: &[&str]) -> Option<PathBuf> {
	let copy = copy.canonicalize().ok()?;
	let real = copy.join(name).canonicalize().ok()?;
	(real.starts_with(&copy) && real.is_file() && is_one_of(&real, endings)).then_some(real)
}

/// Nothing when there is nowhere to see it. What the files can't draw goes to the system only if
/// the copy is in this computer and it is a PDF.
pub(super) fn opens(path: &str, copy: Option<&Path>, is_device: bool) -> Option<Opens> {
	if !stays_inside(path) {
		return None;
	}
	if is_one_of(Path::new(path), &DRAWN) {
		return Some(Opens::Files);
	}
	for_system(copy.filter(|_| !is_device)?, path, &["pdf"]).map(Opens::System)
}

/// The sheets of a result and its name. Pressing them opens the file of each.
pub(super) fn result(
	entry: usize,
	name: &str,
	previews: &[Preview],
	paths: &[String],
	task: TaskId,
	state: &Entity<AppState>,
	cx: &Context<Chat>,
) -> Stateful<Div> {
	let known = state.read(cx);
	let (copy, is_device) = (known.review(task).copy.clone(), known.is_device());
	let press = |at: usize, part: Div, cx: &Context<Chat>| {
		// Several sheets can be the pages of one file.
		let path = paths.get(at).or_else(|| paths.first());
		let found = path.and_then(|path| {
			let opens = opens(path, copy.as_deref(), is_device)?;
			Some((path.clone(), opens))
		});
		let Some((path, opens)) = found else {
			return part.into_any_element();
		};
		let words = text::open_result(&path, cx);
		let theme = cx.theme();
		let button = part
			.id(("open-result", entry * 100 + at))
			.debug_selector(move || format!("open-result-{at}"))
			.role(Role::Button)
			.aria_label(words.clone())
			.tab_index(0)
			.cursor_pointer()
			.rounded(px(4.))
			.focus_visible(|part| part.bg(theme.fill_2))
			.on_click(cx.listener(move |_, _, _, cx| match &opens {
				Opens::Files => cx.emit(ChatEvent::OpenFile(path.clone())),
				Opens::System(file) => open_with_system(file, cx),
			}));
		hint(("result", entry * 100 + at), words)
			.align(HintAlign::Left)
			.child(button)
			.into_any_element()
	};
	let theme = cx.theme();
	let sheets: Vec<_> = previews
		.iter()
		.enumerate()
		.map(|(at, sheet)| {
			let sheet = div().flex_none().child(preview(sheet, cx));
			press(at, sheet, cx)
		})
		.collect();
	let words = div()
		.pb(px(1.))
		.small()
		.text_color(theme.text_3)
		.child(name.to_owned());
	div()
		.id(("result", entry))
		.flex()
		.items_end()
		.gap(px(8.))
		.children(sheets)
		.child(press(previews.len(), words, cx))
}

fn open_with_system(file: &Path, cx: &mut App) {
	cx.open_with_system(file);
}

#[cfg(test)]
mod tests {
	use std::{fs, os::unix::fs::symlink};

	use super::*;

	#[test]
	fn the_system_only_opens_a_pdf_of_the_copy_in_this_computer() {
		let name = format!("astreo-result-{}", std::process::id());
		let folder = std::env::temp_dir().join(name);
		_ = fs::remove_dir_all(&folder);
		let copy = folder.join("copy");
		fs::create_dir_all(&copy).unwrap();
		for file in ["copy/a.pdf", "copy/run.command", "outside.pdf"] {
			fs::write(folder.join(file), "x").unwrap();
		}
		symlink(folder.join("outside.pdf"), copy.join("out.pdf")).unwrap();
		symlink(copy.join("run.command"), copy.join("run.pdf")).unwrap();
		let real = copy.canonicalize().unwrap().join("a.pdf");
		assert_eq!(
			opens("a.pdf", Some(&copy), false),
			Some(Opens::System(real))
		);
		assert_eq!(opens("a.pdf", Some(&copy), true), None);
		assert_eq!(opens("a.pdf", None, false), None);
		for path in [
			"out.pdf",
			"run.pdf",
			"run.command",
			"../outside.pdf",
			"gone.pdf",
		] {
			assert_eq!(opens(path, Some(&copy), false), None, "{path}");
		}
		assert_eq!(opens("b.PNG", None, true), Some(Opens::Files));
		// A picture by its name only, as the audit opens them.
		symlink(copy.join("run.command"), copy.join("report.png")).unwrap();
		symlink(folder.join("outside.pdf"), copy.join("sheet.png")).unwrap();
		fs::write(copy.join("drawn.png"), "x").unwrap();
		let open = |name| for_system(&copy, name, &["png", "pdf"]).is_some();
		assert_eq!(
			["drawn.png", "report.png", "sheet.png", "gone.png"].map(open),
			[true, false, false, false]
		);
		fs::remove_dir_all(folder).unwrap();
	}
}
