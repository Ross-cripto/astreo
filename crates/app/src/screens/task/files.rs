//! The files of a task's copy, only to read: the tree, or the one the person opened.

use astreo_engine::{
	Command, TaskId,
	browse::{CodeCommand, CodeOf},
};
use astreo_ui::{ActiveTheme, HintAlign, HintSide, IconName, icon_button};
use gpui::{
	App, Context, Entity, FocusHandle, Focusable, Render, Subscription, Window, div, prelude::*, px,
};

use crate::{
	AppState, Changed,
	actions::{CloseFile, FILES},
	screens::project::code::{FileTree, FileView, TreeEvent, bar},
	text::code as text,
};

pub struct TaskFiles {
	of: CodeOf,
	state: Entity<AppState>,
	tree: Entity<FileTree>,
	file: Option<Entity<FileView>>,
	/// Whether the panel shows it.
	in_sight: bool,
	_subscriptions: [Subscription; 3],
}

impl Focusable for TaskFiles {
	fn focus_handle(&self, cx: &App) -> FocusHandle {
		match &self.file {
			Some(file) => file.focus_handle(cx),
			None => self.tree.focus_handle(cx),
		}
	}
}

impl TaskFiles {
	pub fn new(
		task: TaskId,
		state: Entity<AppState>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let of = CodeOf::Task(task);
		let tree = cx.new(|cx| FileTree::new(of, state.clone(), window, cx));
		let subscriptions = [
			cx.subscribe(&state, move |this, _, event, cx| match event {
				Changed::Changes(id) if *id == task && this.in_sight => this.refresh(cx),
				_ => {}
			}),
			cx.subscribe_in(&tree, window, |this, _, event, window, cx| {
				let TreeEvent::Open(path) = event;
				this.open(path.clone(), window, cx);
			}),
			cx.on_release(move |this, cx| {
				this.state.update(cx, |state, _| state.close_code(of));
			}),
		];
		Self {
			of,
			state,
			tree,
			file: None,
			in_sight: false,
			_subscriptions: subscriptions,
		}
	}

	pub fn set_in_sight(&mut self, in_sight: bool, cx: &mut Context<Self>) {
		if in_sight && !self.in_sight {
			self.refresh(cx);
		}
		self.in_sight = in_sight;
	}

	/// Reads it again: the agent may be writing in it.
	fn refresh(&self, cx: &App) {
		let open = CodeCommand::Open { branch: None };
		self.state.read(cx).send(Command::Code(self.of, open));
		if let Some(file) = &self.file {
			file.read(cx).refresh(cx);
		}
	}

	pub fn open(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
		let (of, state) = (self.of, self.state.clone());
		self.tree
			.update(cx, |tree, cx| tree.show(Some(path.clone()), cx));
		let file = cx.new(|cx| FileView::new(of, path, state, window, cx));
		// Its tools are in the bar here.
		cx.observe(&file, |_, _, cx| cx.notify()).detach();
		window.focus(&file.focus_handle(cx), cx);
		self.file = Some(file);
		cx.notify();
	}

	#[cfg(all(test, feature = "sample"))]
	pub fn file(&self) -> Option<Entity<FileView>> {
		self.file.clone()
	}

	/// Opens it with one of its lines in sight.
	pub fn open_at(
		&mut self,
		path: String,
		line: u32,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		self.open(path, window, cx);
		if let Some(file) = &self.file {
			file.update(cx, |file, cx| file.go_to(line, cx));
		}
	}

	fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		if self.file.take().is_some() {
			window.focus(&self.focus_handle(cx), cx);
			cx.notify();
		}
	}
}

impl Render for TaskFiles {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let all = div()
			.key_context(FILES)
			.on_action(cx.listener(|this, _: &CloseFile, window, cx| this.close(window, cx)))
			.size_full()
			.flex()
			.flex_col();
		let Some(file) = self.file.clone() else {
			return all.child(self.tree.clone());
		};
		let path = file.read(cx).path().to_owned();
		let (folder, name) = path.rsplit_once('/').unwrap_or(("", &path));
		let folder = if folder.is_empty() {
			String::new()
		} else {
			format!("{folder}/")
		};
		let back = icon_button("back", IconName::ChevronLeft, text::back(cx))
			.size(26., 14.)
			.radius(6.)
			.hint(HintSide::Below, HintAlign::Left)
			.on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
		let bar = bar(cx)
			.gap(px(6.))
			.px(px(6.))
			.child(back)
			.child(
				div()
					.flex_1()
					.min_w_0()
					.text_color(cx.theme().text_1)
					.child(astreo_ui::file_path(&folder, name, cx)),
			)
			.child(
				div()
					.flex_none()
					.flex()
					.gap(px(2.))
					.children(FileView::tools(&file, cx)),
			);
		all.child(bar).child(div().flex_1().min_h_0().child(file))
	}
}
