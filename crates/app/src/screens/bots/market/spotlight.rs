//! What shows over the banner that recommends an agent: what got away from the other one and in which
//! tasks, and how to never be told of it again.

use astreo_engine::{AgentRequest, Command, Escaped};
use astreo_ui::{ActiveTheme, HintAlign, HintSide, IconName, TextExt, float, icon_button};
use gpui::{App, Context, Deferred, Div, Window, deferred, div, prelude::*, px};

use super::{BANNER, MarketScreen};
use crate::{screens::bots::acts, text::agents as words};

/// The ones that are listed.
const MOST: usize = 5;

impl MarketScreen {
	/// The cross in the corner, for who is over the banner.
	pub(super) fn never_again(&self, key: &str, window: &mut Window, cx: &mut App) -> Div {
		let (inside, shows) = acts("never-again-keys", window, cx);
		let (state, key) = (self.state.clone(), key.to_owned());
		div()
			.track_focus(&inside)
			.absolute()
			.top(px(10.))
			.right(px(10.))
			.when(!shows, |cross| {
				cross
					.opacity(0.)
					.group_hover(BANNER, |style| style.opacity(1.))
			})
			.child(
				icon_button("never-again", IconName::Close, words::never_again(cx))
					.size(28., 13.)
					.hint(HintSide::Below, HintAlign::Right)
					.on_click(move |_, _, cx| {
						let never = AgentRequest::Decline(key.clone());
						state.read(cx).send(Command::Agents(never));
					}),
			)
	}

	/// The list, while the pointer is over the words, and what tells whether it is.
	pub(super) fn what_got_away(
		&self,
		missed: &[Escaped],
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> (
		Option<Deferred>,
		impl Fn(&bool, &mut Window, &mut App) + use<>,
	) {
		let over = window.use_keyed_state("got-away-over", cx, |_, _| false);
		let list = over.read(cx).then(|| {
			let theme = cx.theme();
			let rows = missed.iter().take(MOST).map(|escaped| {
				div()
					.child(div().truncate().child(escaped.what.clone()))
					.child(
						div()
							.truncate()
							.text_color(theme.text_3)
							.child(escaped.task.clone()),
					)
			});
			let more = missed.len().saturating_sub(MOST);
			let list = float(cx)
				.w(px(340.))
				.flex()
				.flex_col()
				.gap(px(8.))
				.px(px(12.))
				.py(px(10.))
				.rounded(px(10.))
				.type_size(12., 16.)
				.text_color(theme.text_1)
				.children(rows)
				.when(more > 0, |list| {
					let more = words::and_more(more, cx);
					list.child(div().text_color(theme.text_3).child(more))
				});
			// It hangs from the words, and what is under them stays where it is.
			deferred(
				div()
					.relative()
					.h_0()
					.child(div().absolute().top(px(8.)).child(list)),
			)
			.with_priority(1)
		});
		let tell = move |is_over: &bool, _: &mut Window, cx: &mut App| {
			over.update(cx, |over, cx| {
				*over = *is_over;
				cx.notify();
			});
		};
		(list, tell)
	}
}
