//! What the steps of the welcome are made of.

use std::{f32::consts::TAU, rc::Rc, time::Duration};

use astreo_ui::{
	ActiveTheme, AgentMark, BotColor, BotShape, Button, ButtonKind, IconName, Piece, TextExt,
	agent_mark, bot, button, card, edge, icon_button, rich,
};
use gpui::{
	Animation, AnimationExt, AnyElement, App, BoxShadow, Div, ElementId, Hsla, PathBuilder, Role,
	SharedString, Toggled, Window, canvas, div, point, prelude::*, px, white,
};

use super::motion::arrive;
use crate::text::welcome as text;

const WIDTH: f32 = 560.;
/// The colour of Ayudante, who asks.
pub const AYUDANTE: BotColor = BotColor::LAVENDER;

/// Where a step is among the others.
#[derive(Clone, Copy)]
pub struct Place {
	pub at: usize,
	pub of: usize,
}

/// A step: who asks, the question, its box and its foot. With `top` it hangs from there, for one
/// that grows while it is in sight.
pub fn step(
	top: Option<f32>,
	question: impl IntoElement,
	body: impl IntoElement,
	foot: impl IntoElement,
	cx: &App,
) -> Div {
	div()
		.size_full()
		.flex()
		.flex_col()
		.items_center()
		.bg(cx.theme().page)
		.text_color(cx.theme().text_1)
		.sans()
		.map(|page| match top {
			Some(top) => page.pt(px(top)),
			None => page.justify_center(),
		})
		.child(
			div()
				.flex_none()
				.w(px(WIDTH))
				.flex()
				.flex_col()
				.child(bot("ayudante", BotShape::Ball, AYUDANTE, 52.))
				.child(div().mt(px(24.)).mb(px(22.)).child(question))
				.child(body)
				.child(foot),
		)
}

pub fn question(title: impl Into<SharedString>, detail: Option<&'static str>, cx: &App) -> Div {
	let title = title.into();
	div()
		.child(
			div()
				.id("question")
				.role(Role::Heading)
				.aria_label(title.clone())
				.type_size(28., 34.)
				.weight(600.)
				.letter_spacing(-0.02)
				.child(title),
		)
		.children(detail.map(|detail| {
			div()
				.mt(px(6.))
				.type_size(15., 21.)
				.text_color(cx.theme().text_2)
				.child(detail)
		}))
}

/// The box with a row for each program.
pub fn rows(cx: &App) -> Div {
	card(cx)
		.rounded(px(16.))
		.overflow_hidden()
		.flex()
		.flex_col()
}

/// A program, its folder and what there is to say of it at the end.
pub fn row(
	first: bool,
	mark: AgentMark,
	name: &'static str,
	folder: &'static str,
	end: impl IntoElement,
	cx: &App,
) -> Div {
	let theme = cx.theme();
	div()
		.flex_none()
		.flex()
		.items_center()
		.gap(px(14.))
		.h(px(74.))
		.pl(px(16.))
		.pr(px(18.))
		.when(!first, |row| {
			row.h(px(75.)).border_t_1().border_color(theme.line_1)
		})
		.child(mark_tile(mark, 40., cx))
		.child(
			div()
				.flex_1()
				.min_w_0()
				.child(div().type_size(15., 20.).weight(550.).child(name))
				.child(
					div()
						.mt(px(2.))
						.mono()
						.type_size(12.5, 16.)
						.text_color(theme.text_3)
						.truncate()
						.child(folder),
				),
		)
		.child(end)
}

pub fn mark_tile(mark: AgentMark, size: f32, cx: &App) -> Div {
	let theme = cx.theme();
	card(cx)
		.flex_none()
		.flex()
		.items_center()
		.justify_center()
		.size(px(size))
		.rounded(px(11.))
		.bg(theme.fill_2)
		.child(agent_mark(mark, 20., false, cx))
}

/// How far the person is, and what they can do. One step alone does not count itself.
pub fn foot(place: Place, buttons: impl IntoElement, cx: &App) -> Div {
	let theme = cx.theme();
	let dashes = (0..place.of).map(|dash| {
		div()
			.w(px(22.))
			.h(px(3.))
			.rounded(px(1.5))
			.bg(if dash < place.at {
				theme.accent
			} else {
				theme.fill_3
			})
	});
	let said = text::step_of(place.at, place.of, cx);
	div()
		.flex_none()
		.flex()
		.items_center()
		.h(px(40.))
		.mt(px(30.))
		.when(place.of > 1, |foot| {
			foot.child(div().flex().gap(px(5.)).children(dashes)).child(
				div()
					.ml(px(14.))
					.tabular()
					.text_color(theme.text_3)
					.child(said),
			)
		})
		.child(div().flex_1())
		.child(buttons)
}

pub fn step_button(
	id: impl Into<ElementId>,
	label: impl Into<SharedString>,
	kind: ButtonKind,
) -> Button {
	let button = button(id, label)
		.kind(kind)
		.height(40.)
		.padding(20.)
		.corner(11.);
	if kind == ButtonKind::Main {
		button.enter()
	} else {
		button
	}
}

/// What to type in a terminal, with a button that copies it.
pub struct Order {
	pub title: SharedString,
	pub line: Vec<Piece>,
	pub copied: bool,
	pub copy: Rc<dyn Fn(&mut Window, &mut App)>,
}

