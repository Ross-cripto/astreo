//! All about one agent of the market.

use astreo_engine::{AgentRequest, Command, Listing, Touch};
use astreo_ui::{ActiveTheme, ButtonKind, IconName, TextExt, button, card, icon};
use gpui::{AnyElement, App, Context, Div, Role, SharedString, Window, div, prelude::*, px};

use super::{HEADER, MarketScreen, column, instructions, scroll};
use crate::{
	look,
	text::{agents as words, common},
};

impl MarketScreen {
	pub(super) fn detail(
		&self,
		listing: &Listing,
		width: f32,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let agents = self.state.read(cx).agents.clone();
		let theme = cx.theme();
		let replaced = listing
			.instead_of
			.as_ref()
			.filter(|_| !listing.added)
			.and_then(|key| {
				agents
					.mine
					.iter()
					.find(|mine| mine.listing.as_ref() == Some(key))
			});
		let replace = replaced.map(|old| {
			let (state, old_id, with) = (self.state.clone(), old.id, listing.key.clone());
			button("replace", words::instead_of(&words::name_of(old, cx), cx))
				.height(32.)
				.on_click(move |_, _, cx| {
					state.read(cx).send(Command::Agents(AgentRequest::Replace {
						old: old_id,
						with: with.clone(),
					}));
				})
		});
		let mine = agents
			.mine
			.iter()
			.find(|mine| mine.listing.as_deref() == Some(listing.key.as_str()));
		let add = match mine {
			Some(mine) => {
				let (state, id) = (self.state.clone(), mine.id);
				button("remove", words::stop_using(cx))
					.height(32.)
					.on_click(move |_, _, cx| {
						state
							.read(cx)
							.send(Command::Agents(AgentRequest::Remove(id)));
					})
			}
			None => {
				let (state, key) = (self.state.clone(), listing.key.clone());
				button("add", words::add(cx))
					.kind(ButtonKind::Main)
					.height(32.)
					.on_click(move |_, _, cx| {
						state
							.read(cx)
							.send(Command::Agents(AgentRequest::Add(key.clone())));
					})
			}
		};
		let header = div()
			.group(HEADER)
			.flex()
			.when(width < 640., |header| header.flex_wrap())
			.items_center()
			.gap(px(22.))
			.child(look::face("detail", listing.face, 92.))
			.child(
				div()
					.flex_1()
					.min_w(px(220.))
					.child(
						div()
							.type_size(24., 30.)
							.weight(600.)
							.letter_spacing(-0.01)
							.child(words::name(&listing.title, cx)),
					)
					.child(
						div()
							.mt(px(3.))
							.type_size(14., 20.)
							.text_color(theme.text_2)
							.child(words::pitch(&listing.title, cx)),
					),
			)
			.child(
				div()
					.relative()
					.flex()
					.gap(px(8.))
					.children(replace)
					.child(add)
					.children(self.try_on(listing, window, cx)),
			);

		let trial = self.trial(listing, cx);
		let touches = (!listing.touches.is_empty()).then(|| {
			let column = (width - 64.).min(760.);
			let touch_width = if width < 640. {
				column
			} else {
				(column - 24.) / 2.
			};
			let app: &App = cx;
			let lines = listing.touches.iter().map(move |touch| {
				let (may, says) = match touch {
					Touch::ReadsCode => (true, words::reads_code(app)),
					Touch::RunsTests => (true, words::runs_tests(app)),
					Touch::ChangesNothing => (false, words::changes_nothing(app)),
					Touch::StaysOffline => (false, words::stays_offline(app)),
				};
				div()
					.w(px(touch_width))
					.flex()
					.items_center()
					.gap(px(11.))
					.min_h(px(32.))
					.type_size(14., 20.)
					.child(
						icon(if may {
							IconName::Check
						} else {
							IconName::Close
						})
						.size(14.)
						.color(if may { theme.ok } else { theme.text_3 }),
					)
					.child(
						div()
							.min_w_0()
							.text_color(if may { theme.text_1 } else { theme.text_2 })
							.child(says),
					)
			});
			div()
				.child(heading(words::may_touch(cx)))
				.child(div().flex().flex_wrap().gap_x(px(24.)).children(lines))
		});

		let read = (!listing.manual.instructions.is_empty()).then(|| {
			let row = card(cx)
				.id("read")
				.role(Role::Button)
				.tab_index(0)
				.mt(px(22.))
				.h(px(48.))
				.px(px(16.))
				.flex()
				.items_center()
				.gap(px(12.))
				.hover(|style| style.bg(theme.raised))
				.on_click(cx.listener(|screen, _, _, cx| {
					screen.instructions = !screen.instructions;
					cx.notify();
				}))
				.child(icon(IconName::File).size(15.).color(theme.text_3))
				.child(div().weight(500.).child(words::read_instructions(cx)))
				.child(
					div()
						.ml_auto()
						.min_w_0()
						.truncate()
						.text_color(theme.text_3)
						.children(listing.byline.clone()),
				)
				.child(
					icon(if self.instructions {
						IconName::ChevronDown
					} else {
						IconName::ChevronRight
					})
					.size(12.)
					.color(theme.text_3),
				);
			div().child(row).when(self.instructions, |block| {
				block.child(div().mt(px(8.)).child(instructions(&listing.manual, cx)))
			})
		});

		scroll("detail")
			.pt(px(32.))
			.pb(px(28.))
			.child(
				column(760.)
					.child(header)
					.children(trial)
					.children(touches)
					.children(read),
			)
			.into_any_element()
	}
}

