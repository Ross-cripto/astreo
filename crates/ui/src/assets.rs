//! The files that travel inside the program: fonts, icons, agents' marks and projects' drawings.

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

/// One file per weight: GPUI does not pick weights from a variable font.
pub(crate) const FONTS: [&[u8]; 8] = [
	include_bytes!("../assets/fonts/Geist-Regular.ttf"),
	include_bytes!("../assets/fonts/Geist-Italic.ttf"),
	include_bytes!("../assets/fonts/Geist-Medium.ttf"),
	include_bytes!("../assets/fonts/Geist-MediumPlus.ttf"),
	include_bytes!("../assets/fonts/Geist-SemiBold.ttf"),
	include_bytes!("../assets/fonts/Geist-SemiBoldPlus.ttf"),
	include_bytes!("../assets/fonts/IoskeleyMonoTerm-Regular.ttf"),
	include_bytes!("../assets/fonts/IoskeleyMonoTerm-Medium.ttf"),
];

macro_rules! drawings {
	($(#[$doc:meta])* $name:ident, $files:ident, { $($variant:ident => $path:literal,)* }) => {
		$(#[$doc])*
		#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
		pub enum $name {
			$($variant,)*
		}

		impl $name {
			pub(crate) fn path(self) -> &'static str {
				match self {
					$(Self::$variant => $path,)*
				}
			}
		}

		const $files: &[(&str, &[u8])] = &[
			$(($path, include_bytes!(concat!("../assets/", $path))),)*
		];
	};
}

drawings!(/// An icon, drawn with a line on a 16 by 16 grid. A new one is a file in `assets/icons` and a line here.
IconName, ICONS, {
	Audit => "icons/audit.svg",
	Bars => "icons/bars.svg",
	Bell => "icons/bell.svg",
	Board => "icons/board.svg",
	Book => "icons/book.svg",
	Bot => "icons/bot.svg",
	Box => "icons/box.svg",
	Branch => "icons/branch.svg",
	Check => "icons/check.svg",
	ChevronDown => "icons/chevron-down.svg",
	ChevronLeft => "icons/chevron-left.svg",
	ChevronRight => "icons/chevron-right.svg",
	Clock => "icons/clock.svg",
	Close => "icons/close.svg",
	Code => "icons/code.svg",
	Collapse => "icons/collapse.svg",
	Columns => "icons/columns.svg",
	Comment => "icons/comment.svg",
	Copy => "icons/copy.svg",
	Cycle => "icons/cycle.svg",
	Data => "icons/data.svg",
	Devices => "icons/devices.svg",
	Diff => "icons/diff.svg",
	Enter => "icons/enter.svg",
	Expand => "icons/expand.svg",
	Eye => "icons/eye.svg",
	File => "icons/file.svg",
	Flask => "icons/flask.svg",
	Folder => "icons/folder.svg",
	Globe => "icons/globe.svg",
	Half => "icons/half.svg",
	Harness => "icons/harness.svg",
	Home => "icons/home.svg",
	Key => "icons/key.svg",
	Laptop => "icons/laptop.svg",
	Lines => "icons/lines.svg",
	Mac => "icons/mac.svg",
	Lock => "icons/lock.svg",
	Market => "icons/market.svg",
	Mention => "icons/mention.svg",
	Microphone => "icons/microphone.svg",
	Minus => "icons/minus.svg",
	More => "icons/more.svg",
	Note => "icons/note.svg",
	Open => "icons/open.svg",
	Overview => "icons/overview.svg",
	Palette => "icons/palette.svg",
	Panel => "icons/panel.svg",
	PanelOpen => "icons/panel-open.svg",
	Panes => "icons/panes.svg",
	Pause => "icons/pause.svg",
	Pencil => "icons/pencil.svg",
	Person => "icons/person.svg",
	Phone => "icons/phone.svg",
	Pin => "icons/pin.svg",
	Pinned => "icons/pinned.svg",
	Plus => "icons/plus.svg",
	Pointer => "icons/pointer.svg",
	PullRequest => "icons/pull-request.svg",
	Question => "icons/question.svg",
	Reload => "icons/reload.svg",
	Popout => "icons/popout.svg",
	Restore => "icons/restore.svg",
	Rows => "icons/rows.svg",
	Search => "icons/search.svg",
	SearchCheck => "icons/search-check.svg",
	Settings => "icons/settings.svg",
	Shield => "icons/shield.svg",
	Sidebar => "icons/sidebar.svg",
	SingleColumn => "icons/single-column.svg",
	Slash => "icons/slash.svg",
	Swap => "icons/swap.svg",
	Stop => "icons/stop.svg",
	Tasks => "icons/tasks.svg",
	Terminal => "icons/terminal.svg",
	Today => "icons/today.svg",
	Tower => "icons/tower.svg",
	Tray => "icons/tray.svg",
	Undo => "icons/undo.svg",
	Unfold => "icons/unfold.svg",
	Warning => "icons/warning.svg",
});

drawings!(/// The mark of a coding agent.
AgentMark, MARKS, {
	Claude => "marks/claude.svg",
	Codex => "marks/codex.svg",
	Cursor => "marks/cursor.svg",
});

drawings!(/// The mark of a service that is not an agent.
ServiceMark, SERVICES, {
	GitHub => "marks/github.svg",
});

drawings!(/// What is drawn on the tile of a project.
TileName, TILES, {
	Bag => "projects/bag.svg",
	Calendar => "projects/calendar.svg",
	Clock => "projects/clock.svg",
	Notebook => "projects/notebook.svg",
	Picture => "projects/picture.svg",
	Plant => "projects/plant.svg",
	Pot => "projects/pot.svg",
	Stroke => "projects/stroke.svg",
});

drawings!(/// The small pieces of a control that are more than a box.
ShapeName, SHAPES, {
	Box => "shapes/box.svg",
	Done => "shapes/done.svg",
	Person => "shapes/person.svg",
	Tick => "shapes/tick.svg",
	Ticked => "shapes/ticked.svg",
	Unticked => "shapes/unticked.svg",
});

/// Hands GPUI the drawings by path. `name.svg?stroke=1.5` is the same drawing with another line.
pub struct Assets;

impl AssetSource for Assets {
	fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
		let (path, stroke) = match path.split_once("?stroke=") {
			Some((path, stroke)) => (path, Some(stroke)),
			None => (path, None),
		};
		let file = [ICONS, MARKS, SERVICES, TILES, SHAPES]
			.into_iter()
			.flatten()
			.find(|(name, _)| *name == path);
		let Some((_, bytes)) = file else {
			return Ok(None);
		};
		let Some(stroke) = stroke else {
			return Ok(Some(Cow::Borrowed(bytes)));
		};
		let drawing = std::str::from_utf8(bytes)?;
		let (before, after) = drawing
			.split_once("stroke-width=\"")
			.unwrap_or((drawing, ""));
		let after = after.split_once('"').map_or(after, |(_, rest)| rest);
		Ok(Some(Cow::Owned(
			format!("{before}stroke-width=\"{stroke}\"{after}").into_bytes(),
		)))
	}

	fn list(&self, path: &str) -> Result<Vec<SharedString>> {
		let files = [ICONS, MARKS, SERVICES, TILES, SHAPES]
			.into_iter()
			.flatten();
		Ok(files
			.filter(|(name, _)| name.starts_with(path))
			.map(|(name, _)| (*name).into())
			.collect())
	}
}
