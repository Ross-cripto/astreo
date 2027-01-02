//! Choosing a folder of the computer that has the projects, from another one.

use std::{ops::Range, path::PathBuf};

use astreo_engine::{Command, ProjectId, link::Folders};
use astreo_ui::{
	ActiveTheme, ButtonKind, Cursor, HintAlign, HintSide, IconName, TextExt, button, edge, float,
	icon, icon_button,
};
use gpui::{
	Context, Entity, FocusHandle, Focusable, KeyDownEvent, Render, Role, ScrollStrategy, Stateful,
	Task, UniformListScrollHandle, Window, div, prelude::*, px, uniform_list,
};

use crate::{
	AppState,
	text::devices::{self as text},
};

const ROW: f32 = 30.;

/// What there is to show of the folder the person is in.
enum Inside {
	Reading,
	Read(Folders),
	/// The other computer doesn't answer, or doesn't let it be read.
	Closed,
}

pub struct ChooseFolder {
	state: Entity<AppState>,
	focus: FocusHandle,
	/// The project that is there now, or none to add one.
	project: Option<ProjectId>,
	inside: Inside,
	/// Where the keyboard is.
	at: Cursor,
	scroll: UniformListScrollHandle,
	reads: Task<()>,
}

impl ChooseFolder {
	pub fn new(
		project: Option<ProjectId>,
		state: Entity<AppState>,
		cx: &mut Context<Self>,
	) -> Self {
		let mut this = Self {
			state,
			focus: cx.focus_handle(),
			project,
			inside: Inside::Reading,
			at: Cursor::default(),
			scroll: UniformListScrollHandle::new(),
			reads: Task::ready(()),
		};
		this.enter(None, cx);
		this
	}

	fn enter(&mut self, folder: Option<PathBuf>, cx: &mut Context<Self>) {
		let read = self.state.read(cx).far_folders(folder);
		self.reads = cx.spawn(async move |this, cx| {
			let inside = read.await.map_or(Inside::Closed, Inside::Read);
			this.update(cx, |this, cx| {
				// One that can't be read leaves the person where they were.
				if matches!((&this.inside, &inside), (Inside::Read(_), Inside::Closed)) {
					return;
				}
				this.inside = inside;
				this.at.go(0);
				this.scroll.scroll_to_item(0, ScrollStrategy::Top);
				cx.notify();
			})
			.ok();
		});
	}

	fn read(&self) -> Option<&Folders> {
		match &self.inside {
			Inside::Read(folders) => Some(folders),
			_ => None,
		}
	}

	fn enter_row(&mut self, row: usize, cx: &mut Context<Self>) {
		let folder = self.read().and_then(|folders| {
			let inside = folders.inside.get(row)?;
			Some(folders.at.join(&inside.name))
		});
		if folder.is_some() {
			self.enter(folder, cx);
		}
	}

	fn leave(&mut self, cx: &mut Context<Self>) {
		let over = self
			.read()
			.and_then(|folders| Some(folders.at.parent()?.to_owned()));
		if over.is_some() {
			self.enter(over, cx);
		}
	}

	fn choose(&mut self, cx: &mut Context<Self>) {
		let Some(path) = self.read().map(|folders| folders.at.clone()) else {
			return;
		};
		let command = match self.project {
			None => Command::AddProject { path },
			Some(project) => Command::PointProject { project, path },
		};
		self.state.update(cx, |state, cx| {
			state.send(command);
			state.show_layer(None, cx);
		});
	}

	fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
		// The buttons have their own keys.
		if !self.focus.is_focused(window) {
			return;
		}
		let rows = 0..self.read().map_or(0, |it| it.inside.len());
		match event.keystroke.key.as_str() {
			"up" => self.at.previous(rows),
			"down" => self.at.next(rows),
			"home" => self.at.first(rows),
			"end" => self.at.last(rows),
			"right" | "enter" => {
				if let Some(row) = self.at.at() {
					self.enter_row(row, cx);
				}
			}
			"left" | "backspace" => self.leave(cx),
			_ => return,
		}
		if let Some(row) = self.at.at() {
			self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
		}
		cx.stop_propagation();
		cx.notify();
	}

	fn row(
		&self,
		row: usize,
		focused: bool,
		cx: &mut Context<Self>,
	) -> Option<Stateful<gpui::Div>> {
		let folder = self.read()?.inside.get(row)?;
		let theme = cx.theme();
		let (over, accent) = (theme.fill_1, theme.accent);
		let shown = if folder.git {
			icon(IconName::Branch).color(theme.accent_ink)
		} else {
			icon(IconName::Folder).color(theme.text_3)
		};
		Some(
			div()
				.id(("folder", row))
				.role(Role::ListItem)
				.aria_label(folder.name.clone())
				.w_full()
				.h(px(ROW))
				.px(px(10.))
				.rounded(px(8.))
				.flex()
				.items_center()
				.gap(px(9.))
				.when(focused && Some(row) == self.at.at(), |row| {
					row.bg(over).shadow(edge(accent))
				})
				.hover(move |style| style.bg(over))
				.child(shown.size(14.))
				.child(
					div()
						.flex_1()
						.min_w_0()
						.truncate()
						.child(folder.name.clone()),
				)
				.child(icon(IconName::ChevronRight).size(11.).color(theme.text_3))
				.on_click(cx.listener(move |this, _, _, cx| this.enter_row(row, cx))),
		)
	}
}

impl Focusable for ChooseFolder {
	fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
		self.focus.clone()
	}
}

impl Render for ChooseFolder {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme();
		let name = (self.state.read(cx).there.as_ref())
			.map_or_else(String::new, |there| there.name.clone());
		let title = text::choose_folder(&name, cx);
		let height = (window.viewport_size().height - px(80.)).min(px(460.));
		let (path, can_leave) = match self.read() {
			Some(folders) => (
				folders.at.display().to_string(),
				folders.at.parent().is_some(),
			),
			None => (String::new(), false),
		};
		let count = self.read().map_or(0, |folders| folders.inside.len());
		let nothing = match &self.inside {
			Inside::Reading => None,
			Inside::Closed => Some(text::not_read(cx)),
			Inside::Read(_) => (count == 0).then(|| text::no_folders(cx)),
		};
		let is_read = self.read().is_some();
		float(cx)
			.id("choose-folder")
			.role(Role::Dialog)
			.aria_label(title.clone())
			.track_focus(&self.focus)
			.on_key_down(cx.listener(Self::key_down))
			.w(px(420.))
			.h(height)
			.rounded(px(14.))
			.flex()
			.flex_col()
			.child(
				div()
					.flex_none()
					.px(px(18.))
					.pt(px(16.))
					.type_size(15., 21.)
					.weight(600.)
					.truncate()
					.child(title),
			)
			.child(
				div()
					.flex_none()
					.flex()
					.items_center()
					.gap(px(6.))
					.px(px(12.))
					.py(px(8.))
					.child(
						icon_button("folder-over", IconName::ChevronLeft, text::folder_over(cx))
							.hint(HintSide::Below, HintAlign::Left)
							.on_click(cx.listener(|this, _, _, cx| this.leave(cx)))
							.when(!can_leave, |button| button.tab_stop(false)),
					)
					.child(
						div()
							.flex_1()
							.min_w_0()
							.overflow_hidden()
							.whitespace_nowrap()
							.text_ellipsis_start()
							.mono()
							.text_color(theme.text_2)
							.child(path),
					),
			)
			.child(
				div()
					.relative()
					.flex_1()
					.min_h_0()
					.child(
						uniform_list(
							"folders",
							count,
							cx.processor(|this, range: Range<usize>, window, cx| {
								let focused = this.focus.is_focused(window);
								range.filter_map(|row| this.row(row, focused, cx)).collect()
							}),
						)
						.track_scroll(&self.scroll)
						.size_full()
						.px(px(8.)),
					)
					.children(nothing.map(|nothing| {
						div()
							.absolute()
							.inset_0()
							.flex()
							.items_center()
							.justify_center()
							.text_color(theme.text_3)
							.child(nothing)
					})),
			)
			.child(
				div()
					.flex_none()
					.flex()
					.justify_end()
					.gap(px(8.))
					.p(px(14.))
					.child(button("not-now", text::not_now(cx)).on_click(cx.listener(
						|this, _, _, cx| {
							this.state
								.update(cx, |state, cx| state.show_layer(None, cx));
						},
					)))
					.child(
						button("choose", text::choose(cx))
							.kind(ButtonKind::Main)
							.disabled(!is_read)
							.on_click(cx.listener(|this, _, _, cx| this.choose(cx))),
					),
			)
	}
}
