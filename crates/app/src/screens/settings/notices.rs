//! What may interrupt the person, where, and when nothing may.

use astreo_engine::{Channel, DeviceKind, Notice, Settings, TimeOfDay};
use astreo_ui::{
	ActiveTheme, Field, FieldEvent, IconName, TextExt, checkbox, edge, form_box, form_row, icon,
	section, spot, switch,
};
use gpui::{
	App, Context, Div, Entity, Focusable, Render, SharedString, Subscription, Window, div,
	prelude::*, px,
};

use super::{changes, follow, page};
use crate::{AppState, Changed, text::settings as words};

const COLUMN: f32 = 72.;

pub(super) struct NoticesPage {
	state: Entity<AppState>,
	from: Hour,
	to: Hour,
	_subscriptions: [Subscription; 2],
}

/// A time of the day the person writes.
struct Hour {
	field: Entity<Field>,
	/// It was left with something that is not a time.
	wrong: bool,
	_subscription: Subscription,
}

type PickTime = fn(&mut Settings) -> &mut TimeOfDay;

impl NoticesPage {
	pub(super) fn new(
		state: Entity<AppState>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let quiet = state.read(cx).settings.quiet;
		let subscriptions = [
			follow(&state, cx),
			cx.subscribe_in(&state, window, |this, _, event, window, cx| {
				if matches!(event, Changed::Settings) {
					this.follow_hours(window, cx);
				}
			}),
		];
		Self {
			from: Self::hour(
				words::from_hour(cx),
				quiet.from,
				|this| &mut this.from,
				|settings| &mut settings.quiet.from,
				window,
				cx,
			),
			to: Self::hour(
				words::to_hour(cx),
				quiet.to,
				|this| &mut this.to,
				|settings| &mut settings.quiet.to,
				window,
				cx,
			),
			state,
			_subscriptions: subscriptions,
		}
	}

