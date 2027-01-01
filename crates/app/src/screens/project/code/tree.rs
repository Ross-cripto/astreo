//! The files of some code, to open one. Only the rows in sight are built.

use std::{collections::HashSet, ops::Range, sync::Arc};

use astreo_engine::{
	browse::{CodeFiles, CodeOf, Mark},
	project::{Error, Tree},
};
use astreo_ui::{ActiveTheme, Field, FieldEvent, IconName, MenuKey, field_area, icon};
use gpui::{
	AnyElement, App, Context, Entity, EventEmitter, FocusHandle, Focusable, Hsla, KeyDownEvent,
	Render, Role, ScrollStrategy, SharedString, Subscription, UniformListScrollHandle, Window, div,
	prelude::*, px, uniform_list,
};

use super::quiet;
use crate::{
	AppState, Changed,
	actions::{ChooseRow, CloseRow, FirstRow, LastRow, NextRow, OpenRow, PreviousRow, ROWS},
	text::code as text,
};

/// As many files as anyone reads before writing one more letter.
const MOST_FOUND: usize = 200;

pub enum TreeEvent {
	/// The person wants to read this file.
	Open(String),
}

struct Row {
	path: String,
	name: SharedString,
	depth: usize,
	kind: Kind,
}

enum Kind {
	Folder {
		is_open: bool,
	},
	File,
	/// A file that was looked for, with the folder it is in.
	Found {
		folder: SharedString,
	},
}

pub struct FileTree {
	of: CodeOf,
	state: Entity<AppState>,
	files: Option<Result<Arc<CodeFiles>, Error>>,
	field: Entity<Field>,
	open: HashSet<String>,
	rows: Vec<Row>,
	/// The file in sight.
	current: Option<String>,
	/// The row the keyboard is on.
	at: Option<usize>,
	scroll: UniformListScrollHandle,
	focus: FocusHandle,
	_subscriptions: [Subscription; 2],
}

impl EventEmitter<TreeEvent> for FileTree {}

impl Focusable for FileTree {
	fn focus_handle(&self, _: &App) -> FocusHandle {
		self.focus.clone()
	}
}

impl FileTree {
	pub fn new(
		of: CodeOf,
		state: Entity<AppState>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let field = cx.new(|cx| {
			let mut field = Field::new(window, cx)
				.placeholder(text::filter(cx))
				.role(Role::SearchInput)
				.type_size(13., 20.);
			field.set_menu_open(true);
			field
		});
		let subscriptions = [
			cx.subscribe(&state, move |this, _, event, cx| {
				if *event == Changed::Code(of) {
					this.load(cx);
				}
			}),
			cx.subscribe_in(&field, window, |this, _, event, window, cx| match event {
				FieldEvent::Changed => this.filter(cx),
				FieldEvent::Menu(key) => this.key(*key, window, cx),
				_ => {}
			}),
		];
		let mut this = Self {
			of,
			state,
			files: None,
			field,
			open: HashSet::new(),
			rows: Vec::new(),
			current: None,
			at: None,
			scroll: UniformListScrollHandle::new(),
			focus: cx.focus_handle().tab_stop(true),
			_subscriptions: subscriptions,
		};
		this.load(cx);
		this
	}

	fn load(&mut self, cx: &mut Context<Self>) {
		let files = self.state.read(cx).code(self.of);
		let files = files.and_then(|code| code.files.clone());
		if let (Some(Ok(new)), Some(Ok(old))) = (&files, &self.files)
			&& Arc::ptr_eq(new, old)
		{
			return;
		}
		self.files = files;
		self.list(cx);
		// The name may have been written before there was anything to look in.
		if self.at.is_none() && !self.query(cx).is_empty() && !self.rows.is_empty() {
			self.at = Some(0);
		}
	}

	fn known(&self) -> Option<&Arc<CodeFiles>> {
		self.files.as_ref()?.as_ref().ok()
	}

