//! Light or dark, what goes behind the window, the size of the text and whether things move.

use astreo_engine::{Appearance, Motion, Settings};
use astreo_ui::{
	ActiveTheme, IconName, LineChange, TextExt, Theme, Token, code_line, edge, form_box, form_row,
	icon, menu_item, section, select, stepper,
};
use gpui::{
	App, BoxShadow, Context, Div, Entity, Render, Role, SharedString, Subscription, Window, div,
	prelude::*, px, relative,
};

use super::{changes, follow, page};
use crate::{
	AppState, Screen, chrome,
	text::{Language, language, settings as words},
};

const TEXT_SIZES: (f32, f32) = (11., 17.);
const CODE_SIZES: (f32, f32) = (10., 18.);
/// What the font of Astreo is called outside the app.
const OWN_CODE_FONT: &str = "Ioskeley Mono";
/// The fonts for code people have, as their files call them.
const CODE_FONTS: [&str; 22] = [
	"Berkeley Mono",
	"Cascadia Code",
	"Commit Mono",
	"Consolas",
	"DejaVu Sans Mono",
	"Fira Code",
	"Geist Mono",
	"Hack",
	"IBM Plex Mono",
	"Inconsolata",
	"Iosevka",
	"JetBrains Mono",
	"Liberation Mono",
	"Maple Mono",
	"Menlo",
	"Monaco",
	"Monaspace Neon",
	"Roboto Mono",
	"SF Mono",
	"Source Code Pro",
	"Ubuntu Mono",
	"Victor Mono",
];

pub(super) struct LookPage {
	state: Entity<AppState>,
	/// The fonts for code that are in this computer.
	fonts: Vec<&'static str>,
	_subscription: Subscription,
}