	fn hour(
		name: &'static str,
		time: TimeOfDay,
		mine: fn(&mut Self) -> &mut Hour,
		pick: PickTime,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Hour {
		let field = cx.new(|cx| {
			let mut field = Field::new(window, cx).label(name).centered();
			field.set_text(&time.to_string(), window, cx);
			field
		});
		let subscription =
			cx.subscribe_in(&field, window, move |this, field, event, window, cx| {
				match event {
					FieldEvent::Changed => mine(this).wrong = false,
					FieldEvent::Sent | FieldEvent::Blurred => {
						let written = TimeOfDay::read(&field.read(cx).text());
						mine(this).wrong = written.is_none();
						if let Some(time) = written {
							let text = time.to_string();
							field.update(cx, |field, cx| field.set_text(&text, window, cx));
							let state = this.state.read(cx);
							if *pick(&mut (*state.settings).clone()) != time {
								state.change_settings(|settings| *pick(settings) = time);
							}
						}
					}
					FieldEvent::Cancelled => {
						let time = *pick(&mut (*this.state.read(cx).settings).clone());
						mine(this).wrong = false;
						field.update(cx, |field, cx| {
							field.set_text(&time.to_string(), window, cx);
						});
					}
					_ => return,
				}
				cx.notify();
			});
		Hour {
			field,
			wrong: false,
			_subscription: subscription,
		}
	}

	/// Another window of the same settings does not exist, but the engine has the last word.
	fn follow_hours(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let quiet = self.state.read(cx).settings.quiet;
		for (hour, time) in [(&self.from, quiet.from), (&self.to, quiet.to)] {
			let focused = hour.field.focus_handle(cx).is_focused(window);
			if !focused && !hour.wrong {
				let text = time.to_string();
				hour.field
					.update(cx, |field, cx| field.set_text(&text, window, cx));
			}
		}
	}

	fn when(&self, settings: &Settings, cx: &App) -> impl IntoElement + use<> {
		let theme = cx.theme();
		let state = self.state.read(cx);
		let phone = state
			.computer
			.devices
			.iter()
			.any(|device| device.kind == DeviceKind::Phone);
		let here = if cfg!(target_os = "macos") {
			words::mac(cx)
		} else {
			words::pc(cx)
		};
		let mut places = vec![(Channel::Computer, here, IconName::Laptop)];
		if phone {
			places.push((Channel::Phone, words::phone(cx), IconName::Phone));
		}
		let column = || div().flex_none().flex().justify_center().w(px(COLUMN));
		let head = div()
			.flex()
			.items_center()
			.h(px(34.))
			.px(px(14.))
			.child(div().flex_1())
			.children(places.iter().map(|(_, name, icon_name)| {
				column()
					.items_center()
					.gap(px(6.))
					.small()
					.text_color(theme.text_2)
					.child(icon(*icon_name).size(13.).color(theme.text_3))
					.child(*name)
			}));
		let rows = notices(!state.world.bots.is_empty(), cx).map(|(notice, name)| {
			div()
				.relative()
				.flex()
				.items_center()
				.h(px(41.))
				.px(px(14.))
				.child(spot(name))
				.child(div().flex_1().min_w_0().truncate().child(name))
				.children(places.iter().map(|(channel, place, _)| {
					let channel = *channel;
					column().child(checkbox(
						SharedString::from(format!("{name}-{place}")),
						words::notice_in(name, place, cx),
						settings.notices.wants(notice, channel),
						changes(&self.state, move |settings, on| {
							settings.notices.set(notice, channel, on);
						}),
						cx,
					))
				}))
		});
		section(words::when(cx)).child(form_box().row(head).rows(rows))
	}

	fn silence(&self, settings: &Settings, cx: &App) -> impl IntoElement + use<> {
		let theme = cx.theme();
		let state = &self.state;
		let on = settings.quiet.on;
		let hours = div()
			.flex_none()
			.flex()
			.items_center()
			.gap(px(8.))
			.child(hour_box(&self.from, cx))
			.child(div().text_color(theme.text_3).child(words::to(cx)))
			.child(hour_box(&self.to, cx))
			.child(div().w(px(4.)))
			.child(switch(
				"at-night",
				words::at_night(cx),
				on,
				changes(state, |settings, on| settings.quiet.on = on),
			));
		section(words::silence(cx)).child(
			form_box()
				.row(form_row(words::at_night(cx)).child(hours))
				.row(form_row(words::sound(cx)).child(switch(
					"sound",
					words::sound(cx),
					settings.sound,
					changes(state, |settings, on| settings.sound = on),
				))),
		)
	}
}

fn hour_box(hour: &Hour, cx: &App) -> Div {
	let theme = cx.theme();
	astreo_ui::field_area(&hour.field, cx)
		.flex()
		.items_center()
		.w(px(54.))
		.h(px(26.))
		.px(px(6.))
		.rounded(px(7.))
		.bg(theme.fill_2)
		.tabular()
		.when(hour.wrong, |area| {
			area.shadow(edge(theme.bad)).text_color(theme.bad_ink)
		})
		.child(hour.field.clone())
}

fn notices(has_bots: bool, cx: &App) -> impl Iterator<Item = (Notice, &'static str)> + use<> {
	[
		Some((Notice::Question, words::question(cx))),
		Some((Notice::Plan, words::plan(cx))),
		Some((Notice::Ready, words::ready(cx))),
		Some((Notice::Stuck, words::stuck(cx))),
		has_bots.then(|| (Notice::Bot, words::bot(cx))),
		Some((Notice::Limit, words::limit(cx))),
	]
	.into_iter()
	.flatten()
}

pub(super) fn settings(state: &Entity<AppState>, cx: &App) -> Vec<SharedString> {
	let has_bots = !state.read(cx).world.bots.is_empty();
	let rest = [words::silence(cx), words::at_night(cx), words::sound(cx)];
	notices(has_bots, cx)
		.map(|(_, name)| name)
		.chain(rest)
		.map(SharedString::from)
		.collect()
}

impl Render for NoticesPage {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let settings = self.state.read(cx).settings.clone();
		page(words::notices(cx))
			.child(self.when(&settings, cx))
			.child(self.silence(&settings, cx))
	}
}
