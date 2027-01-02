//! The code of a project and its history, only to read.

mod commit;
mod diff;
mod file;
mod history;
mod picture;
mod starts;
#[cfg(all(test, feature = "sample"))]
mod tests;
mod tree;

use std::sync::Arc;

use astreo_engine::{
	Command, ProjectId,
	browse::{CodeCommand, CodeFiles, CodeOf},
};
use astreo_ui::{
	ActiveTheme, HintAlign, HintSide, IconButton, IconName, TextExt, icon, icon_button, menu,
	menu_item, pane,
};
use gpui::{
	AnyElement, App, Context, Div, Entity, FocusHandle, Focusable, MouseButton, Render, Role,
	ScrollHandle, SharedString, Subscription, Window, div, prelude::*, px,
};

pub use self::{
	commit::CommitView,
	file::{FileView, FileViewEvent},
	tree::{FileTree, TreeEvent},
};
use self::{
	history::{HistoryEvent, HistoryList},
	tree::ink,
};
use super::project_bar;
use crate::{
	AppState, Changed, Screen,
	actions::{CloseFile, FILES},
	chrome::panes,
	state::ProjectPage,
	text::{self, code as words},
};

/// How many files stay open. The one not read for longest closes by itself.
const MOST_OPEN: usize = 10;
/// As many branches as a list is good for.
const MOST_BRANCHES: usize = 100;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Side {
	#[default]
	Files,
	History,
}

struct Open {
	view: Entity<FileView>,
	/// The app opened it, so as not to start with nothing in sight.
	by_itself: bool,
	/// The larger, the later it was read.
	read: u64,
	_subscription: Subscription,
}

pub struct CodeScreen {
	project: ProjectId,
	state: Entity<AppState>,
	/// The branch the person chose, or none for the one the folder is in.
	branch: Option<String>,
	side: Side,
	tree: Entity<FileTree>,
	history: Entity<HistoryList>,
	commit: Entity<CommitView>,
	open: Vec<Open>,
	active: usize,
	reads: u64,
	/// Whether a first file was looked for.
	has_started: bool,
	tabs: ScrollHandle,
	/// How many buttons are beside the tabs: with more of them, the tabs have less room.
	modes: usize,
	left: FocusHandle,
	_subscriptions: Vec<Subscription>,
}

impl Focusable for CodeScreen {
	fn focus_handle(&self, cx: &App) -> FocusHandle {
		match self.side {
			Side::Files => self.tree.focus_handle(cx),
			Side::History => self.history.focus_handle(cx),
		}
	}
}

impl CodeScreen {
	pub fn new(
		project: ProjectId,
		state: Entity<AppState>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let of = CodeOf::Project(project);
		let here = Screen::Project(project, ProjectPage::Code);
		let tree = cx.new(|cx| FileTree::new(of, state.clone(), window, cx));
		let history = cx.new(|cx| HistoryList::new(of, state.clone(), cx));
		let commit = cx.new(|cx| CommitView::new(of, state.clone(), window, cx));
		let left = cx.focus_handle();
		let subscriptions = vec![
			cx.subscribe_in(
				&state,
				window,
				move |this, state, event, window, cx| match event {
					Changed::Code(changed) if *changed == of => this.start(window, cx),
					Changed::World => cx.notify(),
					Changed::Reach => this.open_found(window, cx),
					Changed::Screen if state.read(cx).screen == here => this.refresh(cx),
					_ => {}
				},
			),
			cx.subscribe_in(&tree, window, |this, _, event, window, cx| {
				let TreeEvent::Open(path) = event;
				this.open(path.clone(), window, cx);
			}),
			cx.subscribe(&history, |this, _, event, cx| {
				let HistoryEvent::Chosen(signed) = event;
				this.commit
					.update(cx, |view, cx| view.show(&signed.commit.id, cx));
			}),
			// What is in the folder changes while the person is in another app.
			cx.observe_window_activation(window, move |this, window, cx| {
				if window.is_window_active() && this.state.read(cx).screen == here {
					this.refresh(cx);
				}
			}),
			cx.on_focus_in(&left, window, |_, _, cx| cx.notify()),
			cx.on_focus_out(&left, window, |_, _, _, cx| cx.notify()),
			cx.on_release(move |this, cx| {
				this.state.update(cx, |state, _| state.close_code(of));
			}),
		];
		let mut this = Self {
			project,
			state,
			branch: None,
			side: Side::default(),
			tree,
			history,
			commit,
			open: Vec::new(),
			active: 0,
			reads: 0,
			has_started: false,
			tabs: ScrollHandle::new(),
			modes: 0,
			left,
			_subscriptions: subscriptions,
		};
		this.refresh(cx);
		this.open_found(window, cx);
		this
	}