	/// Shows which file is being read, with the folders it is in open.
	pub fn show(&mut self, path: Option<String>, cx: &mut Context<Self>) {
		if self.current == path {
			return;
		}
		self.current = path;
		let Some(path) = self.current.clone() else {
			return cx.notify();
		};
		let folders = path.match_indices('/').map(|(at, _)| path[..at].to_owned());
		self.open.extend(folders);
		self.list(cx);
		self.at = self.rows.iter().position(|row| row.path == path);
		if let Some(row) = self.at {
			self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
		}
	}

	fn query(&self, cx: &App) -> String {
		self.field.read(cx).text().trim().to_owned()
	}

	fn filter(&mut self, cx: &mut Context<Self>) {
		let was_at = self.at.take();
		self.list(cx);
		if self.query(cx).is_empty() {
			self.at = self
				.rows
				.iter()
				.position(|row| Some(&row.path) == self.current.as_ref());
			self.at = self.at.or(was_at.filter(|at| *at < self.rows.len()));
		} else {
			self.at = (!self.rows.is_empty()).then_some(0);
		}
		if let Some(row) = self.at {
			self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
		}
	}

	/// Makes the rows again. The keyboard stays on the same one.
	fn list(&mut self, cx: &mut Context<Self>) {
		let at = self.at.and_then(|at| self.rows.get(at));
		let at = at.map(|row| row.path.clone());
		let query = self.query(cx);
		let rows = self.known().map(|files| {
			if query.is_empty() {
				let mut rows = Vec::new();
				add(&files.tree, "", 0, &self.open, &mut rows);
				rows
			} else {
				files
					.tree
					.find(&query, MOST_FOUND)
					.into_iter()
					.map(found)
					.collect()
			}
		});
		self.rows = rows.unwrap_or_default();
		self.at = at.and_then(|path| self.rows.iter().position(|row| row.path == path));
		cx.notify();
	}

	fn key(&mut self, key: MenuKey, window: &mut Window, cx: &mut Context<Self>) {
		let is_empty = self.query(cx).is_empty();
		match key {
			// With nothing written there is nothing to choose from but the tree itself.
			MenuKey::Down if is_empty => {
				self.at = self.at.or((!self.rows.is_empty()).then_some(0));
				window.focus(&self.focus, cx);
				cx.notify();
			}
			MenuKey::Up if is_empty => {}
			MenuKey::Up => self.step(false, cx),
			MenuKey::Down => self.step(true, cx),
			MenuKey::Enter => self.choose(window, cx),
			MenuKey::Right => {}
			MenuKey::Tab => window.focus_next(cx),
			MenuKey::Escape => {
				self.field.update(cx, |field, cx| field.clear(window, cx));
				window.focus(&self.focus, cx);
			}
		}
	}

	fn go_to(&mut self, row: usize, cx: &mut Context<Self>) {
		if row < self.rows.len() {
			self.at = Some(row);
			self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
			cx.notify();
		}
	}

	fn step(&mut self, forwards: bool, cx: &mut Context<Self>) {
		let to = match (self.at, forwards) {
			(None, _) => 0,
			(Some(at), true) => at + 1,
			(Some(at), false) => at.saturating_sub(1),
		};
		self.go_to(to, cx);
	}

	fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		if let Some(at) = self.at {
			self.press(at, window, cx);
		}
	}

	/// Opens a file, or opens and closes a folder.
	fn press(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
		let Some(row) = self.rows.get(index) else {
			return;
		};
		self.at = Some(index);
		let path = row.path.clone();
		match row.kind {
			Kind::Folder { is_open } => self.set_open(path, !is_open, cx),
			Kind::File => cx.emit(TreeEvent::Open(path)),
			Kind::Found { .. } => {
				// It was found: the tree shows where it is.
				self.field.update(cx, |field, cx| field.clear(window, cx));
				window.focus(&self.focus, cx);
				cx.emit(TreeEvent::Open(path));
			}
		}
	}

	fn set_open(&mut self, path: String, is_open: bool, cx: &mut Context<Self>) {
		if is_open {
			self.open.insert(path);
		} else {
			self.open.remove(&path);
		}
		self.list(cx);
	}

	/// Right: into a folder.
	fn enter_folder(&mut self, cx: &mut Context<Self>) {
		let Some(row) = self.at.and_then(|at| self.rows.get(at)) else {
			return;
		};
		match row.kind {
			Kind::Folder { is_open: false } => self.set_open(row.path.clone(), true, cx),
			Kind::Folder { is_open: true } => self.step(true, cx),
			_ => {}
		}
	}

	/// Left: closes the folder, or goes to the one this is in.
	fn leave_folder(&mut self, cx: &mut Context<Self>) {
		let Some((at, row)) = self.at.and_then(|at| Some((at, self.rows.get(at)?))) else {
			return;
		};
		if let Kind::Folder { is_open: true } = row.kind {
			return self.set_open(row.path.clone(), false, cx);
		}
		let depth = row.depth;
		let above = self.rows[..at].iter().rposition(|row| row.depth < depth);
		if let Some(above) = above {
			self.go_to(above, cx);
		}
	}

	/// What is typed on the tree is the name of a file.
	fn typed(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
		let Some(typed) = typed(event) else {
			return;
		};
		if self.focus.is_focused(window) {
			cx.stop_propagation();
			self.field.update(cx, |field, cx| {
				field.insert_text(typed, window, cx);
				window.focus(&field.focus_handle(cx), cx);
			});
		}
	}

	fn row(&self, index: usize, writes: bool, cx: &mut Context<Self>) -> AnyElement {
		let theme = cx.theme();
		let Some(row) = self.rows.get(index) else {
			return div().into_any_element();
		};
		let quiet = theme.text_3;
		let is_folder = matches!(row.kind, Kind::Folder { .. });
		let is_current = !is_folder && self.current.as_ref() == Some(&row.path);
		let is_at = self.at == Some(index) && writes;
		let mark = self.known().and_then(|files| files.marks.get(&row.path));
		let color = match mark {
			_ if is_folder => theme.text_1,
			Some(mark) => ink(*mark, cx),
			None => theme.text_2,
		};
		let chevron = match row.kind {
			Kind::Folder { is_open } => Some(
				icon(if is_open {
					IconName::ChevronDown
				} else {
					IconName::ChevronRight
				})
				.size(12.)
				.color(quiet)
				.into_any_element(),
			),
			Kind::File => Some(div().flex_none().w(px(12.)).into_any_element()),
			Kind::Found { .. } => None,
		};
		let glyph = if is_folder {
			IconName::Folder
		} else {
			IconName::File
		};
		let folder = match &row.kind {
			Kind::Found { folder } if !folder.is_empty() => Some(
				div()
					.flex_1()
					.min_w(px(24.))
					.truncate()
					.text_size(px(12.))
					.text_color(quiet)
					.child(folder.clone()),
			),
			_ => None,
		};
		let name = div().min_w_0().truncate().child(row.name.clone());
		div()
			.id(index)
			.role(Role::TreeItem)
			.aria_label(row.name.clone())
			.aria_selected(is_current)
			.flex()
			.items_center()
			.gap(px(6.))
			.w_full()
			.h(px(26.))
			.pl(px(6. + 14. * row.depth as f32))
			.pr(px(8.))
			.rounded(px(6.))
			.text_color(color)
			.map(|line| match (is_current, is_at) {
				(true, _) => line.bg(theme.fill_3),
				(false, true) => line.bg(theme.fill_2),
				(false, false) => line.hover(|style| style.bg(theme.fill_1)),
			})
			.children(chevron)
			.child(icon(glyph).size(13.).color(quiet))
			.child(name)
			.children(folder)
			.children(mark.map(|mark| {
				let letter = match mark {
					Mark::New => "N",
					Mark::Changed => "M",
				};
				div().ml_auto().flex_none().text_size(px(11.)).child(letter)
			}))
			.on_click(cx.listener(move |this, _, window, cx| {
				window.focus(&this.focus, cx);
				this.press(index, window, cx);
			}))
			.into_any_element()
	}

	fn rows(
		&self,
		range: Range<usize>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Vec<AnyElement> {
		let writes = self.focus.is_focused(window)
			|| (self.field.focus_handle(cx).is_focused(window) && !self.query(cx).is_empty());
		range.map(|index| self.row(index, writes, cx)).collect()
	}

	/// What to say when there are no rows.
	fn nothing(&self, cx: &App) -> Option<&'static str> {
		match &self.files {
			None => None,
			Some(Err(error)) => Some(text::say(error, cx)),
			Some(Ok(files)) if files.tree.is_empty() => Some(text::no_files(cx)),
			Some(Ok(_)) => self.rows.is_empty().then(|| text::no_match(cx)),
		}
	}
}