impl LookPage {
	pub(super) fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
		let installed = cx.text_system().all_font_names();
		Self {
			fonts: CODE_FONTS
				.into_iter()
				.filter(|font| installed.iter().any(|name| name == font))
				.collect(),
			_subscription: follow(&state, cx),
			state,
		}
	}

	fn themes(&self, settings: &Settings, cx: &App) -> impl IntoElement + use<> {
		let (dark, light) = (Theme::dark(), Theme::light());
		let both = div().absolute().inset_0().child(miniature(dark)).child(
			div()
				.absolute()
				.left_0()
				.top_0()
				.bottom_0()
				.w_1_2()
				.overflow_hidden()
				.child(
					div()
						.relative()
						.w(relative(2.))
						.h_full()
						.child(miniature(light)),
				),
		);
		let chosen = settings.appearance;
		div()
			.id("theme")
			.role(Role::RadioGroup)
			.aria_label(words::theme(cx))
			.flex()
			.gap(px(20.))
			.p(px(4.))
			.child(self.theme(
				Appearance::System,
				words::like_the_system(cx),
				both,
				chosen,
				cx,
			))
			.child(self.theme(
				Appearance::Light,
				words::light(cx),
				miniature(light),
				chosen,
				cx,
			))
			.child(self.theme(
				Appearance::Dark,
				words::dark(cx),
				miniature(dark),
				chosen,
				cx,
			))
	}

	fn theme(
		&self,
		appearance: Appearance,
		name: &'static str,
		picture: Div,
		chosen: Appearance,
		cx: &App,
	) -> impl IntoElement + use<> {
		let theme = cx.theme();
		let chosen = chosen == appearance;
		let choose = changes(&self.state, |settings, appearance| {
			settings.appearance = appearance;
		});
		div()
			.id(name)
			.role(Role::RadioButton)
			.aria_label(name)
			.aria_toggled(chosen.into())
			.tab_index(0)
			.group("theme")
			.flex_1()
			.min_w_0()
			.rounded(px(10.))
			.text_center()
			.map(|button| {
				if chosen {
					button.text_color(theme.text_1).weight(500.)
				} else {
					button
						.text_color(theme.text_2)
						.hover(|style| style.text_color(theme.text_1))
				}
			})
			.focus_visible(|style| style.shadow(edge(theme.accent)))
			.child(
				div()
					.relative()
					.h(px(128.))
					.mb(px(11.))
					.rounded(px(10.))
					.shadow(around(chosen, cx))
					.child(
						div()
							.absolute()
							.inset_0()
							.rounded(px(10.))
							.overflow_hidden()
							.child(picture),
					),
			)
			.child(name)
			.on_click(move |_, window, cx| choose(appearance, window, cx))
	}

	/// The place of the pictures. The screen with all of them is the one that knows which there are,
	/// so until it is built this only shows when it is compared with its drawing.
	fn backgrounds(&self, cx: &App) -> impl IntoElement + use<> {
		let theme = cx.theme();
		let state = self.state.clone();
		let all = div()
			.id("all-backgrounds")
			.role(Role::Link)
			.aria_label(words::see_all(cx))
			.tab_index(0)
			.ml_auto()
			.flex()
			.items_center()
			.gap(px(5.))
			.h(px(24.))
			.pl(px(8.))
			.pr(px(4.))
			.rounded(px(6.))
			.small()
			.text_color(theme.text_2)
			.hover(|style| style.bg(theme.fill_1).text_color(theme.text_1))
			.focus_visible(|style| style.shadow(edge(theme.accent)))
			.child(words::see_all(cx))
			.child(icon(IconName::ChevronRight).size(12.).color(theme.text_3))
			.on_click(move |_, _, cx| {
				state.update(cx, |state, cx| {
					state.show_layer(None, cx);
					state.open(Screen::Backgrounds, cx);
				});
			});
		let tile = || div().flex_1().min_w_0().h(px(62.)).rounded(px(8.));
		let none = tile()
			.flex()
			.items_center()
			.justify_center()
			.bg(theme.page)
			.shadow(around(true, cx))
			.child(icon(IconName::Close).size(14.).color(theme.text_3));
		div()
			.child(
				div()
					.flex()
					.items_center()
					.h(px(24.))
					.mb(px(7.))
					.ml(px(4.))
					.child(div().weight(600.).child(words::background(cx)))
					.child(all),
			)
			.child(
				div()
					.flex()
					.gap(px(10.))
					.px(px(4.))
					.child(none)
					.children((0..5).map(|_| tile().shadow(edge(theme.line_2)))),
			)
	}

	fn letters(&self, settings: &Settings, cx: &App) -> impl IntoElement + use<> {
		let theme = cx.theme();
		let text_size = self.size(
			"text-size",
			words::text_size(cx),
			settings.text_size,
			TEXT_SIZES,
			1.,
			|settings, size| settings.text_size = size,
			cx,
		);
		let code_size = self.size(
			"code-size",
			words::code_size(cx),
			settings.code_size,
			CODE_SIZES,
			0.5,
			|settings, size| settings.code_size = size,
			cx,
		);
		let chosen = settings.code_font.as_deref();
		let label = SharedString::from(chosen.unwrap_or(OWN_CODE_FONT).to_owned());
		let own = [(OWN_CODE_FONT, None)];
		let others = self.fonts.iter().map(|font| (*font, Some(*font)));
		let fonts = own.into_iter().chain(others).map(|(name, font)| {
			let choose = changes(&self.state, |settings, font: Option<&str>| {
				settings.code_font = font.map(str::to_owned);
			});
			menu_item(name, move |window, cx| choose(font, window, cx)).chosen(chosen == font)
		});
		let font = select("code-font", words::code_font(cx), label, cx).items(fonts);
		section(words::letters(cx)).child(
			form_box()
				.row(form_row(words::text(cx)).child(text_size))
				.row(
					form_row(words::code(cx)).child(
						div()
							.flex_none()
							.flex()
							.gap(px(8.))
							.child(font)
							.child(code_size),
					),
				)
				.row(
					div().px(px(1.)).pb(px(1.)).child(
						div()
							.py(px(8.))
							.rounded_b(px(9.))
							.bg(theme.pane)
							.overflow_hidden()
							.children(sample(cx)),
					),
				),
		)
	}

	#[expect(clippy::too_many_arguments)]
	fn size(
		&self,
		id: &'static str,
		name: &'static str,
		size: f32,
		(least, most): (f32, f32),
		step: f32,
		set: fn(&mut Settings, f32),
		cx: &App,
	) -> impl IntoElement + use<> {
		let (less, more) = (changes(&self.state, set), changes(&self.state, set));
		stepper(
			id,
			name,
			words::number(size, cx),
			(words::less(cx), words::more(cx)),
		)
		.when(size > least, |stepper| {
			stepper.less(move |window, cx| less(size - step, window, cx))
		})
		.when(size < most, |stepper| {
			stepper.more(move |window, cx| more(size + step, window, cx))
		})
	}

	fn movement(&self, settings: &Settings, cx: &App) -> impl IntoElement + use<> {
		let choices = [
			(Motion::System, words::like_the_system(cx)),
			(Motion::Always, words::always(cx)),
			(Motion::Never, words::never(cx)),
		];
		let chosen = settings.motion;
		let label = choices
			.iter()
			.find(|(motion, _)| *motion == chosen)
			.map_or("", |(_, name)| name);
		let items = choices.map(|(motion, name)| {
			let choose = changes(&self.state, |settings, motion| settings.motion = motion);
			menu_item(name, move |window, cx| choose(motion, window, cx)).chosen(motion == chosen)
		});
		let animations = select("animations", words::animations(cx), label, cx).items(items);
		section(words::movement(cx))
			.child(form_box().row(form_row(words::animations(cx)).child(animations)))
	}
}

pub(super) fn settings(cx: &App) -> Vec<SharedString> {
	[
		words::theme(cx),
		words::light(cx),
		words::dark(cx),
		words::text_size(cx),
		words::code_font(cx),
		words::code_size(cx),
		words::animations(cx),
	]
	.map(SharedString::from)
	.to_vec()
}

