//! Who writes the code: the agents of this computer, and signing in to them.

use std::{rc::Rc, time::Duration};

use astreo_engine::{Agent, Command, OwnAgents, Writer, WriterState};
use astreo_ui::{
	ActiveTheme, ButtonKind, HintAlign, HintSide, IconName, button, edge, hint, icon, piece,
};
use gpui::{AnyElement, App, ClipboardItem, Context, Div, Role, Window, div, prelude::*, px};

use super::{
	WelcomeScreen,
	steps::{self, Order, Place, arrives, order, row, rows, spinner, step, step_button},
};
use crate::{look::mark, text::welcome as text};

/// The makers' own way to put each one in a computer, and to bring it up to date.
const INSTALL_CLAUDE: &str = "curl -fsSL https://claude.ai/install.sh | bash";
const UPDATE_CLAUDE: &str = "claude update";
const UPDATE_CODEX: &str = "codex update";

/// How long the button to copy says that it did.
const COPIED_LASTS: Duration = Duration::from_millis(1600);

/// What the person sees of an agent: what it is called, and its folder.
pub fn named(agent: Agent) -> (&'static str, &'static str) {
	match agent {
		Agent::Claude => ("Claude Code", "~/.claude"),
		Agent::Codex => ("Codex", "~/.codex"),
		Agent::Cursor => ("Cursor", "~/.cursor"),
	}
}

pub fn is_ready(writer: &Writer) -> bool {
	matches!(writer.state, WriterState::Ready { .. })
}

/// Whether there are specialists to bring of it.
pub fn has_own(writer: &Writer) -> bool {
	writer.own_agents != OwnAgents::None && writer.state != WriterState::Missing
}

/// Someone who has never used Claude Code still has to know that it is what they need. Of the
/// others only what is installed is shown.
fn is_shown(writer: &Writer) -> bool {
	writer.agent == Agent::Claude || writer.state != WriterState::Missing
}

impl WelcomeScreen {
	pub(super) fn can_write(&self, cx: &App) -> bool {
		self.state.read(cx).writers.iter().any(is_ready)
	}

	pub(super) fn writers(&self, place: Place, cx: &mut Context<Self>) -> AnyElement {
		let writers = self.state.read(cx).writers.clone();
		let mut list = rows(cx);
		if writers.is_empty() {
			// It takes a moment to ask each program.
			let (name, folder) = named(Agent::Claude);
			let end = spinner("looking", cx);
			list = list.child(row(true, mark(Agent::Claude), name, folder, end, cx));
		}
		for (at, writer) in writers.iter().filter(|writer| is_shown(writer)).enumerate() {
			let (name, folder) = named(writer.agent);
			let end = self.writer_end(writer, cx);
			list = list.child(row(at == 0, mark(writer.agent), name, folder, end, cx));
		}
		let orders: Vec<_> = writers
			.iter()
			.filter(|writer| is_shown(writer))
			.filter_map(|writer| self.writer_order(writer, cx))
			.collect();
		let go_on = step_button("go-on", text::go_on(cx), ButtonKind::Main)
			.disabled(!self.can_write(cx))
			.on_click(cx.listener(|this, _, window, cx| this.go_on(window, cx)));
		step(
			None,
			steps::question(text::who_writes(cx), None, cx),
			div().child(list).children(orders),
			steps::foot(place, go_on, cx),
			cx,
		)
		.into_any_element()
	}

