//! One thing that can be brought, and how it shows in the menu.

use std::ops::Range;

use astreo_engine::{
	Agent, Brought, Changes, FileChange, Task,
	reach::{AtHand, NameKind, ProjectFile, Who, is_text},
};
use astreo_ui::{
	ActiveTheme, BotColor, BotShape, IconName, TextExt, agent_mark, bot, counts, icon, piece, rich,
};
use gpui::{AnyElement, App, Div, SharedString, div, prelude::*, px};

use super::mention::name_of;
use crate::{AppState, look, reach::Thing, text::search as text};

#[derive(Clone)]
pub struct Item {
	pub brought: Brought,
	/// How its uses are remembered, if they are.
	pub key: String,
	start: Start,
	name: SharedString,
	/// What was found of its name, in bytes.
	marks: Vec<Range<usize>>,
	detail: String,
	end: End,
}

#[derive(Clone)]
enum Start {
	Icon(IconName),
	Agent(Agent),
	Bot(BotShape, u32),
}

#[derive(Clone)]
enum End {
	Nothing,
	Text(String),
	Counts(usize, usize),
}

/// What there is to say of something besides its name.
pub struct Around<'a> {
	pub state: &'a AppState,
	pub changes: &'a Changes,
	pub at_hand: &'a AtHand,
	/// It was looked for, so it is among things of other kinds and says what it is.
	pub is_found: bool,
}

impl Item {
	pub fn new(thing: &Thing, around: &Around, cx: &App) -> Option<Self> {
		let brought = match thing {
			Thing::File(at) => return Some(Self::file(at.file(), thing.key(), around)),
			Thing::Task(task) | Thing::Closed(task) => {
				return Some(Self::task(task, thing.key(), around, cx));
			}
			Thing::Bot(bot) => Brought::Bot {
				who: Who::Bot(bot.id),
				name: bot.name.clone(),
				purpose: bot.purpose.clone(),
				shape: bot.shape,
				color: bot.color,
			},
			Thing::Bring(brought) => brought.clone(),
			_ => return None,
		};
		let (start, name, detail, end) = match &brought {
			Brought::Changes => {
				let files = &around.changes.files;
				let sum = |of: fn(&FileChange) -> usize| files.iter().map(|file| of(file)).sum();
				(
					Start::Icon(IconName::Diff),
					text::the_changes(cx).into(),
					text::changed_files(files.len(), cx),
					End::Counts(sum(|file| file.added), sum(|file| file.removed)),
				)
			}
			Brought::Preview => (
				Start::Icon(IconName::Globe),
				text::the_preview(cx).into(),
				text::of_the_preview(cx).to_owned(),
				End::Nothing,
			),
			Brought::Terminal => (
				Start::Icon(IconName::Terminal),
				text::the_terminal(cx).into(),
				text::of_the_terminal(cx).to_owned(),
				End::Nothing,
			),
			Brought::File { path } => {
				let file = ProjectFile {
					path: path.as_str().into(),
					size: None,
				};
				return Some(Self::file(&file, thing.key(), around));
			}
			Brought::Name {
				name, path, first, ..
			} => {
				let names = &around.at_hand.names;
				let known = names
					.iter()
					.find(|known| *known.name == **name && known.first == *first);
				let kind = known.map(|known| match known.kind {
					NameKind::Function => text::function(cx),
					NameKind::Type => text::type_(cx),
				});
				(
					Start::Icon(IconName::Code),
					name.clone(),
					text::line_of(name_of(path), *first, cx),
					kind.map_or(End::Nothing, |kind| End::Text(kind.to_owned())),
				)
			}
			Brought::Bot {
				who,
				name,
				purpose,
				shape,
				color,
			} => {
				let kind = match who {
					Who::Bot(_) => text::a_bot(cx),
					Who::Agent(_) => text::an_agent(cx),
				};
				(
					Start::Bot(look::shape(*shape), *color),
					name.clone(),
					purpose.clone(),
					if around.is_found {
						End::Text(kind.to_owned())
					} else {
						End::Nothing
					},
				)
			}
			Brought::Web { what } => {
				let detail = if astreo_engine::reach::is_address(what) {
					text::a_page(cx)
				} else {
					text::on_the_web(cx)
				};
				(
					Start::Icon(IconName::Globe),
					what.clone(),
					detail.to_owned(),
					End::Nothing,
				)
			}
			// These are made from others, and never found.
			Brought::Lines { .. } | Brought::Task { .. } | Brought::Copy { .. } => return None,
		};
		Some(Self {
			key: thing.key(),
			brought,
			start,
			name: name.into(),
			marks: Vec::new(),
			detail,
			end,
		})
	}

