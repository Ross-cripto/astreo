//! What this Astreo is, and the notices of everything it is built with.

use astreo_ui::{
	ActiveTheme, BotColor, BotMood, BotShape, ButtonKind, HintAlign, HintSide, IconName, TextExt,
	bot, button, float, icon_button,
};
use gpui::{
	App, Context, Entity, FocusHandle, Focusable, KeyDownEvent, Render, Role, ScrollStrategy,
	SharedString, Subscription, UniformListScrollHandle, Window, div, prelude::*, px, uniform_list,
};

use crate::{AppState, Changed, actions::ShowNotices, state::Layer, text::app as text, updates};

/// Made when Astreo is packaged. Empty in what a developer builds.
pub const NOTICES: &str = include_str!(concat!(env!("OUT_DIR"), "/notices.txt"));

pub struct About {
	state: Entity<AppState>,
	focus: FocusHandle,
	_subscription: Subscription,
}

impl About {
	pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
		let subscription = cx.subscribe(&state, |_, _, event, cx| {
			if *event == Changed::Release {
				cx.notify();
			}
		});
		Self {
			state,
			focus: cx.focus_handle(),
			_subscription: subscription,
		}
	}
}

impl Focusable for About {
	fn focus_handle(&self, _: &App) -> FocusHandle {
		self.focus.clone()
	}
}

impl Render for About {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme();
		let said = updates::said(self.state.read(cx), cx);
		let state = self.state.clone();
		let notices = (!NOTICES.is_empty()).then(|| {
			button("about-notices", text::notices(cx))
				.on_click(|_, window, cx| window.dispatch_action(Box::new(ShowNotices), cx))
		});
		float(cx)
			.id("about")
			.role(Role::Dialog)
			.aria_label(text::about(cx))
			.track_focus(&self.focus)
			.w(px(320.))
			.rounded(px(14.))
			.flex()
			.flex_col()
			.items_center()
			.p(px(24.))
			.child(bot("about-bot", BotShape::Ball, BotColor::LAVENDER, 72.).mood(BotMood::News))
			.child(
				div()
					.mt(px(14.))
					.type_size(20., 26.)
					.weight(600.)
					.child("Astreo"),
			)
			.child(
				div()
					.mt(px(2.))
					.text_color(theme.text_3)
					.child(text::version(env!("CARGO_PKG_VERSION"), cx)),
			)
			.child(div().mt(px(2.)).text_color(theme.text_3).child("GPL-3.0"))
			.children(said.map(|said| {
				div()
					.mt(px(14.))
					.flex()
					.items_center()
					.gap(px(10.))
					.child(div().child(match said.press {
						// Without a button to say it, the words do.
						Some((_, updates::Press::Restart)) => said.name,
						_ => format!("{} · {}", said.name, said.how),
					}))
					.children(said.press.map(|(label, press)| {
						button("about-restart", label)
							.kind(ButtonKind::Main)
							.on_click(move |_, window, cx| press.act(&state, window, cx))
					}))
			}))
			.child(
				div()
					.mt(px(18.))
					.flex()
					.gap(px(8.))
					.children(notices)
					.child(
						button("about-source", text::source(cx))
							.on_click(|_, _, cx| cx.open_url(env!("CARGO_PKG_REPOSITORY"))),
					),
			)
	}
}

const LINE: f32 = 16.;
/// How many lines a page moves.
const PAGE: usize = 30;

pub struct Notices {
	state: Entity<AppState>,
	focus: FocusHandle,
	lines: Vec<SharedString>,
	scroll: UniformListScrollHandle,
}

impl Notices {
	pub fn new(state: Entity<AppState>, _: &mut Window, cx: &mut Context<Self>) -> Self {
		Self {
			state,
			focus: cx.focus_handle(),
			lines: NOTICES.lines().map(SharedString::from).collect(),
			scroll: UniformListScrollHandle::new(),
		}
	}

	fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
		// Where the wheel left it, in lines.
		let scrolled = -self.scroll.0.borrow().base_handle.offset().y;
		let top = (scrolled / px(LINE)).max(0.) as usize;
		let at = match event.keystroke.key.as_str() {
			"up" => top.saturating_sub(1),
			"down" => top + 1,
			"pageup" => top.saturating_sub(PAGE),
			"pagedown" | "space" => top + PAGE,
			"home" => 0,
			"end" => self.lines.len(),
			_ => return,
		};
		self.scroll.scroll_to_item_strict(
			at.min(self.lines.len().saturating_sub(1)),
			ScrollStrategy::Top,
		);
		cx.stop_propagation();
		cx.notify();
	}
}

impl Focusable for Notices {
	fn focus_handle(&self, _: &App) -> FocusHandle {
		self.focus.clone()
	}
}

impl Render for Notices {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme();
		let window_size = window.viewport_size();
		let width = (window_size.width - px(80.)).min(px(720.));
		let height = (window_size.height - px(80.)).min(px(640.));
		let close = self.state.clone();
		float(cx)
			.id("notices")
			.role(Role::Dialog)
			.aria_label(text::notices(cx))
			.track_focus(&self.focus)
			.on_key_down(cx.listener(Self::key_down))
			.w(width)
			.h(height)
			.rounded(px(14.))
			.flex()
			.flex_col()
			.child(
				div()
					.flex_none()
					.flex()
					.items_center()
					.justify_between()
					.h(px(44.))
					.pl(px(18.))
					.pr(px(10.))
					.child(div().weight(600.).child(text::notices(cx)))
					.child(
						icon_button("close-notices", IconName::Close, text::close(cx))
							.hint(HintSide::Below, HintAlign::Right)
							.on_click(move |_, _, cx| {
								close.update(cx, |state, cx| state.show_layer(None::<Layer>, cx));
							}),
					),
			)
			.child(
				uniform_list(
					"notice-lines",
					self.lines.len(),
					cx.processor(|this, range: std::ops::Range<usize>, _, _| {
						range
							.map(|line| {
								div()
									.h(px(LINE))
									.whitespace_nowrap()
									.child(this.lines[line].clone())
							})
							.collect()
					}),
				)
				.track_scroll(&self.scroll)
				.flex_1()
				.min_h_0()
				.px(px(18.))
				.pb(px(12.))
				.mono()
				.text_px(11.)
				.text_color(theme.text_2),
			)
	}
}
