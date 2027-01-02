//! What the sidebar says over its foot.

use astreo_engine::{
	AgentRequest, Command,
	link::{Connection, LinkCommand, There},
};
use astreo_ui::{
	ActiveTheme, ButtonKind, HintAlign, HintSide, IconName, TextExt, button, dot, edge, icon,
	icon_button,
};
use gpui::{App, Context, Div, Entity, Role, Stateful, Window, div, prelude::*, px};

use super::Sidebar;
use crate::{
	AppState, change_engine,
	text::{agents, common, devices, failure, sidebar as text},
	updates,
};

impl Sidebar {
	/// The last thing taken out of the list, while it can come back.
	pub(super) fn undo_notice(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
		let state = self.state.read(cx);
		let (name, what) = match (&state.closed, &state.world.removed) {
			(Some(task), _) => (task.title.clone(), text::closed(cx)),
			(_, Some(project)) => (project.name.clone(), text::removed(cx)),
			_ => return None,
		};
		let undo = button("undo-close", text::undo(cx))
			.kind(ButtonKind::Bare)
			.height(24.)
			.on_click(cx.listener(|this, _, window, cx| {
				this.state.update(cx, |state, cx| state.undo_close(cx));
				// The button goes away with the notice.
				this.focus.focus(window, cx);
			}));
		Some(gone(name, what, cx).child(undo))
	}

	/// The last agent that the person stopped using, while it can come back.
	pub fn agent_notice(state: &Entity<AppState>, cx: &App) -> Option<impl IntoElement + use<>> {
		let agent = state.read(cx).agents.removed.as_ref()?;
		let name = agents::name_of(agent, cx);
		let state = state.clone();
		let undo = button("undo-agent", text::undo(cx))
			.kind(ButtonKind::Bare)
			.height(24.)
			.on_click(move |_, _, cx| {
				let undo = Command::Agents(AgentRequest::UndoRemove);
				state.read(cx).send(undo);
			});
		Some(gone(name, text::out_of_use(cx), cx).child(undo))
	}

	/// A newer version. Once it is in place, it is there until Astreo starts again.
	pub(super) fn release_notice(
		&self,
		cx: &mut Context<Self>,
	) -> Option<impl IntoElement + use<>> {
		let theme = cx.theme();
		let said = updates::said(self.state.read(cx), cx)?;
		let state = self.state.clone();
		Some(
			notice("release", Role::Status)
				.bg(theme.fill_2)
				.child(dot(theme.accent, 7.).mx(px(4.)))
				.child(
					div()
						.flex_1()
						.min_w_0()
						.child(div().truncate().child(said.name))
						.child(
							div()
								.mt(px(1.))
								.truncate()
								.small()
								.text_color(theme.text_3)
								.child(said.how),
						),
				)
				.children(said.press.map(|(label, press)| {
					button("restart", label)
						.kind(ButtonKind::Bare)
						.height(24.)
						.on_click(move |_, window, cx| press.act(&state, window, cx))
				})),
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
								.small()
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

	/// The computer where the work is done does not answer, or can't be used.
	pub fn silent_notice(state: &Entity<AppState>, cx: &App) -> Option<impl IntoElement + use<>> {
		let theme = cx.theme();
		let (there, since) = state.read(cx).silence()?;
		let (what, act) = why_silent(there, cx);
		let now = state.read(cx).now;
		let lasts = now.duration_since(since).unwrap_or_default().as_secs();
		// The first minute there is nothing to count.
		let lasts = (lasts >= 60).then(|| text::for_a_while(&common::lasted(lasts, cx), cx));
		let act = match act {
			Act::Try => Some((text::try_computer(cx), act)),
			Act::UseOwn => Some((devices::use_own(cx), act)),
			Act::None => None,
		};
		Some(
			notice("silent", Role::Alert)
				.pl(px(8.))
				.bg(theme.warn_soft)
				.child(icon(IconName::Warning).color(theme.warn))
				.child(
					div()
						.flex_1()
						.min_w_0()
						.child(what)
						.children(lasts.map(|lasts| {
							div()
								.mt(px(1.))
								.small()
								.text_color(theme.text_2)
								.child(lasts)
						})),
				)
				.children(act.map(|(label, act)| {
					let state = state.clone();
					let (over, accent) = (theme.fill_3, theme.accent);
					div()
						.id("silent-act")
						.role(Role::Button)
						.aria_label(label)
						.tab_index(0)
						.flex_none()
						.flex()
						.items_center()
						.h(px(24.))
						.px(px(10.))
						.rounded(px(7.))
						.bg(theme.fill_2)
						.hover(move |style| style.bg(over))
						.focus_visible(move |style| style.shadow(edge(accent)))
						.weight(500.)
						.child(label)
						.on_click(move |_, window, cx| match act {
							Act::UseOwn => use_own(&state, window, cx),
							// Anything that is asked makes it try at once.
							_ => state.read(cx).send(Command::LookAtComputer),
						})
				})),
		)
	}
}

/// What the person can do while the other computer is not there.
#[derive(Clone, Copy)]
enum Act {
	Try,
	/// Going back to the projects of this one.
	UseOwn,
	None,
}

/// Why it can't be worked with.
pub fn silence(there: &There, cx: &App) -> String {
	why_silent(there, cx).0
}

fn why_silent(there: &There, cx: &App) -> (String, Act) {
	let name = there.name.as_str();
	match there.connection {
		Connection::On | Connection::Away => (devices::silent(name, cx), Act::Try),
		Connection::NotLetIn => (devices::not_let_in(name, cx), Act::UseOwn),
		Connection::TakenOut => (devices::taken_out(name, cx), Act::UseOwn),
		Connection::UpdateThis => (devices::update_this(name, cx), Act::None),
		Connection::UpdateThat => (devices::update_that(name, cx), Act::None),
	}
}

/// Goes back to the projects of this computer. The other one is told, if it can be.
pub fn use_own(state: &Entity<AppState>, window: &mut Window, cx: &mut App) {
	state.read(cx).send(Command::Link(LinkCommand::Leave));
	change_engine(state, None, window, cx);
}

/// What was just taken out of a list. Who calls it adds how it comes back.
fn gone(name: String, what: &'static str, cx: &App) -> Stateful<Div> {
	let theme = cx.theme();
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
						.small()
						.text_color(theme.text_3)
						.child(what),
				),
		)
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