	fn file(file: &ProjectFile, key: String, around: &Around) -> Self {
		let path = &*file.path;
		let (folder, name) = path.split_at(path.rfind('/').map_or(0, |at| at + 1));
		let changed = around.changes.files.iter().find(|file| file.path == path);
		let end = match (changed, file.size) {
			(Some(change), _) if change.added + change.removed > 0 => {
				End::Counts(change.added, change.removed)
			}
			(_, Some(size)) if !is_text(path) => End::Text(text::size(size)),
			_ => End::Nothing,
		};
		Self {
			brought: Brought::File { path: path.into() },
			key,
			start: Start::Icon(IconName::File),
			name: name.to_owned().into(),
			marks: Vec::new(),
			detail: folder.to_owned(),
			end,
		}
	}

	fn task(task: &Task, key: String, around: &Around, cx: &App) -> Self {
		let project = around.state.world.project(task.project);
		let when = text::when(task.changed_at, around.state.now, cx);
		Self {
			brought: Brought::Task {
				id: task.id,
				title: task.title.clone(),
			},
			key,
			start: Start::Agent(task.agent),
			name: task.title.clone().into(),
			marks: Vec::new(),
			detail: project
				.map(|project| project.name.clone())
				.unwrap_or_default(),
			end: End::Text(if around.is_found {
				text::task_from(&when, cx)
			} else {
				when
			}),
		}
	}

	pub fn marked(mut self, marks: Vec<Range<usize>>) -> Self {
		self.marks = marks;
		self
	}

	pub fn name(&self) -> &SharedString {
		&self.name
	}

	/// The file whose lines can be chosen, and those it starts with.
	pub fn lines(&self) -> Option<(&str, Option<Range<usize>>)> {
		match &self.brought {
			Brought::File { path } if is_text(path) => Some((path, None)),
			Brought::Name {
				path, first, last, ..
			} => Some((path, Some(*first as usize - 1..*last as usize - 1))),
			_ => None,
		}
	}

	/// What goes in its row.
	pub fn render(&self, is_chosen: bool, cx: &App) -> impl IntoIterator<Item = AnyElement> {
		let theme = cx.theme();
		let quiet = if is_chosen { theme.live } else { theme.text_3 };
		let start = match &self.start {
			Start::Icon(name) => icon(*name).size(15.).color(theme.text_2).into_any_element(),
			Start::Agent(agent) => {
				agent_mark(look::mark(*agent), 15., false, cx).into_any_element()
			}
			Start::Bot(shape, color) => {
				bot("face", *shape, BotColor(*color), 20.).into_any_element()
			}
		};
		let end = match &self.end {
			End::Nothing => None,
			End::Text(text) => Some(text.clone().into_any_element()),
			End::Counts(added, removed) => Some(counts(*added, *removed, cx).into_any_element()),
		};
		let detail = div()
			.min_w_0()
			.truncate()
			.text_color(quiet)
			.child(self.detail.clone());
		[
			column(start).into_any_element(),
			self.render_name(cx).into_any_element(),
			first_to_be_cut(detail).into_any_element(),
			div()
				.ml_auto()
				.flex_none()
				.tabular()
				.text_size(px(12.))
				.text_color(quiet)
				.children(end)
				.into_any_element(),
		]
	}

	fn render_name(&self, cx: &App) -> Div {
		let ink = cx.theme().accent_ink;
		let mut pieces = Vec::new();
		let mut done = 0;
		for mark in &self.marks {
			pieces.push(piece(self.name[done..mark.start].to_owned()));
			pieces.push(
				piece(self.name[mark.clone()].to_owned())
					.weight(600.)
					.color(ink),
			);
			done = mark.end;
		}
		pieces.push(piece(self.name[done..].to_owned()));
		div()
			.min_w_0()
			.truncate()
			.type_size(14., 20.)
			.child(rich(pieces))
	}
}

/// Where the sign of a row goes.
pub fn column(sign: impl IntoElement) -> Div {
	div()
		.flex_none()
		.w(px(22.))
		.flex()
		.justify_center()
		.child(sign)
}

/// The name of something is the last of its row to lose letters.
pub fn first_to_be_cut(mut piece: Div) -> Div {
	piece.style().flex_shrink = Some(1000.);
	piece
}