	/// Opens the file that was chosen in the search.
	fn open_found(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let project = self.project;
		let found = self
			.state
			.update(cx, |state, _| state.reach.take_file(project));
		if let Some(path) = found {
			// It was found in the folder, not in the branch that was being read.
			if self.branch.take().is_some() {
				self.refresh(cx);
			}
			self.show_side(Side::Files, window, cx);
			self.open(path, window, cx);
		}
	}

	fn of(&self) -> CodeOf {
		CodeOf::Project(self.project)
	}

	/// Reads again what is in sight, which can be other by now.
	fn refresh(&self, cx: &mut Context<Self>) {
		let state = self.state.read(cx);
		let branch = self.branch.clone();
		state.send(Command::Code(self.of(), CodeCommand::Open { branch }));
		match self.side {
			Side::History => state.send(Command::Code(self.of(), CodeCommand::History)),
			Side::Files => {
				if let Some(open) = self.open.get(self.active) {
					open.view.read(cx).refresh(cx);
				}
			}
		}
	}

	fn files(&self, cx: &App) -> Option<Arc<CodeFiles>> {
		self.state.read(cx).code(self.of())?.read_files().cloned()
	}

	/// Shows a first file: one that someone is changing, or else what the project says of itself.
	fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		cx.notify();
		if self.has_started {
			return;
		}
		let Some(files) = self.files(cx) else {
			return;
		};
		let changed = files.marks.keys().next().cloned();
		let first = changed.or_else(|| {
			let names = files.tree.files().filter(|path| !path.contains('/'));
			let mut about = names.filter(|name| name.to_lowercase().starts_with("readme"));
			about.next().map(str::to_owned)
		});
		self.has_started = true;
		if let Some(path) = first
			&& self.open.is_empty()
		{
			self.open(path, window, cx);
			self.open[0].by_itself = true;
		}
	}

	/// Opens a file in its tab, or goes to the one it has.
	pub fn open(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
		self.has_started = true;
		let known = self
			.open
			.iter()
			.position(|open| open.view.read(cx).path() == path);
		if let Some(at) = known {
			self.open[at].by_itself = false;
			return self.go_to(at, cx);
		}
		self.open.retain(|open| !open.by_itself);
		if self.open.len() >= MOST_OPEN {
			let oldest = (0..self.open.len()).min_by_key(|at| self.open[*at].read);
			self.open.remove(oldest.unwrap_or(0));
		}
		let (of, state) = (self.of(), self.state.clone());
		let view = cx.new(|cx| FileView::new(of, path, state, window, cx));
		let subscription = cx.subscribe_in(&view, window, |this, _, event, window, cx| {
			let FileViewEvent::OpenCommit(commit) = event;
			this.show_side(Side::History, window, cx);
			this.history.update(cx, |list, cx| list.show(commit, cx));
			this.commit.update(cx, |view, cx| view.show(commit, cx));
		});
		cx.observe(&view, |this, view, cx| {
			let modes = view.read(cx).modes(cx).len();
			if this.file() == Some(&view) && this.modes != modes {
				this.modes = modes;
				this.tabs.scroll_to_item(this.active);
			}
			cx.notify();
		})
		.detach();
		self.open.push(Open {
			view,
			by_itself: false,
			read: 0,
			_subscription: subscription,
		});
		self.go_to(self.open.len() - 1, cx);
	}

	fn go_to(&mut self, at: usize, cx: &mut Context<Self>) {
		self.active = at;
		self.reads += 1;
		self.open[at].read = self.reads;
		let view = self.open[at].view.read(cx);
		view.refresh(cx);
		let path = view.path().to_owned();
		self.modes = view.modes(cx).len();
		self.tree.update(cx, |tree, cx| tree.show(Some(path), cx));
		self.tabs.scroll_to_item(at);
		cx.notify();
	}

	fn close(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
		let had_focus = !self.left.contains_focused(window, cx);
		self.open.remove(at);
		if had_focus {
			window.focus(&self.focus_handle(cx), cx);
		}
		if self.open.is_empty() {
			self.active = 0;
			self.tree.update(cx, |tree, cx| tree.show(None, cx));
			return cx.notify();
		}
		if at < self.active || self.active == self.open.len() {
			self.active -= 1;
		}
		self.go_to(self.active, cx);
	}

	fn close_active(&mut self, _: &CloseFile, window: &mut Window, cx: &mut Context<Self>) {
		if self.side == Side::Files && !self.open.is_empty() {
			self.close(self.active, window, cx);
		}
	}

	/// The file in sight.
	pub fn file(&self) -> Option<&Entity<FileView>> {
		Some(&self.open.get(self.active)?.view)
	}

	#[cfg(feature = "sample")]
	pub fn show_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		self.show_side(Side::History, window, cx);
	}

	/// The commit in sight.
	#[cfg(feature = "sample")]
	pub fn commit(&self) -> &Entity<CommitView> {
		&self.commit
	}

	fn show_side(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
		if self.side == side {
			return;
		}
		self.side = side;
		self.refresh(cx);
		window.focus(&self.focus_handle(cx), cx);
		cx.notify();
	}

	fn choose_branch(&mut self, branch: String, cx: &mut Context<Self>) {
		self.branch = Some(branch);
		self.refresh(cx);
	}
}

