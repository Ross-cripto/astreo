//! What every page about guardrails is made of.

use astreo_engine::limits::{Area, Guardrail, Name, Show, Starting};
use astreo_ui::{ActiveTheme, IconName, TextExt, dot, icon};
use gpui::{
	AnyElement, App, BoxShadow, Div, ElementId, Hsla, Role, SharedString, Stateful, div,
	prelude::*, px, rgb,
};

use super::show::serif;
use crate::text::harness as text;

pub fn area_icon(area: Area) -> IconName {
	match area {
		Area::Interface => IconName::Palette,
		Area::Code => IconName::Code,
		Area::Reading => IconName::Book,
		Area::Data => IconName::Data,
		Area::Tests => IconName::Flask,
		Area::Security => IconName::Lock,
	}
}

/// The icon of a guardrail out of its kind. The ones that Astreo brings have their own.
pub fn guardrail_icon(guardrail: &Guardrail) -> IconName {
	match guardrail.name {
		Name::Starting(Starting::Copy) => IconName::Branch,
		Name::Starting(Starting::Keys) => IconName::Key,
		Name::Starting(Starting::Leaving) => IconName::Open,
		Name::Own(_) => area_icon(guardrail.area),
	}
}

/// A line inside the edge of a box.
pub fn edge(color: Hsla, width: f32) -> Vec<BoxShadow> {
	vec![
		BoxShadow::new(px(0.), px(0.), color)
			.spread_radius(px(width))
			.inset(),
	]
}

/// The box around rows that lead somewhere.
pub fn rows(rows: impl IntoIterator<Item = Div>, cx: &App) -> Div {
	let theme = cx.theme();
	div()
		.flex()
		.flex_col()
		.rounded(px(14.))
		.bg(theme.card)
		.shadow(edge(theme.line_1, 1.))
		.overflow_hidden()
		.children(
			rows.into_iter().enumerate().map(|(at, row)| {
				row.when(at > 0, |row| row.border_t_1().border_color(theme.line_1))
			}),
		)
}

/// What a row shares with the others: all of it can be clicked, or opened with the keyboard.
pub fn row(id: impl Into<ElementId>, name: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
	let theme = cx.theme();
	div()
		.id(id)
		.role(Role::Button)
		.aria_label(name.into())
		.tab_index(0)
		.w_full()
		.flex()
		.items_center()
		.gap(px(12.))
		.h(px(50.))
		.pl(px(14.))
		.pr(px(12.))
		.type_size(14., 20.)
		.hover(|style| style.bg(theme.fill_1))
		// As round as the box, which would cut the corners of the first and the last.
		.focus_visible(|style| style.rounded(px(14.)).shadow(edge(theme.accent, 2.)))
}

/// The place of what starts a row.
pub fn row_start(start: impl IntoElement) -> Div {
	div()
		.flex_none()
		.w(px(22.))
		.flex()
		.justify_center()
		.child(start)
}

/// What sits at the right of a row, in order.
pub fn row_end() -> Div {
	div()
		.ml_auto()
		.flex_none()
		.flex()
		.items_center()
		.gap(px(12.))
}

/// The person has not seen it yet.
pub fn new_dot(cx: &App) -> impl IntoElement + use<> {
	dot(cx.theme().accent, 7.)
		.id("new")
		.role(Role::Image)
		.aria_label(text::new(cx))
}

/// A word about a guardrail, as quiet as the time of a task.
pub fn note(text: impl Into<SharedString>, cx: &App) -> Div {
	div()
		.flex_none()
		.text_size(px(12.))
		.tabular()
		.text_color(cx.theme().text_3)
		.child(text.into())
}

/// The fewest words or drawings that say what a guardrail holds to, for the end of its row.
pub fn summary(guardrail: &Guardrail, cx: &App) -> Option<AnyElement> {
	const MOST: usize = 6;
	let theme = cx.theme();
	let drawn = match guardrail.show.as_ref() {
		Some(Show::Colors(swatches)) => Some(
			div()
				.flex()
				.children(swatches.iter().take(MOST).enumerate().map(|(at, swatch)| {
					div()
						.size(px(14.))
						.when(at > 0, |circle| circle.ml(px(-3.)))
						.rounded_full()
						.bg(rgb(swatch.color))
						.shadow(vec![
							BoxShadow::new(px(0.), px(0.), theme.line_3).spread_radius(px(2.)),
							BoxShadow::new(px(0.), px(0.), theme.card).spread_radius(px(1.5)),
						])
				}))
				.into_any_element(),
		),
		Some(Show::Letter { font, sizes }) => Some(
			div()
				.flex()
				.items_baseline()
				.gap(px(4.))
				.font(serif(font))
				.text_color(theme.text_1)
				.children(sizes.iter().take(MOST).map(|size| {
					let size = f32::from(*size).min(26.);
					div().type_size(size, 16.).child("A")
				}))
				.into_any_element(),
		),
		Some(Show::Width { pixels, .. }) => {
			Some(note(format!("{pixels} px"), cx).into_any_element())
		}
		Some(Show::Keyboard { .. }) | None => None,
	};
	let now = || {
		let now = guardrail.now.clone()?;
		Some(note(now, cx).into_any_element())
	};
	drawn.or_else(now)
}

/// A guardrail in a conversation, where it was made.
pub fn made(area: Area, name: &str, tried: bool, cx: &App) -> Div {
	let theme = cx.theme();
	div()
		.w_full()
		.max_w(px(680.))
		.min_h(px(42.))
		.flex()
		.items_center()
		.gap(px(11.))
		.px(px(14.))
		.py(px(9.))
		.rounded(px(10.))
		.bg(theme.card)
		.shadow(edge(theme.line_1, 1.))
		.child(icon(area_icon(area)).size(15.).color(theme.text_2))
		.child(
			div()
				.flex_1()
				.min_w_0()
				.type_size(14., 19.)
				.child(name.to_owned()),
		)
		.when(tried, |card| {
			card.child(
				div()
					.flex_none()
					.flex()
					.items_center()
					.gap(px(6.))
					.text_size(px(12.))
					.text_color(theme.text_2)
					.child(icon(IconName::Check).size(13.).color(theme.ok))
					.child(text::tried(cx)),
			)
		})
}
