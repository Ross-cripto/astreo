//! Astreo's window.

use std::borrow::Cow;

use gpui::{
	App, Bounds, Context, IntoElement, Render, TitlebarOptions, Window, WindowBounds,
	WindowOptions, div, prelude::*, px, rgb, size,
};

// One file per weight: GPUI does not pick weights from a variable font.
const FONTS: [&[u8]; 5] = [
	include_bytes!("../../ui/assets/fonts/Geist-Regular.ttf"),
	include_bytes!("../../ui/assets/fonts/Geist-Medium.ttf"),
	include_bytes!("../../ui/assets/fonts/Geist-SemiBold.ttf"),
	include_bytes!("../../ui/assets/fonts/IoskeleyMonoTerm-Regular.ttf"),
	include_bytes!("../../ui/assets/fonts/IoskeleyMonoTerm-Medium.ttf"),
];

struct Astreo;

impl Render for Astreo {
	fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
		div()
			.size_full()
			.flex()
			.items_center()
			.justify_center()
			.bg(rgb(0x09090b))
			.text_color(rgb(0xededed))
			.font_family("Geist")
			.text_size(px(14.))
			.child("Build something great")
	}
}

fn main() {
	gpui_platform::application().run(|cx: &mut App| {
		cx.text_system()
			.add_fonts(FONTS.map(Cow::Borrowed).to_vec())
			.expect("the bundled fonts are valid");
		let options = WindowOptions {
			window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
				None,
				size(px(1440.), px(900.)),
				cx,
			))),
			window_min_size: Some(size(px(960.), px(600.))),
			titlebar: Some(TitlebarOptions {
				title: Some("Astreo".into()),
				..Default::default()
			}),
			..Default::default()
		};
		cx.spawn(async move |cx| {
			cx.open_window(options, |_, cx| cx.new(|_| Astreo))
				.await
				.expect("the window opens");
			cx.update(|cx| cx.activate(true));
		})
		.detach();
	});
}
