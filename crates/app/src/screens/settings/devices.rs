//! The other machines of the person. The menu has this page once the engine knows one.

use std::collections::HashSet;

use astreo_engine::{Command, Device, DeviceId, DeviceKind};
use astreo_ui::{
	ActiveTheme, ButtonKind, IconName, TextExt, agent_mark, button, dot, edge, form_box, icon,
};
use gpui::{
	AnyElement, App, Context, Div, Entity, Render, Role, Subscription, Window, div, prelude::*, px,
};

use super::{follow, page};
use crate::{AppState, MarketPage, Screen, chrome, look::mark, text::settings as words};

pub(super) struct DevicesPage {
	state: Entity<AppState>,
	open: HashSet<DeviceId>,
	_subscription: Subscription,
}

impl DevicesPage {
	pub(super) fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
		let first = state.read(cx).computer.devices.first();
		Self {
			open: first.map(|device| device.id).into_iter().collect(),
			_subscription: follow(&state, cx),
			state,
		}
	}

	fn device(&self, device: &Device, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let (id, open) = (device.id, self.open.contains(&device.id));
		let now = self.state.read(cx).now;
		let picture = match device.kind {
			DeviceKind::Computer => IconName::Laptop,
			DeviceKind::Phone => IconName::Phone,
		};
		let seen = match words::last_seen(device, now, cx) {
			None => dot(theme.ok, 7.)
				.id("connected")
				.role(Role::Image)
				.aria_label(words::connected(cx))
				.into_any_element(),
			Some(text) => div()
				.small()
				.tabular()
				.text_color(theme.text_3)
				.child(text)
				.into_any_element(),
		};
		let arrow = if open {
			IconName::ChevronDown
		} else {
			IconName::ChevronRight
		};
		let head = div()
			.id(("device", id.0 as u64))
			.role(Role::Button)
			.aria_label(device.name.clone())
			.aria_expanded(open)
			.tab_index(0)
			.flex()
			.items_center()
			.gap(px(13.))
			.h(px(52.))
			.px(px(14.))
			.hover(|style| style.bg(theme.fill_1))
			.focus_visible(|style| style.bg(theme.fill_2))
			.child(icon(picture).size(20.).stroke(1.1).color(theme.text_2))
			.child(
				div()
					.flex_1()
					.min_w_0()
					.truncate()
					.weight(500.)
					.child(device.name.clone()),
			)
			.child(seen)
			.child(icon(arrow).size(12.).color(theme.text_3))
			.on_click(cx.listener(move |this, _, _, cx| {
				if !this.open.remove(&id) {
					this.open.insert(id);
				}
				cx.notify();
			}));
		div()
			.child(head)
			.when(open, |rows| rows.children(self.details(device, cx)))
	}

	fn details(&self, device: &Device, cx: &App) -> Vec<AnyElement> {
		let theme = cx.theme();
		let row = |label: String| {
			div()
				.flex()
				.items_center()
				.h(px(41.))
				.pl(px(47.))
				.pr(px(14.))
				.border_t_1()
				.border_color(theme.line_1)
				.child(div().flex_1().text_color(theme.text_2).child(label))
		};
		let agents = (device.agent_count > 0).then(|| {
			let state = self.state.clone();
			let link = div()
				.id(("agents", device.id.0 as u64))
				.role(Role::Link)
				.aria_label(words::its_agents(cx))
				.tab_index(0)
				.flex()
				.items_center()
				.gap(px(9.))
				.h(px(28.))
				.mr(px(-6.))
				.px(px(6.))
				.rounded(px(7.))
				.tabular()
				.hover(|style| style.bg(theme.fill_1))
				.focus_visible(|style| style.shadow(edge(theme.accent)))
				.children(
					device
						.agents
						.iter()
						.map(|agent| agent_mark(mark(*agent), 14., false, cx)),
				)
				.child(device.agent_count.to_string())
				.child(icon(IconName::ChevronRight).size(12.).color(theme.text_3))
				.on_click(move |_, _, cx| {
					state.update(cx, |state, cx| {
						state.show_layer(None, cx);
						state.open(Screen::Market(MarketPage::Yours), cx);
					});
				});
			row(words::its_agents(cx).into())
				.child(link)
				.into_any_element()
		});
		let (id, state) = (device.id, self.state.clone());
		let remove = button(("remove", id.0 as u64), words::remove(cx))
			.kind(ButtonKind::Bare)
			.height(28.)
			.color(theme.bad_ink)
			.name(words::remove_device(&device.name, cx))
			.on_click(move |_, _, cx| state.read(cx).send(Command::ForgetDevice(id)));
		let since = row(words::since_day(device.since, cx))
			.child(div().mr(px(-10.)).child(remove))
			.into_any_element();
		agents.into_iter().chain([since]).collect()
	}
}

impl Render for DevicesPage {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme();
		let computer = self.state.read(cx).computer.clone();
		let devices: Vec<_> = computer
			.devices
			.iter()
			.map(|device| self.device(device, cx))
			.collect();
		// Adding one is part of connecting with it, which is not built.
		let add = chrome::is_drawing(cx).then(|| {
			div()
				.flex()
				.items_center()
				.gap(px(13.))
				.h(px(52.))
				.px(px(14.))
				.rounded(px(10.))
				.shadow(edge(theme.line_1))
				.text_color(theme.text_2)
				.child(
					div()
						.flex()
						.justify_center()
						.w(px(20.))
						.child(icon(IconName::Plus).size(16.)),
				)
				.child(words::add(cx))
		});
		page(words::devices(cx))
			.gap(10.)
			.child(form_box().rows(devices))
			.children(add)
	}
}