/// What a key writes, if it writes something.
pub fn typed(event: &KeyDownEvent) -> Option<&str> {
	let keys = &event.keystroke;
	let held = keys.modifiers;
	let typed = keys.key_char.as_deref()?;
	let writes = !held.control && !held.platform && !typed.chars().any(char::is_control);
	(writes && !typed.trim().is_empty()).then_some(typed)
}

/// The colour of a file that is not as it was.
pub fn ink(mark: Mark, cx: &App) -> Hsla {
	match mark {
		Mark::New => cx.theme().ok_ink,
		Mark::Changed => cx.theme().warn_ink,
	}
}

fn add(tree: &Tree, folder: &str, depth: usize, open: &HashSet<String>, rows: &mut Vec<Row>) {
	for entry in tree.children(folder) {
		let is_open = entry.folder && open.contains(&entry.path);
		let path = entry.path.clone();
		rows.push(Row {
			path: entry.path,
			name: entry.name.into(),
			depth,
			kind: if entry.folder {
				Kind::Folder { is_open }
			} else {
				Kind::File
			},
		});
		if is_open {
			add(tree, &path, depth + 1, open, rows);
		}
	}
}

fn found(path: &str) -> Row {
	let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
	Row {
		path: path.to_owned(),
		name: name.to_owned().into(),
		depth: 0,
		kind: Kind::Found {
			folder: folder.to_owned().into(),
		},
	}
}

impl Render for FileTree {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme();
		let search = field_area(&self.field, cx)
			.flex_none()
			.flex()
			.items_center()
			.gap(px(8.))
			.h(px(28.))
			.mx(px(8.))
			.mt(px(8.))
			.mb(px(6.))
			.px(px(10.))
			.rounded(px(7.))
			.bg(theme.fill_1)
			.shadow(vec![
				gpui::BoxShadow::new(px(0.), px(0.), theme.line_1)
					.spread_radius(px(1.))
					.inset(),
			])
			.child(icon(IconName::Search).size(13.).color(theme.text_3))
			.child(div().flex_1().min_w_0().child(self.field.clone()));
		let files = match self.nothing(cx) {
			Some(said) => quiet(said, cx).into_any_element(),
			None => uniform_list(
				"files",
				self.rows.len(),
				cx.processor(|this, range, window, cx| this.rows(range, window, cx)),
			)
			.track_scroll(&self.scroll)
			.size_full()
			.px(px(8.))
			.pb(px(8.))
			.into_any_element(),
		};
		div()
			.size_full()
			.min_h_0()
			.flex()
			.flex_col()
			.child(search)
			.child(
				div()
					.id("tree")
					.role(Role::Tree)
					.aria_label(text::files(cx))
					.flex_1()
					.min_h_0()
					.key_context(ROWS)
					.track_focus(&self.focus)
					.on_action(cx.listener(|this, _: &PreviousRow, _, cx| this.step(false, cx)))
					.on_action(cx.listener(|this, _: &NextRow, _, cx| this.step(true, cx)))
					.on_action(cx.listener(|this, _: &FirstRow, _, cx| this.go_to(0, cx)))
					.on_action(cx.listener(|this, _: &LastRow, _, cx| {
						this.go_to(this.rows.len().saturating_sub(1), cx);
					}))
					.on_action(cx.listener(|this, _: &OpenRow, _, cx| this.enter_folder(cx)))
					.on_action(cx.listener(|this, _: &CloseRow, _, cx| this.leave_folder(cx)))
					.on_action(cx.listener(|this, _: &ChooseRow, window, cx| {
						this.choose(window, cx);
					}))
					.on_key_down(cx.listener(Self::typed))
					.child(files),
			)
	}
}
