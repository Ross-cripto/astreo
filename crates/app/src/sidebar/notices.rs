//! What the sidebar says over its foot.

use std::time::SystemTime;

use astreo_ui::{
	ActiveTheme, ButtonKind, HintAlign, HintSide, IconName, TextExt, button, dot, icon, icon_button,
};
use gpui::{App, Context, Div, Entity, Role, Stateful, div, prelude::*, px};

use super::Sidebar;
use crate::{
	AppState,
	text::{app, common, failure, sidebar as text},
	updates,
};

impl Sidebar {
	/// The last thing taken out of the list, while it can come back.
	pub(super) fn undo_notice(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
		let theme = cx.theme();
		let state = self.state.read(cx);
		let (name, what) = match (&state.closed, &state.removed) {
			(Some(task), _) => (task.title.clone(), text::closed(cx)),
			(_, Some(project)) => (project.name.clone(), text::removed(cx)),
			_ => return None,
		};
		Some(
			notice("closed", Role::Status)
				.bg(theme.fill_2)
				.child(icon(IconName::Check).color(theme.ok_ink))
				.child(
					div()
						.flex_1()
						.min_w_0()
						.child(div().truncate().child(name))
						.child(
							div()
								.mt(px(1.))
								.text_size(px(12.))
								.text_color(theme.text_3)
								.child(what),
						),
				)
				.child(
					button("undo-close", text::undo(cx))
						.kind(ButtonKind::Bare)
						.height(24.)
						.on_click(cx.listener(|this, _, window, cx| {
							this.state.update(cx, |state, cx| state.undo_close(cx));
							// The button goes away with the notice.
							this.focus.focus(window, cx);
						})),
				),
		)
	}

	/// A newer version is in place. It is there until Astreo starts again.
	pub(super) fn release_notice(
		&self,
		cx: &mut Context<Self>,
	) -> Option<impl IntoElement + use<>> {
		let theme = cx.theme();
		let version = self.state.read(cx).release.clone()?;
		Some(
			notice("release", Role::Status)
				.bg(theme.fill_2)
				.child(dot(theme.accent, 7.).mx(px(4.)))
				.child(
					div()
						.flex_1()
						.min_w_0()
						.child(div().truncate().child(app::ready(&version, cx)))
						.child(
							div()
								.mt(px(1.))
								.truncate()
								.text_size(px(12.))
								.text_color(theme.text_3)
								.child(app::ready_when(cx)),
						),
				)
				.child(
					button("restart", app::restart(cx))
						.kind(ButtonKind::Bare)
						.height(24.)
						.on_click(|_, _, cx| updates::restart(cx)),
				),
		)
	}

	/// What did not work, at the bottom of either column.
	pub fn failed_notice(state: &Entity<AppState>, cx: &App) -> Option<impl IntoElement + use<>> {
		let theme = cx.theme();
		let (what, detail) = failure::say(state.read(cx).failure.as_ref()?, cx);
		let state = state.clone();
		Some(
			notice("failed", Role::Alert)
				.bg(theme.warn_soft)
				.child(icon(IconName::Warning).color(theme.warn_ink))
				.child(
					div()
						.flex_1()
						.min_w_0()
						.child(what)
						.children(detail.map(|detail| {
							div()
								.mt(px(1.))
								.text_size(px(12.))
								.text_color(theme.text_2)
								.child(detail)
						})),
				)
				.child(
					icon_button("forget-failure", IconName::Close, failure::close(cx))
						.size(24., 12.)
						.hint(HintSide::Above, HintAlign::Right)
						.on_click(move |_, _, cx| {
							state.update(cx, |state, cx| state.forget_failure(cx));
						}),
				),
		)
	}

	/// The computer where the work is done does not answer.
	pub(super) fn silent_notice(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
		let theme = cx.theme();
		let since: SystemTime = self.drawn.silent_since?;
		let passed = common::ago(since, self.state.read(cx).now, cx);
		Some(
			notice("silent", Role::Alert)
				.pl(px(8.))
				.bg(theme.warn_soft)
				.child(icon(IconName::Warning).color(theme.warn))
				.child(
					div()
						.flex_1()
						.min_w_0()
						.child(text::computer_silent(cx))
						.child(
							div()
								.mt(px(1.))
								.text_size(px(12.))
								.text_color(theme.text_2)
								.child(text::for_a_while(&passed, cx)),
						),
				)
				.child(
					div()
						.flex()
						.items_center()
						.h(px(24.))
						.px(px(10.))
						.rounded(px(7.))
						.bg(theme.fill_2)
						.weight(500.)
						.child(text::try_computer(cx)),
				),
		)
	}
}

fn notice(id: &'static str, role: Role) -> Stateful<Div> {
	div()
		.id(id)
		.role(role)
		.flex_none()
		.flex()
		.items_center()
		.gap(px(9.))
		.mt(px(6.))
		.mb(px(2.))
		.py(px(8.))
		.pl(px(9.))
		.pr(px(4.))
		.rounded(px(8.))
}
