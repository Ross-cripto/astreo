//! The browser of a bot as the person sees it: a picture of the page, where the bot points and who
//! has the control.

use std::sync::Arc;

use astreo_engine::{
	BotId,
	bots::{BotCommand, Browser, Control, Go},
};
use astreo_ui::{ActiveTheme, Button, ButtonKind, IconName, button, dot, icon_button, piece, rich};
use gpui::{
	App, Context, Corners, Div, Entity, Hsla, Image, ImageFormat, Pixels, Render, Rgba, Role,
	Stateful, Subscription, Window, div, prelude::*, px, rgb, white,
};

use super::face::flat;
use crate::{
	AppState, Changed,
	browser::{Fit, Mark, PageEvent, PageView, address_in_two},
	text::bots as text,
};

/// How big the page is in the conversation, where it is a detail.
const SMALL: f32 = 0.8;

/// The page of the browser, in the conversation or beside it.
pub(super) struct Page {
	bot: BotId,
	state: Entity<AppState>,
	view: Option<(Entity<PageView>, Subscription)>,
	beside: bool,
	_subscription: Subscription,
}

impl Page {
	pub(super) fn new(
		bot: BotId,
		state: Entity<AppState>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let subscription = cx.subscribe_in(
			&state,
			window,
			move |this: &mut Self, _, event, window, cx| match event {
				Changed::Bot(id) if *id == bot => this.follow(window, cx),
				// Its name or its colour may be others.
				Changed::World => this.mark(cx),
				_ => {}
			},
		);
		let mut this = Self {
			bot,
			state,
			view: None,
			beside: false,
			_subscription: subscription,
		};
		this.follow(window, cx);
		this
	}

	pub(super) fn set_beside(&mut self, beside: bool, cx: &mut Context<Self>) {
		if self.beside != beside {
			self.beside = beside;
			self.fit(cx);
			cx.notify();
		}
	}

	/// Shows the page there is now, which is another each time the browser is opened.
	fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let inside = self.state.read(cx).inside(self.bot);
		let now = inside.browser.as_ref().map(|browser| browser.page.clone());
		let shown = self.view.as_ref().map(|(view, _)| view.read(cx).page());
		if now.as_ref().map(Arc::as_ptr) == shown.map(Arc::as_ptr) {
			return;
		}
		self.view = now.map(|page| {
			let view = cx.new(|cx| PageView::new(page, window, cx));
			// The address is told outside of the page.
			let subscription = cx.subscribe(&view, |_, _, _: &PageEvent, cx| cx.notify());
			(view, subscription)
		});
		self.fit(cx);
		self.mark(cx);
		cx.notify();
	}

	fn fit(&self, cx: &mut Context<Self>) {
		let fit = match self.beside {
			true => Fit::Fill,
			false => Fit::Small(SMALL),
		};
		if let Some((view, _)) = &self.view {
			view.update(cx, |view, cx| view.set_fit(fit, cx));
		}
	}

	pub(super) fn set_corners(&self, bottom: Pixels, cx: &mut App) {
		if let Some((view, _)) = &self.view {
			view.update(cx, |view, _| {
				view.set_corners(Corners {
					bottom_left: bottom,
					bottom_right: bottom,
					..Corners::default()
				});
			});
		}
	}

	fn mark(&self, cx: &mut Context<Self>) {
		let Some(bot) = self.state.read(cx).world.bot(self.bot).cloned() else {
			return;
		};
		let flat = flat(bot.color);
		let mark = Mark {
			name: bot.name.clone().into(),
			color: rgb(flat).into(),
			ink: ink_on(flat),
		};
		if let Some((view, _)) = &self.view {
			view.update(cx, |view, cx| view.set_bot(mark, cx));
		}
	}
}

impl Render for Page {
	fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
		let view = self.view.as_ref().map(|(view, _)| view.clone());
		div()
			.relative()
			.size_full()
			.overflow_hidden()
			.children(view)
	}
}

/// What is written over the colour of a bot, which is almost black unless the colour is.
fn ink_on(color: u32) -> Hsla {
	let Rgba { r, g, b, .. } = rgb(color);
	if 0.3 * r + 0.6 * g + 0.1 * b < 0.25 {
		return white();
	}
	let (r, g, b) = (r * 0.124, g * 0.124, b * 0.124);
	Rgba { r, g, b, a: 1. }.into()
}

/// A PNG or a JPEG, by how it starts.
pub(super) fn image(bytes: Vec<u8>) -> Image {
	let format = if bytes.starts_with(&[0xff, 0xd8]) {
		ImageFormat::Jpeg
	} else {
		ImageFormat::Png
	};
	Image::from_bytes(format, bytes)
}

pub(super) fn live_dot(cx: &App) -> Stateful<Div> {
	dot(cx.theme().ok, 7.)
		.id("live")
		.role(Role::Image)
		.aria_label(text::live(cx))
}

/// The address of the page, cut at its end when it does not fit.
pub(super) fn address(browser: &Browser, quiet: bool, cx: &App) -> Div {
	let theme = cx.theme();
	let color = if quiet { theme.text_2 } else { theme.text_1 };
	let (host, path) = address_in_two(&browser.page.sight().address);
	div().min_w_0().truncate().child(rich([
		piece(host).color(color),
		piece(path).color(theme.text_3),
	]))
}

/// Only where it comes from.
pub(super) fn host(browser: &Browser) -> String {
	address_in_two(&browser.page.sight().address).0
}

/// Takes the browser from the bot, or gives it back.
pub(super) fn control(bot: BotId, browser: &Browser, state: &Entity<AppState>, cx: &App) -> Button {
	let (name, kind, control) = match browser.control {
		Control::Bot => (text::take_control(cx), ButtonKind::Flat, Control::Person),
		Control::Person => (text::give_control(cx), ButtonKind::Main, Control::Bot),
	};
	let state = state.clone();
	button("control", name)
		.kind(kind)
		.on_click(move |_, _, cx| {
			state
				.read(cx)
				.send_bots(BotCommand::Control { bot, control });
		})
}

/// The bar over the page in the panel. Its buttons are for the person, while they have the control.
pub(super) fn bar(bot: BotId, browser: &Browser, state: &Entity<AppState>, cx: &App) -> Div {
	let theme = cx.theme();
	let moves = [
		(Go::Back, IconName::ChevronLeft, 14., text::go_back(cx)),
		(
			Go::Forward,
			IconName::ChevronRight,
			14.,
			text::go_forward(cx),
		),
		(Go::Reload, IconName::Reload, 13., text::reload(cx)),
	];
	let moves = moves.into_iter().map(|(to, glyph, size, name)| {
		let state = state.clone();
		icon_button(("go", to as usize), glyph, name)
			.size(28., size)
			.on_click(move |_, _, cx| state.read(cx).send_bots(BotCommand::Go { bot, to }))
	});
	div()
		.flex_none()
		.flex()
		.items_center()
		.gap(px(2.))
		.h(px(41.))
		.pl(px(8.))
		.pr(px(10.))
		.border_b_1()
		.border_color(theme.line_1)
		.when(browser.control == Control::Person, |bar| {
			bar.children(moves)
		})
		.child(
			div()
				.flex_1()
				.min_w_0()
				.flex()
				.items_center()
				.gap(px(8.))
				.h(px(28.))
				.ml(px(6.))
				.px(px(11.))
				.rounded(px(7.))
				.bg(theme.fill_1)
				.child(address(browser, true, cx))
				.child(live_dot(cx)),
		)
}