/// The part of a screen that scrolls.
pub(super) fn heading(title: impl Into<SharedString>) -> Div {
	div()
		.flex()
		.items_center()
		.justify_between()
		.min_h(px(28.))
		.mt(px(28.))
		.mb(px(8.))
		.child(div().type_size(16., 22.).weight(600.).child(title.into()))
}

/// A printed sheet that shows what came out, with its two lines under it.
pub(super) fn shot(title: &str, note: &str, whole: bool, cx: &App) -> Div {
	let theme = cx.theme();
	let line = |share: f32| {
		div()
			.h(px(2.))
			.w(gpui::relative(share))
			.bg(theme.ink.opacity(0.6))
	};
	let picture = div().h(px(34.)).w_full().rounded(px(2.));
	let picture = if whole {
		picture.bg(gpui::linear_gradient(
			160.,
			gpui::linear_color_stop(gpui::rgb(0xd9a06a), 0.),
			gpui::linear_color_stop(gpui::rgb(0xa65f3a), 1.),
		))
	} else {
		picture
			.border(px(1.5))
			.border_dashed()
			.border_color(gpui::rgb(0xb46f00))
	};
	div()
		.flex()
		.items_center()
		.gap(px(12.))
		.child(
			div()
				.w(px(78.))
				.h(px(98.))
				.flex_none()
				.p(px(9.))
				.flex()
				.flex_col()
				.gap(px(5.))
				.rounded(px(4.))
				.bg(theme.paper)
				.child(
					div()
						.h(px(4.))
						.w(gpui::relative(0.62))
						.bg(gpui::rgb(0x9a9aa3)),
				)
				.child(picture)
				.children([1., 0.92, 0.97, 0.7].map(line)),
		)
		.child(
			div()
				.type_size(13., 18.)
				.weight(400.)
				.text_color(theme.text_2)
				.child(
					div()
						.weight(500.)
						.text_color(theme.text_1)
						.child(title.to_owned()),
				)
				.child(note.to_owned()),
		)
}

/// How long a short run took, to the second.
pub(super) fn took(seconds: u64, cx: &App) -> String {
	let rest = seconds % 60;
	if (60..3600).contains(&seconds) && rest > 0 {
		format!("{} {rest} s", common::lasted(seconds, cx))
	} else {
		common::lasted(seconds, cx)
	}
}