impl CodeScreen {
	/// Which branch is in sight, to see another one. A folder without git has none.
	fn branch(&self, files: &CodeFiles, cx: &mut Context<Self>) -> AnyElement {
		let theme = cx.theme();
		let quiet = theme.text_3;
		let name = match &files.branch {
			Some(branch) => branch.clone(),
			None => words::no_branch(cx).to_owned(),
		};
		let trigger = div()
			.flex()
			.items_center()
			.gap(px(8.))
			.min_w_0()
			.child(icon(IconName::Branch).size(14.).color(quiet))
			.child(div().min_w_0().truncate().child(name))
			.child(icon(IconName::ChevronDown).size(12.).color(quiet));
		let this = cx.entity();
		let branches = files.branches.iter().take(MOST_BRANCHES).map(|branch| {
			let (this, to) = (this.clone(), branch.clone());
			menu_item(branch.clone(), move |_, cx| {
				this.update(cx, |this, cx| this.choose_branch(to.clone(), cx));
			})
			.chosen(files.branch.as_ref() == Some(branch))
		});
		menu("branch", words::branch(cx), trigger)
			.by_keyboard()
			.items(branches)
			.into_any_element()
	}

	fn left(&self, window: &Window, cx: &mut Context<Self>) -> Div {
		let files = self.files(cx);
		let has_git = files.as_ref().is_some_and(|files| files.git);
		let name = match &files {
			Some(files) if has_git => Some(self.branch(files, cx)),
			Some(_) => Some(div().truncate().child(words::files(cx)).into_any_element()),
			None => None,
		};
		let side = |side: Side| {
			let (glyph, name) = match side {
				Side::Files => (IconName::Folder, words::files(cx)),
				Side::History => (IconName::Clock, words::history(cx)),
			};
			icon_button(("code-side", side as usize), glyph, name)
				.size(26., 14.)
				.radius(6.)
				.selected(self.side == side)
				.hint(HintSide::Below, HintAlign::Right)
				.on_click(cx.listener(move |this, _, window, cx| {
					this.show_side(side, window, cx);
				}))
		};
		let sides = has_git.then(|| {
			div()
				.flex_none()
				.flex()
				.gap(px(2.))
				.mr(px(-2.))
				.child(side(Side::Files))
				.child(side(Side::History))
		});
		let bar = bar(cx)
			.gap(px(8.))
			.pl(px(12.))
			.pr(px(8.))
			.child(div().flex_1().min_w_0().flex().children(name))
			.children(sides);
		let (width, list) = match self.side {
			Side::Files => (236., self.tree.clone().into_any_element()),
			Side::History => (344., self.history.clone().into_any_element()),
		};
		pane(self.left.contains_focused(window, cx), cx)
			.track_focus(&self.left)
			.flex_none()
			.w(px(width))
			.child(bar)
			.child(div().flex_1().min_h_0().child(list))
	}