	/// What can be done about a program, or how it is.
	fn writer_end(&self, writer: &Writer, cx: &mut Context<Self>) -> AnyElement {
		let theme = cx.theme();
		let (quiet, good) = (theme.text_2, theme.ok_ink);
		let agent = writer.agent;
		let id = mark(agent);
		let say = |words: String| div().flex_none().text_color(quiet).child(words);
		match &writer.state {
			WriterState::Missing => say(text::missing(cx).into()).into_any_element(),
			WriterState::TooOld { found, .. } => say(text::too_old(found, cx)).into_any_element(),
			WriterState::Broken => div()
				.flex_none()
				.flex()
				.items_center()
				.gap(px(12.))
				.child(say(text::no_answer(cx).into()))
				.child(
					button(("look-again", id as usize), text::look_again(cx))
						.height(32.)
						.padding(14.)
						.on_click(cx.listener(|this, _, _, cx| {
							this.state.read(cx).send(Command::FindWriters);
						})),
				)
				.into_any_element(),
			WriterState::SignedOut { tried } => div()
				.flex_none()
				.flex()
				.items_center()
				.gap(px(12.))
				.when(*tried, |end| end.child(say(text::not_signed_in(cx).into())))
				.child(
					button(("sign-in", id as usize), text::sign_in(cx))
						.height(32.)
						.padding(14.)
						.on_click(cx.listener(move |this, _, _, cx| {
							this.state.read(cx).send(Command::SignIn(agent));
						})),
				)
				.into_any_element(),
			WriterState::SigningIn => hint(("waiting", id as usize), text::stop_waiting(cx))
				.side(HintSide::Above)
				.align(HintAlign::Right)
				.child(
					div()
						.id("stop")
						.role(Role::Button)
						.aria_label(text::stop_waiting(cx))
						.tab_index(0)
						.flex_none()
						.flex()
						.items_center()
						.gap(px(9.))
						.rounded(px(4.))
						.text_color(quiet)
						.focus_visible(|style| style.shadow(edge(quiet)))
						.child(spinner("spinner", cx))
						.child(text::waiting(cx))
						.on_click(cx.listener(move |this, _, _, cx| {
							this.state.read(cx).send(Command::StopSigningIn(agent));
						})),
				)
				.into_any_element(),
			WriterState::Ready { plan } => {
				let plan = plan
					.as_deref()
					.map_or_else(|| text::ready(cx).to_owned(), capital);
				let end = div()
					.flex_none()
					.flex()
					.items_center()
					.gap(px(7.))
					.text_color(quiet)
					.child(icon(IconName::Check).size(15.).stroke(1.6).color(good))
					.child(plan);
				arrives(("ready", id as usize), end)
			}
		}
	}

	/// The line that installs or updates a program, under the list. Astreo only hands it over.
	fn writer_order(&self, writer: &Writer, cx: &mut Context<Self>) -> Option<Div> {
		let (title, line) = match (&writer.state, writer.agent) {
			(WriterState::Missing, Agent::Claude) => {
				(text::paste_to_install(cx).to_owned(), INSTALL_CLAUDE)
			}
			(WriterState::TooOld { needed, .. }, Agent::Claude) => {
				(text::paste_to_update(needed, cx), UPDATE_CLAUDE)
			}
			(WriterState::TooOld { needed, .. }, Agent::Codex) => {
				(text::paste_to_update(needed, cx), UPDATE_CODEX)
			}
			_ => return None,
		};
		let screen = cx.entity();
		let order = order(
			if writer.agent == Agent::Claude {
				"copy-claude"
			} else {
				"copy-codex"
			},
			Order {
				title: title.into(),
				line: vec![piece("$ ").color(cx.theme().text_3), piece(line)],
				copied: self.copied == Some(line),
				copy: Rc::new(move |_, cx| screen.update(cx, |this, cx| this.copy(line, cx))),
			},
			cx,
		);
		Some(rows(cx).flex_none().h(px(128.)).mt(px(12.)).child(order))
	}

	pub(super) fn copy(&mut self, line: &'static str, cx: &mut Context<Self>) {
		cx.write_to_clipboard(ClipboardItem::new_string(line.to_owned()));
		self.copied = Some(line);
		self.forgets = cx.spawn(async move |this, cx| {
			cx.background_executor().timer(COPIED_LASTS).await;
			_ = this.update(cx, |this, cx| {
				this.copied = None;
				cx.notify();
			});
		});
		cx.notify();
	}

	/// While something is missing the person may be putting it in their terminal, so Astreo looks
	/// again from time to time, and when they come back to the window.
	pub(super) fn keep_looking(&mut self, _: &mut Window, cx: &mut Context<Self>) {
		const LOOKS: Duration = Duration::from_secs(4);
		self.looks =
			cx.spawn(async move |this, cx| {
				loop {
					cx.background_executor().timer(LOOKS).await;
					let here =
						this.update(cx, |this, cx| {
							let state = this.state.read(cx);
							let lacks = state.writers.iter().filter(|writer| is_shown(writer)).any(
								|writer| {
									matches!(
										writer.state,
										WriterState::Missing | WriterState::TooOld { .. }
									)
								},
							);
							if lacks {
								state.send(Command::FindWriters);
							}
						});
					if here.is_err() {
						return;
					}
				}
			});
	}
}

fn capital(word: &str) -> String {
	let mut letters = word.chars();
	letters
		.next()
		.map(|first| first.to_uppercase().chain(letters).collect())
		.unwrap_or_default()
}