pub fn order(id: &'static str, order: Order, cx: &App) -> Div {
	div()
		.flex()
		.flex_col()
		.justify_center()
		.h_full()
		.px(px(22.))
		.child(div().type_size(15., 21.).weight(550.).child(order.title))
		.child(copied_line(id, order.line, order.copied, order.copy, cx))
}

pub fn copied_line(
	id: &'static str,
	line: Vec<Piece>,
	copied: bool,
	copy: Rc<dyn Fn(&mut Window, &mut App)>,
	cx: &App,
) -> Div {
	let theme = cx.theme();
	let (icon, name) = if copied {
		(IconName::Check, text::copied(cx))
	} else {
		(IconName::Copy, text::copy(cx))
	};
	div()
		.flex()
		.items_center()
		.gap(px(8.))
		.h(px(44.))
		.mt(px(12.))
		.pl(px(16.))
		.pr(px(6.))
		.rounded(px(11.))
		.bg(theme.page)
		.shadow(edge(theme.line_2))
		.mono()
		.type_size(14., 20.)
		.child(div().flex_1().min_w_0().truncate().child(rich(line)))
		.child(
			icon_button(id, icon, name)
				.size(32., 15.)
				.on_click(move |_, window, cx| copy(window, cx)),
		)
}

/// Where the buttons of a foot go.
pub fn buttons() -> Div {
	div().flex().gap(px(8.))
}

/// Comes in from a little below, once.
pub fn arrives(id: impl Into<ElementId>, what: Div) -> AnyElement {
	what.relative()
		.with_animation(
			id,
			Animation::new(Duration::from_millis(400)).with_easing(arrive),
			|what, at| what.opacity(at).top(px(6. * (1. - at))),
		)
		.into_any_element()
}

/// Turns while something outside of Astreo has to happen.
pub fn spinner(id: impl Into<ElementId>, cx: &App) -> AnyElement {
	const SIZE: f32 = 13.;
	const LINE: f32 = 1.5;
	let (ring, top) = (cx.theme().line_3, cx.theme().text_1);
	let arc = |from: f32,
	           to: f32,
	           color: Hsla,
	           origin: gpui::Point<gpui::Pixels>,
	           window: &mut Window| {
		let middle = SIZE / 2.;
		let radius = middle - LINE / 2.;
		let at = |angle: f32| {
			origin
				+ point(
					px(middle + radius * angle.cos()),
					px(middle + radius * angle.sin()),
				)
		};
		let mut path = PathBuilder::stroke(px(LINE));
		path.move_to(at(from));
		// A curve says nothing of the way round when its ends are opposite, so it goes in two.
		for end in [(from + to) / 2., to] {
			path.arc_to(point(px(radius), px(radius)), px(0.), false, true, at(end));
		}
		if let Ok(path) = path.build() {
			window.paint_path(path, color);
		}
	};
	div()
		.flex_none()
		.size(px(SIZE))
		.with_animation(
			id,
			Animation::new(Duration::from_millis(800)).repeat(),
			move |spinner, turned| {
				spinner.child(
					canvas(
						|_, _, _| {},
						move |bounds, _, window, _| {
							let start = TAU * (turned - 0.375);
							arc(start, start + TAU / 4., top, bounds.origin, window);
							arc(start + TAU / 4., start + TAU, ring, bounds.origin, window);
						},
					)
					.size_full(),
				)
			},
		)
		.into_any_element()
}

/// How a switch was the last time it was drawn, to move its knob only when it changes.
struct Knob {
	on: bool,
	turns: usize,
}

/// Something that is on or off. `name` is what a screen reader says: in sight, the row has it.
pub fn switch(
	id: impl Into<ElementId>,
	name: impl Into<SharedString>,
	on: bool,
	change: impl Fn(bool, &mut Window, &mut App) + 'static,
	window: &mut Window,
	cx: &mut App,
) -> impl IntoElement {
	let theme = cx.theme();
	let (fill, accent) = (
		if on { theme.accent_fill } else { theme.fill_3 },
		theme.accent,
	);
	let id = id.into();
	let knob = window.use_keyed_state((id.clone(), "knob"), cx, |_, _| Knob { on, turns: 0 });
	let turns = knob.update(cx, |knob, _| {
		if std::mem::replace(&mut knob.on, on) != on {
			knob.turns += 1;
		}
		knob.turns
	});
	let place = |on: bool| if on { 14. } else { 2. };
	let ball = div()
		.absolute()
		.top(px(2.))
		.left(px(place(on)))
		.size(px(14.))
		.rounded_full()
		.bg(white());
	let ball = if turns == 0 {
		ball.into_any_element()
	} else {
		let (from, to) = (place(!on), place(on));
		ball.with_animation(
			("knob", turns),
			Animation::new(Duration::from_millis(160)).with_easing(gpui::ease_out_quint()),
			move |ball, at| ball.left(px(from + (to - from) * at)),
		)
		.into_any_element()
	};
	div()
		.id(id)
		.role(Role::Switch)
		.aria_label(name)
		.aria_toggled(if on { Toggled::True } else { Toggled::False })
		.tab_index(0)
		.relative()
		.flex_none()
		.w(px(30.))
		.h(px(18.))
		.rounded(px(9.))
		.bg(fill)
		.focus_visible(|style| {
			style.shadow(vec![
				BoxShadow::new(px(0.), px(0.), accent).spread_radius(px(2.)),
			])
		})
		.child(ball)
		.on_click(move |_, window, cx| change(!on, window, cx))
}
