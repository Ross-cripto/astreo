//! What keeps a bot from going on, with the way out of it.

use astreo_engine::{Command, WriterState, bots::Snag};
use astreo_ui::{ActiveTheme, IconName, TextExt, button, icon};
use gpui::{App, Div, Entity, IntoElement, div, prelude::*, px};

use crate::{
	AppState, Layer,
	state::SettingsPage,
	text::halt::{self as text, Said},
};

/// What the button does.
#[derive(Clone)]
enum Way {
	Again,
	Send(Command),
	/// Until the account renews, only its limit can be changed.
	Limits,
}

/// `again` tries once more, when this is the last that went wrong.
pub fn trouble(
	why: &Snag,
	again: Option<impl Fn(&AppState) + 'static>,
	state: &Entity<AppState>,
	cx: &App,
) -> Div {
	let known = state.read(cx);
	let Said {
		what,
		mut detail,
		again: mut name,
	} = text::say_snag(why, known.settings.caps.goes_on, known.now, cx);
	let way = match why {
		Snag::SignedOut { agent } => {
			let writer = known.writers.iter().find(|writer| writer.agent == *agent);
			match writer.map(|writer| &writer.state) {
				Some(WriterState::SigningIn) => {
					detail = Some(text::waiting(cx).into());
					name = Some(text::stop_waiting(cx));
					Way::Send(Command::StopSigningIn(*agent))
				}
				Some(WriterState::SignedOut { tried: true }) => {
					detail = Some(text::not_signed_in(cx).into());
					Way::Send(Command::SignIn(*agent))
				}
				// The person signed in somewhere else.
				Some(WriterState::Ready { .. }) => {
					name = Some(text::again(cx));
					Way::Again
				}
				_ => Way::Send(Command::SignIn(*agent)),
			}
		}
		Snag::NoQuota {
			agent,
			used_up: false,
			..
		} if known.is_stopped(*agent) => {
			name = Some(text::change_it(cx));
			Way::Limits
		}
		_ => Way::Again,
	};
	let act = again.zip(name).map(|(again, name)| {
		let state = state.clone();
		button("retry", name).on_click(move |_, _, cx| {
			state.update(cx, |state, cx| match &way {
				Way::Again => again(state),
				Way::Send(command) => state.send(command.clone()),
				Way::Limits => state.show_layer(Some(Layer::Settings(SettingsPage::Limits)), cx),
			});
		})
	});
	line(what, detail, act, cx)
}

/// What went wrong, with what can be done about it beside.
pub fn line(what: String, detail: Option<String>, act: Option<impl IntoElement>, cx: &App) -> Div {
	let theme = cx.theme();
	div()
		.child(
			div()
				.flex()
				.items_center()
				.gap(px(9.))
				.min_h(px(26.))
				.text_color(theme.text_2)
				.child(icon(IconName::Warning).size(15.).color(theme.warn))
				.child(what)
				.children(act.map(|act| div().ml(px(3.)).child(act))),
		)
		.children(detail.map(|detail| {
			div()
				.max_w(px(620.))
				.pl(px(24.))
				.type_size(13., 18.)
				.text_color(theme.text_3)
				.line_clamp(4)
				.child(detail)
		}))
}
