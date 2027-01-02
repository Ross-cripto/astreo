//! The browser of a bot as the person sees it: a picture of the page, where the bot points and who
//! has the control.

use std::sync::Arc;

use astreo_engine::{
	BotId,
	bots::{BotCommand, Browser, Control, Go, Picture},
};
use astreo_ui::{
	ActiveTheme, Button, ButtonKind, IconName, TextExt, button, dot, icon_button, piece, rich,
};
use gpui::{
	App, Context, Div, Entity, Hsla, Image, ImageFormat, LineJoin, PathBuilder, PathStyle, Render,
	RenderImage, Rgba, Role, Stateful, StrokeOptions, Subscription, Task, Window, black, canvas,
	div, img, point, prelude::*, px, relative, rgb, white,
};

use super::{face::flat, inner_line};
use crate::{AppState, Changed, far::Kept, text::bots as text};

/// The page of the browser. The picture of before stays until the new one can be painted, so a
/// page that changes does not blink.
pub(super) struct Page {
	bot: BotId,
	state: Entity<AppState>,
	picture: Option<Picture>,
	shown: Option<Arc<RenderImage>>,
	/// How big the pointer is drawn, next to its size in the panel.
	pointer: f32,
	_reading: Option<Task<()>>,
	_subscription: Subscription,
}

impl Page {
	pub(super) fn new(bot: BotId, state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
		let subscription = cx.subscribe(&state, move |this: &mut Self, _, event, cx| match event {
			Changed::Bot(id) if *id == bot => this.look(cx),
			Changed::World => cx.notify(),
			_ => {}
		});
		cx.on_release(|this, cx| {
			if let Some(shown) = this.shown.take() {
				cx.drop_image(shown, None);
			}
		})
		.detach();
		let mut this = Self {
			bot,
			state,
			picture: None,
			shown: None,
			pointer: 0.8,
			_reading: None,
			_subscription: subscription,
		};
		this.look(cx);
		this
	}

	pub(super) fn set_pointer(&mut self, pointer: f32, cx: &mut Context<Self>) {
		if self.pointer != pointer {
			self.pointer = pointer;
			cx.notify();
		}
	}

	fn look(&mut self, cx: &mut Context<Self>) {
		cx.notify();
		let inside = self.state.read(cx).inside(self.bot);
		let picture = inside.browser.as_ref().map(|browser| &browser.picture);
		if picture == self.picture.as_ref() {
			return;
		}
		self.picture = picture.cloned();
		let Some(picture) = self.picture.clone() else {
			self._reading = None;
			self.show(None, cx);
			return;
		};
		let svgs = cx.svg_renderer();
		let kept = match picture {
			Picture::File(path) => Ok(Kept::new(path, cx)),
			Picture::Bytes(bytes) => Err(bytes),
		};
		let read = cx.background_spawn(async move {
			let bytes = match kept {
				Ok(kept) => kept.read().ok()?,
				Err(bytes) => bytes.to_vec(),
			};
			image(bytes).to_image_data(svgs).ok()
		});
		self._reading = Some(cx.spawn(async move |this, cx| {
			let image = read.await;
			this.update(cx, |this, cx| this.show(image, cx)).ok();
		}));
	}

	fn show(&mut self, image: Option<Arc<RenderImage>>, cx: &mut Context<Self>) {
		if let Some(before) = std::mem::replace(&mut self.shown, image) {
			cx.drop_image(before, None);
		}
		cx.notify();
	}

	fn pointer(&self, browser: &Browser, cx: &App) -> Option<Div> {
		let (x, y) = browser.pointer?;
		if browser.control == Control::Person {
			return None;
		}
		let bot = self.state.read(cx).world.bot(self.bot)?.clone();
		let (width, height) = (browser.size.0.max(1) as f32, browser.size.1.max(1) as f32);
		let flat = flat(bot.color);
		let (scale, color) = (self.pointer, rgb(flat));
		let arrow = canvas(
			|_, _, _| {},
			move |bounds, _, window, _| {
				let at = |x: f32, y: f32| bounds.origin + point(px(x * scale), px(y * scale));
				let corners = [at(2., 2.), at(7.5, 18.), at(10.5, 11.5), at(17., 9.)];
				let edge = PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
					line_width: 1.8 * scale,
					line_join: LineJoin::Round,
					..StrokeOptions::default()
				}));
				for (mut path, color) in [(PathBuilder::fill(), Hsla::from(color)), (edge, white())]
				{
					path.add_polygon(&corners, true);
					// Without its arrow, the name still says where it is.
					if let Ok(path) = path.build() {
						window.paint_path(path, color);
					}
				}
			},
		);
		Some(
			div()
				.absolute()
				.left(relative(x / width))
				.top(relative(y / height))
				.flex()
				.items_start()
				.child(
					div()
						.flex_none()
						.w(px(20. * scale))
						.h(px(22. * scale))
						.child(arrow.size_full()),
				)
				.child(
					div()
						.flex_none()
						.mt(px(15. * scale))
						.ml(px(-3. * scale))
						.px(px(8. * scale))
						.h(px(22. * scale))
						.rounded(px(6. * scale))
						.bg(color)
						.text_color(ink_on(flat))
						.type_size(13. * scale, 22. * scale)
						.weight(600.)
						.whitespace_nowrap()
						.child(bot.name.clone()),
				),
		)
	}
}

impl Render for Page {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let inside = self.state.read(cx).inside(self.bot);
		let Some(browser) = inside.browser.as_ref() else {
			return div().into_any_element();
		};
		let (width, height) = (browser.size.0.max(1) as f32, browser.size.1.max(1) as f32);
		let ring = (browser.control == Control::Person).then(|| {
			div()
				.absolute()
				.inset_0()
				.shadow(inner_line(cx.theme().accent, 2.))
		});
		div()
			.relative()
			.size_full()
			.overflow_hidden()
			.child(
				div()
					.id("page")
					.role(Role::Image)
					.aria_label(browser.title.clone())
					.relative()
					.w_full()
					.aspect_ratio(width / height)
					.bg(black().opacity(0.1))
					.children(self.shown.clone().map(|page| img(page).size_full()))
					.children(self.pointer(browser, cx)),
			)
			.children(ring)
			.into_any_element()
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
	let host = if quiet { theme.text_2 } else { theme.text_1 };
	div().min_w_0().truncate().child(rich([
		piece(browser.host.clone()).color(host),
		piece(browser.path.clone()).color(theme.text_3),
	]))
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