	fn tab(&self, at: usize, cx: &mut Context<Self>) -> AnyElement {
		let theme = cx.theme();
		let is_active = at == self.active;
		let path = self.open[at].view.read(cx).path().to_owned();
		let files = self.files(cx);
		let mark = files.as_ref().and_then(|files| files.marks.get(&path));
		let color = mark.map_or(theme.text_3, |mark| ink(*mark, cx));
		let (folder, name) = path.rsplit_once('/').unwrap_or(("", &path));
		// Two files with the same name are told apart by the folder they are in.
		let same = self.open.iter().filter(|open| {
			let path = open.view.read(cx).path();
			path.rsplit('/').next() == Some(name)
		});
		let folder = (same.count() > 1).then(|| {
			let folder = folder.rsplit('/').next().unwrap_or_default();
			div().text_color(theme.text_3).child(folder.to_owned())
		});
		let close = is_active.then(|| {
			let ink = theme.text_1;
			div()
				.id("close")
				.role(Role::Button)
				.aria_label(words::close_file(name, cx))
				.tab_index(0)
				.flex()
				.rounded(px(3.))
				.text_color(theme.text_3)
				.hover(move |style| style.text_color(ink))
				.focus_visible(move |style| style.text_color(ink))
				.child(icon(IconName::Close).size(12.))
				.on_click(cx.listener(move |this, _, window, cx| {
					cx.stop_propagation();
					this.close(at, window, cx);
				}))
		});
		div()
			.id(("open-file", at))
			.role(Role::Tab)
			.aria_label(SharedString::from(path.clone()))
			.aria_selected(is_active)
			.tab_index(0)
			.flex_none()
			.flex()
			.items_center()
			.gap(px(7.))
			.h(px(26.))
			.pl(px(9.))
			.pr(px(if is_active { 5. } else { 10. }))
			.rounded(px(6.))
			.whitespace_nowrap()
			.map(|tab| {
				if is_active {
					tab.bg(theme.fill_3).text_color(theme.text_1)
				} else {
					let over = theme.fill_1;
					tab.text_color(theme.text_2)
						.hover(move |style| style.bg(over))
						.focus_visible(move |style| style.bg(over))
				}
			})
			.child(icon(IconName::File).size(13.).color(color))
			.child(div().max_w(px(240.)).truncate().child(name.to_owned()))
			.children(folder)
			.children(close)
			.on_click(cx.listener(move |this, _, _, cx| this.go_to(at, cx)))
			.on_mouse_down(
				MouseButton::Middle,
				cx.listener(move |this, _, window, cx| this.close(at, window, cx)),
			)
			.into_any_element()
	}

	fn right(&self, window: &Window, cx: &mut Context<Self>) -> Div {
		let pane = pane(!self.left.contains_focused(window, cx), cx).flex_1();
		if self.side == Side::History {
			return pane.child(
				div()
					.id("commit")
					.role(Role::Group)
					.aria_label(words::the_commit(cx))
					.size_full()
					.child(self.commit.clone()),
			);
		}
		let Some(file) = self.file() else {
			return pane;
		};
		let tabs: Vec<_> = (0..self.open.len()).map(|at| self.tab(at, cx)).collect();
		let bar = bar(cx)
			.gap(px(2.))
			.px(px(6.))
			.child(
				div()
					.id("open-files")
					.role(Role::TabList)
					.flex_1()
					.min_w_0()
					.flex()
					.gap(px(2.))
					.overflow_x_scroll()
					.track_scroll(&self.tabs)
					.children(tabs),
			)
			.child(
				div()
					.flex_none()
					.flex()
					.gap(px(2.))
					.children(FileView::tools(file, cx)),
			);
		pane.child(bar).child(
			div()
				.id("file")
				.role(Role::Group)
				.aria_label(words::the_file(cx))
				.flex_1()
				.min_h_0()
				.child(file.clone()),
		)
	}
}

/// What is at the top of each pane.
pub fn bar(cx: &App) -> Div {
	div()
		.flex_none()
		.flex()
		.items_center()
		.h(px(37.))
		.border_b_1()
		.border_color(cx.theme().line_1)
}

/// A few words in the middle, where there is nothing else to show.
pub fn quiet(said: impl Into<SharedString>, cx: &App) -> Div {
	div()
		.size_full()
		.flex()
		.items_center()
		.justify_center()
		.p(px(16.))
		.type_size(13., 18.)
		.text_center()
		.text_color(cx.theme().text_3)
		.child(div().min_w_0().child(said.into()))
}

/// The round button that sends what is written in a box.
fn send_button(id: &'static str, cx: &App) -> IconButton {
	icon_button(id, IconName::Enter, text::task::send(cx))
		.size(30., 14.)
		.radius(15.)
		.hint(HintSide::Above, HintAlign::Right)
}

impl Render for CodeScreen {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let (left, right) = (self.left(window, cx), self.right(window, cx));
		div()
			.key_context(FILES)
			.on_action(cx.listener(Self::close_active))
			.size_full()
			.flex()
			.flex_col()
			.child(project_bar(
				&self.state,
				self.project,
				ProjectPage::Code,
				cx,
			))
			.child(panes().child(left).child(right))
	}
}
