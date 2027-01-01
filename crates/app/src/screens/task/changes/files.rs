//! The column with the files of the change, beside the page on the whole screen.

use astreo_ui::{
	ActiveTheme, HintAlign, IconName, TextExt, counts, hint, icon, progress_dashes, tick,
};
use gpui::{AnyElement, Context, Div, Role, SharedString, div, prelude::*, px, uniform_list};

use super::{
	ChangesView,
	tree::{Branch, branches},
};
use crate::text::{review, task as text};

impl ChangesView {
	pub fn files(&self, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let (read, total) = (self.changes.read(), self.changes.files.len());
		let (added, removed) = self
			.changes
			.files
			.iter()
			.fold((0, 0), |(added, removed), file| {
				(added + file.added, removed + file.removed)
			});
		let head = div()
			.flex_none()
			.flex()
			.items_center()
			.h(px(37.))
			.px(px(12.))
			.border_b_1()
			.border_color(theme.line_1)
			.child(
				hint("read-files", text::read_of(read, total, cx))
					.align(HintAlign::Left)
					.child(
						div()
							.flex()
							.items_center()
							.h(px(24.))
							.child(progress_dashes(read, total, 18., cx)),
					),
			)
			.child(div().ml_auto().child(counts(added, removed, cx)));
		let branches = branches(&self.changes, &self.closed_folders);
		let current = self.file_in_sight();
		let rows = uniform_list(
			"changed-files",
			branches.len(),
			cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
				range
					.map(|index| this.branch(index, &branches[index], current, cx))
					.collect::<Vec<_>>()
			}),
		);
		div()
			.flex_none()
			.w(px(272.))
			.flex()
			.flex_col()
			.border_r_1()
			.border_color(theme.line_1)
			.child(head)
			.child(
				div()
					.id("files")
					.role(Role::List)
					.aria_label(review::changed_files(cx))
					.flex_1()
					.min_h_0()
					.child(rows.size_full().py(px(6.))),
			)
	}

	fn branch(
		&self,
		index: usize,
		branch: &Branch,
		current: usize,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let theme = cx.theme();
		let row = |depth: usize, name: String, glyph: IconName, before: Div| {
			div()
				.id(("branch", index))
				.role(Role::Button)
				.tab_index(0)
				.flex()
				.items_center()
				.gap(px(6.))
				.h(px(28.))
				.pl(px(6. + 14. * depth as f32))
				.pr(px(8.))
				.rounded(px(6.))
				.focus_visible(|style| style.bg(theme.fill_1))
				.child(before.flex_none().w(px(12.)))
				.child(icon(glyph).size(13.).color(theme.text_3))
				.child(div().min_w_0().truncate().child(SharedString::from(name)))
		};
		let content = match branch {
			Branch::Folder { path, depth } => {
				let closed = self.closed_folders.contains(path);
				let chevron = if closed {
					IconName::ChevronRight
				} else {
					IconName::ChevronDown
				};
				let name = path.rsplit('/').next().unwrap_or(path).to_owned();
				let before = div().child(icon(chevron).size(12.).color(theme.text_3));
				let path = path.clone();
				row(*depth, name, IconName::Folder, before)
					.aria_expanded(!closed)
					.hover(|style| style.bg(theme.fill_1))
					.on_click(cx.listener(move |this, _, _, cx| {
						if !this.closed_folders.remove(&path) {
							this.closed_folders.insert(path.clone());
						}
						cx.notify();
					}))
			}
			Branch::File { file: index, depth } => {
				let (index, file) = (*index, &self.changes.files[*index]);
				let selected = index == current;
				let comments = self.comments_on(&file.path);
				let tail = div()
					.ml_auto()
					.flex_none()
					.flex()
					.items_center()
					.gap(px(9.))
					.when(comments > 0, |tail| {
						tail.child(
							div()
								.id(("comments", index))
								.aria_label(review::comments(comments, cx))
								.flex()
								.items_center()
								.gap(px(3.))
								.text_size(px(12.))
								.text_color(theme.text_2)
								.child(icon(IconName::Comment).size(12.))
								.child(comments.to_string()),
						)
					})
					.when(!file.read, |tail| {
						tail.child(counts(file.added, file.removed, cx))
					})
					.child(
						div()
							.id(("read", index))
							.role(Role::CheckBox)
							.aria_label(text::mark_read(cx))
							.child(tick(file.read, 15., cx))
							.on_click(cx.listener(move |this, _, _, cx| {
								cx.stop_propagation();
								this.toggle_read(index, cx);
							})),
					);
				row(
					*depth,
					file.split_path().1.to_owned(),
					IconName::File,
					div(),
				)
				.aria_label(file.path.clone())
				.when(file.read, |row| row.text_color(theme.text_3))
				.when(selected, |row| row.bg(theme.fill_3))
				.when(!selected, |row| row.hover(|style| style.bg(theme.fill_1)))
				.child(tail)
				.on_click(cx.listener(move |this, _, _, cx| this.go_to(index, cx)))
			}
		};
		div()
			.px(px(8.))
			.type_size(13., 16.)
			.child(content)
			.into_any_element()
	}

	/// The notes on a file and the open question about it.
	fn comments_on(&self, path: &str) -> usize {
		let notes = self.review.notes.iter();
		let about = self
			.question
			.as_ref()
			.and_then(|question| question.about.as_ref());
		notes.filter(|note| note.path == path).count()
			+ usize::from(about.is_some_and(|about| about.path == path))
	}
}