/// The edge of something to choose by its picture.
fn around(chosen: bool, cx: &App) -> Vec<BoxShadow> {
	let theme = cx.theme();
	let ring = |width, color| BoxShadow::new(px(0.), px(0.), color).spread_radius(px(width));
	if chosen {
		// Each one is painted over the one before it.
		vec![ring(4., theme.accent), ring(2., theme.pane)]
	} else {
		vec![ring(1., theme.line_2)]
	}
}

/// The window in small, in the colours of a theme.
fn miniature(theme: &Theme) -> Div {
	let bar = |part: f32, height: f32, color| {
		div()
			.flex_none()
			.w(relative(part))
			.h(px(height))
			.rounded(px(2.))
			.bg(color)
	};
	let line = |part| bar(part, 4., theme.fill_3);
	let pane = || {
		div()
			.flex_1()
			.min_w_0()
			.flex()
			.flex_col()
			.p(px(10.))
			.rounded(px(6.))
			.bg(theme.pane)
			.shadow(edge(theme.line_1))
	};
	// The mark of where the person is has the colour that the theme uses to fill.
	let here = if theme.is_dark {
		theme.accent
	} else {
		theme.accent_fill
	};
	div()
		.absolute()
		.inset_0()
		.flex()
		.gap(px(5.))
		.p(px(6.))
		.bg(theme.page)
		.child(
			div()
				.flex_none()
				.w(px(58.))
				.pt(px(10.))
				.pr(px(2.))
				.pl(px(8.))
				.flex()
				.flex_col()
				.gap(px(6.))
				.child(line(0.7))
				.child(line(0.9))
				.child(line(0.6))
				.child(div().flex_none().h(px(3.)))
				.child(line(0.5))
				.child(bar(0.86, 4., here))
				.child(line(0.74)),
		)
		.child(
			pane()
				.gap(px(6.))
				.child(line(0.6))
				.child(line(0.84))
				.child(line(0.44))
				.child(
					div()
						.mt_auto()
						.flex_none()
						.h(px(14.))
						.rounded(px(5.))
						.bg(theme.fill_2),
				),
		)
		.child(
			pane()
				.gap(px(5.))
				.child(line(0.78))
				.child(bar(0.56, 7., theme.ok_gutter))
				.child(bar(0.9, 7., theme.ok_gutter))
				.child(line(0.4))
				.child(bar(0.7, 7., theme.bad_gutter))
				.child(line(0.64)),
		)
}

/// A few lines of code, to see how they look.
fn sample(cx: &App) -> [impl IntoElement + use<>; 3] {
	use Token::{Function, Keyword, Number, Punctuation, Type};
	let (page, pages, steps) = match language(cx) {
		Language::Spanish => ("POR_HOJA", "hojas", "pasos"),
		Language::English => ("PER_PAGE", "pages", "steps"),
	};
	let line = |number, change, pieces: &[(&str, Option<Token>)]| {
		let mut text = String::new();
		let mut tokens = Vec::new();
		for (piece, token) in pieces {
			let start = text.len();
			text.push_str(piece);
			tokens.extend(token.map(|token| (start..text.len(), token)));
		}
		code_line(number, text, tokens)
			.change(change, [])
			.height(20.)
	};
	let name = |name| (name, None);
	let space = (" ", None);
	let (equals, dot, over) = (
		("=", Some(Punctuation)),
		(".", Some(Punctuation)),
		("/", Some(Punctuation)),
	);
	let constant = ("const", Some(Keyword));
	[
		line(
			7,
			LineChange::Same,
			&[
				constant,
				space,
				(page, Some(Number)),
				space,
				equals,
				space,
				("6", Some(Number)),
				(";", Some(Punctuation)),
			],
		),
		line(
			8,
			LineChange::Removed,
			&[
				constant,
				space,
				name(pages),
				space,
				equals,
				space,
				name(steps),
				dot,
				name("length"),
				space,
				over,
				space,
				("6", Some(Number)),
				(";", Some(Punctuation)),
			],
		),
		line(
			8,
			LineChange::Added,
			&[
				constant,
				space,
				name(pages),
				space,
				equals,
				space,
				("Math", Some(Type)),
				dot,
				("ceil", Some(Function)),
				("(", Some(Punctuation)),
				name(steps),
				dot,
				name("length"),
				space,
				over,
				space,
				(page, Some(Number)),
				(");", Some(Punctuation)),
			],
		),
	]
}

impl Render for LookPage {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let settings = self.state.read(cx).settings.clone();
		page(words::look(cx))
			.child(self.themes(&settings, cx))
			.children(chrome::is_drawing(cx).then(|| self.backgrounds(cx)))
			.child(self.letters(&settings, cx))
			.child(self.movement(&settings, cx))
	}
}
