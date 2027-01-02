use std::rc::Rc;

use gpui::{
	App, Div, ElementId, Hsla, Role, SharedString, Stateful, Window, div, prelude::*, px, svg,
};

use crate::{ActiveTheme, TextExt, assets::ShapeName, focus, piece, rich, spell::spell_line};

/// What a colour says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
	#[default]
	Plain,
	Good,
	Warning,
	Bad,
	Accent,
}

impl Tone {
	/// The tint behind and the colour of the words.
	pub fn colors(self, cx: &App) -> (Hsla, Hsla) {
		let theme = cx.theme();
		match self {
			Self::Plain => (theme.fill_2, theme.text_2),
			Self::Good => (theme.ok_soft, theme.ok_ink),
			Self::Warning => (theme.warn_soft, theme.warn_ink),
			Self::Bad => (theme.bad_soft, theme.bad_ink),
			Self::Accent => (theme.accent_soft, theme.accent_ink),
		}
	}
}

/// A short fact with its colour.
pub fn chip(text: impl Into<SharedString>, tone: Tone, cx: &App) -> Div {
	let (background, color) = tone.colors(cx);
	div()
		.flex_none()
		.flex()
		.items_center()
		.h(px(18.))
		.px(px(7.))
		.rounded(px(6.))
		.bg(background)
		.text_color(color)
		.small()
		.whitespace_nowrap()
		.child(text.into())
}

/// A result, heavier than a chip.
pub fn badge(text: impl Into<SharedString>, tone: Tone, cx: &App) -> Div {
	chip(text, tone, cx).h(px(20.)).weight(500.)
}

pub fn dot(color: Hsla, size: f32) -> Div {
	div().flex_none().size(px(size)).rounded_full().bg(color)
}

/// A key or a number beside a label.
pub fn kbd(text: impl Into<SharedString>, cx: &App) -> Div {
	div()
		.small()
		.weight(400.)
		.text_color(cx.theme().text_3)
		.child(text.into())
}

/// A path whose file stands out from its folder.
pub fn file_path(folder: &str, name: &str, cx: &App) -> Div {
	let theme = cx.theme();
	div()
		.min_w_0()
		.truncate()
		.text_color(theme.text_3)
		.child(rich([
			piece(spell_line(folder.to_owned().into()).0),
			piece(spell_line(name.to_owned().into()).0)
				.weight(600.)
				.color(theme.text_1),
		]))
}

/// Added and removed lines.
pub fn counts(added: usize, removed: usize, cx: &App) -> Div {
	let theme = cx.theme();
	let mut pieces = vec![piece(format!("+{added}")).color(theme.ok_ink)];
	if removed > 0 {
		pieces.push(piece(format!(" −{removed}")).color(theme.bad_ink));
	}
	div()
		.flex_none()
		.tabular()
		.small()
		.whitespace_nowrap()
		.child(rich(pieces))
}

/// The name of a group in a column of rows.
pub fn row_label(text: impl Into<SharedString>, cx: &App) -> Div {
	div()
		.flex()
		.items_center()
		.h(px(24.))
		.pl(px(8.))
		.pr(px(3.))
		.small()
		.weight(500.)
		.text_color(cx.theme().text_3)
		.child(div().flex_1().child(text.into()))
}

/// A box that is ticked or not.
pub fn tick(on: bool, size: f32, cx: &App) -> Div {
	let theme = cx.theme();
	let (shape, color) = if on {
		(ShapeName::Tick, theme.pane)
	} else {
		(ShapeName::Box, theme.line_3)
	};
	div()
		.flex_none()
		.size(px(size))
		.rounded(px(size * 5. / 16.))
		.when(on, |square| square.bg(theme.ok))
		.child(svg().path(shape.path()).size(px(size)).text_color(color))
}

/// How many things are done: a dash of this width for each or, when there are many, a bar.
pub fn progress_dashes(done: usize, total: usize, width: f32, cx: &App) -> Div {
	const MOST: usize = 12;
	const GAP: f32 = 3.;
	let theme = cx.theme();
	let dash = |width: f32, color| div().w(px(width)).h(px(4.)).rounded(px(2.)).bg(color);
	if total > MOST {
		let whole = (width + GAP) * (MOST / 2) as f32 - GAP;
		let part = whole * done.min(total) as f32 / total as f32;
		return dash(whole, theme.fill_3).child(dash(part, theme.ok));
	}
	div().flex().gap(px(GAP)).children(
		(0..total).map(|index| dash(width, if index < done { theme.ok } else { theme.fill_3 })),
	)
}

/// A choice among a few, all in sight. Each has a name and, if it counts something, how many and its colour.
pub fn segmented<T: Copy + PartialEq + 'static>(
	id: impl Into<ElementId>,
	name: impl Into<SharedString>,
	choices: impl IntoIterator<Item = (T, SharedString, Option<(usize, Hsla)>)>,
	chosen: T,
	on_choose: impl Fn(T, &mut Window, &mut App) + 'static,
	cx: &App,
) -> Stateful<Div> {
	choices_in_sight(id, name, choices, chosen, on_choose, 8., cx)
}

/// The same with the room each choice has at its sides.
pub(crate) fn choices_in_sight<T: Copy + PartialEq + 'static>(
	id: impl Into<ElementId>,
	name: impl Into<SharedString>,
	choices: impl IntoIterator<Item = (T, SharedString, Option<(usize, Hsla)>)>,
	chosen: T,
	on_choose: impl Fn(T, &mut Window, &mut App) + 'static,
	room: f32,
	cx: &App,
) -> Stateful<Div> {
	let theme = cx.theme();
	let on_choose = Rc::new(on_choose);
	div()
		.id(id)
		.role(Role::RadioGroup)
		.aria_label(name)
		.flex()
		.gap(px(1.))
		.p(px(2.))
		.rounded(px(8.))
		.bg(theme.fill_1)
		.children(
			choices
				.into_iter()
				.enumerate()
				.map(|(index, (value, label, count))| {
					let on = value == chosen;
					let on_choose = on_choose.clone();
					div()
						.id(index)
						.role(Role::RadioButton)
						.aria_label(label.clone())
						.tab_index(0)
						.flex_auto()
						.flex()
						.items_center()
						.justify_center()
						.gap(px(5.))
						.h(px(24.))
						.px(px(room))
						.rounded(px(6.))
						.small()
						.weight(500.)
						.whitespace_nowrap()
						.text_color(if on { theme.text_1 } else { theme.text_2 })
						.when(on, |choice| choice.bg(theme.fill_3))
						.when(!on, |choice| {
							choice.hover(|style| style.text_color(theme.text_1))
						})
						.focus_visible(|style| style.shadow(focus(theme.accent)))
						.child(label)
						.children(count.map(|(count, color)| {
							div().tabular().text_color(color).child(count.to_string())
						}))
						.on_click(move |_, window, cx| on_choose(value, window, cx))
				}),
		)
}
