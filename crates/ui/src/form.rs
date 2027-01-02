//! What a page of settings is made of: groups of rows, and the controls at the end of each.

use std::{rc::Rc, time::Duration};

use gpui::{
	Animation, AnimationExt, AnyElement, App, Div, ElementId, IntoElement, KeyDownEvent,
	ParentElement, RenderOnce, Role, SharedString, Stateful, Styled, Window, accesskit::Toggled,
	div, ease_out_quint, prelude::*, px, svg, white,
};
use smallvec::SmallVec;

use crate::{
	ActiveTheme, HintSide, IconName, Menu, TextExt, assets::ShapeName, button::focus,
	controls::choices_in_sight, hint, icon, menu, shape::edge, spot,
};

/// A group of a page, under its name.
#[derive(IntoElement)]
pub struct Section {
	title: SharedString,
	note: Option<SharedString>,
	children: SmallVec<[AnyElement; 1]>,
}

pub fn section(title: impl Into<SharedString>) -> Section {
	Section {
		title: title.into(),
		note: None,
		children: SmallVec::new(),
	}
}

impl Section {
	/// A few quiet words at the other end of the name.
	pub fn note(mut self, note: impl Into<SharedString>) -> Self {
		self.note = Some(note.into());
		self
	}
}

impl ParentElement for Section {
	fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
		self.children.extend(elements);
	}
}

impl RenderOnce for Section {
	fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
		div()
			.flex_none()
			.flex()
			.flex_col()
			.child(
				div()
					.relative()
					.flex()
					.items_baseline()
					// The lines of the note are a little taller than the ones of the name.
					.when(self.note.is_some(), |head| head.h(px(16.5)))
					.mb(px(7.))
					.ml(px(2.))
					.child(spot(self.title.clone()).inset(-4.))
					.child(
						div()
							.flex_1()
							.type_size(13., 16.)
							.weight(600.)
							.child(self.title),
					)
					.children(self.note.map(|note| {
						div()
							.flex_none()
							.small()
							.text_color(cx.theme().text_3)
							.child(note)
					})),
			)
			.children(self.children)
	}
}

/// A box of rows with a line between them.
#[derive(IntoElement)]
pub struct FormBox(Vec<AnyElement>);

pub fn form_box() -> FormBox {
	FormBox(Vec::new())
}

impl FormBox {
	/// The height of a row counts the line over it, as all have but the first.
	pub fn row(mut self, row: impl IntoElement + Styled + 'static) -> Self {
		let row = if self.0.is_empty() {
			row.into_any_element()
		} else {
			FormLine(row).into_any_element()
		};
		self.0.push(row);
		self
	}

	pub fn rows<R: IntoElement + Styled + 'static>(
		self,
		rows: impl IntoIterator<Item = R>,
	) -> Self {
		rows.into_iter().fold(self, Self::row)
	}
}

/// A row with the line over it, which needs the theme to be drawn.
#[derive(IntoElement)]
struct FormLine<R: IntoElement + Styled + 'static>(R);

impl<R: IntoElement + Styled + 'static> RenderOnce for FormLine<R> {
	fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
		self.0.border_t_1().border_color(cx.theme().line_1)
	}
}

impl RenderOnce for FormBox {
	fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
		let theme = cx.theme();
		div()
			.flex_none()
			.flex()
			.flex_col()
			.overflow_hidden()
			.rounded(px(10.))
			.bg(theme.card)
			.shadow(edge(theme.line_1))
			.children(self.0)
	}
}

/// A row of a [`form_box`]: what it is, and after it the control to change it.
pub fn form_row(label: impl Into<SharedString>) -> Div {
	let label = label.into();
	form_row_of(label.clone(), div().child(label))
}

/// The same with a second line under the name.
pub fn form_row_with(
	label: impl Into<SharedString>,
	note: impl Into<SharedString>,
	cx: &App,
) -> Div {
	let label = label.into();
	form_row_of(
		label.clone(),
		div().child(label).child(
			div()
				.mt(px(1.))
				.small()
				.text_color(cx.theme().text_3)
				.child(note.into()),
		),
	)
}

fn form_row_of(name: SharedString, label: Div) -> Div {
	div()
		.relative()
		.flex_none()
		.flex()
		.items_center()
		.gap(px(16.))
		.min_h(px(40.))
		.px(px(14.))
		.py(px(8.))
		.child(spot(name))
		.child(label.flex_1().min_w_0())
}

type OnSwitch = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// Something that is on or off.
#[derive(IntoElement)]
pub struct Switch {
	id: ElementId,
	name: SharedString,
	on: bool,
	on_change: OnSwitch,
}

/// `name` is what a screen reader says: in sight, the row has it.
pub fn switch(
	id: impl Into<ElementId>,
	name: impl Into<SharedString>,
	on: bool,
	on_change: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> Switch {
	Switch {
		id: id.into(),
		name: name.into(),
		on,
		on_change: Rc::new(on_change),
	}
}

/// How a switch was the last time it was drawn, to move its knob only when it changes.
struct Knob {
	on: bool,
	turns: usize,
}

const MOVES: Duration = Duration::from_millis(140);

impl RenderOnce for Switch {
	fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
		let theme = cx.theme();
		let on = self.on;
		let knob =
			window.use_keyed_state((self.id.clone(), "knob"), cx, |_, _| Knob { on, turns: 0 });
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
		let ball = if turns == 0 || cx.reduce_motion() {
			ball.into_any_element()
		} else {
			let (from, to) = (place(!on), place(on));
			ball.with_animation(
				("knob", turns),
				Animation::new(MOVES).with_easing(ease_out_quint()),
				move |ball, at| ball.left(px(from + (to - from) * at)),
			)
			.into_any_element()
		};
		let on_change = self.on_change;
		div()
			.id(self.id)
			.role(Role::Switch)
			.aria_label(self.name)
			.aria_toggled(toggled(on))
			.tab_index(0)
			.relative()
			.flex_none()
			.w(px(30.))
			.h(px(18.))
			.rounded(px(9.))
			.bg(if on { theme.accent_fill } else { theme.fill_3 })
			.focus_visible(|style| style.shadow(focus(theme.accent)))
			.child(ball)
			.on_click(move |_, window, cx| on_change(!on, window, cx))
	}
}

pub(crate) fn toggled(on: bool) -> Toggled {
	if on { Toggled::True } else { Toggled::False }
}

/// A box to tick among many, such as one for each row and each column.
pub fn checkbox(
	id: impl Into<ElementId>,
	name: impl Into<SharedString>,
	on: bool,
	on_change: impl Fn(bool, &mut Window, &mut App) + 'static,
	cx: &App,
) -> Stateful<Div> {
	let theme = cx.theme();
	let (shape, color) = if on {
		(ShapeName::Ticked, white())
	} else {
		(ShapeName::Unticked, theme.line_3)
	};
	div()
		.id(id)
		.role(Role::CheckBox)
		.aria_label(name)
		.aria_toggled(toggled(on))
		.tab_index(0)
		.flex_none()
		.flex()
		.items_center()
		.justify_center()
		.size(px(28.))
		.rounded(px(7.))
		.focus_visible(|style| style.shadow(focus(theme.accent)))
		.child(
			div()
				.size(px(18.))
				.rounded(px(5.5))
				.when(on, |square| square.bg(theme.accent_fill))
				.child(svg().path(shape.path()).size(px(18.)).text_color(color)),
		)
		.on_click(move |_, window, cx| on_change(!on, window, cx))
}

/// A choice among two or three, all in sight.
pub fn choice<T: Copy + PartialEq + 'static>(
	id: impl Into<ElementId>,
	name: impl Into<SharedString>,
	choices: impl IntoIterator<Item = (T, SharedString)>,
	chosen: T,
	on_choose: impl Fn(T, &mut Window, &mut App) + 'static,
	cx: &App,
) -> Stateful<Div> {
	let choices = choices
		.into_iter()
		.map(|(value, label)| (value, label, None));
	choices_in_sight(id, name, choices, chosen, on_choose, 10., cx).flex_none()
}

type OnStep = Box<dyn Fn(&mut Window, &mut App)>;

/// A number that goes up and down a step at a time.
#[derive(IntoElement)]
pub struct Stepper {
	id: ElementId,
	name: SharedString,
	value: SharedString,
	width: f32,
	less: (SharedString, Option<OnStep>),
	more: (SharedString, Option<OnStep>),
}

/// `less` and `more` are what a screen reader calls each button.
pub fn stepper(
	id: impl Into<ElementId>,
	name: impl Into<SharedString>,
	value: impl Into<SharedString>,
	(less, more): (impl Into<SharedString>, impl Into<SharedString>),
) -> Stepper {
	Stepper {
		id: id.into(),
		name: name.into(),
		value: value.into(),
		width: 34.,
		less: (less.into(), None),
		more: (more.into(), None),
	}
}

impl Stepper {
	/// The room for the value. Without it, 34.
	pub fn width(mut self, width: f32) -> Self {
		self.width = width;
		self
	}

	/// Without it, it is already the least.
	pub fn less(mut self, on_click: impl Fn(&mut Window, &mut App) + 'static) -> Self {
		self.less.1 = Some(Box::new(on_click));
		self
	}

	/// Without it, it is already the most.
	pub fn more(mut self, on_click: impl Fn(&mut Window, &mut App) + 'static) -> Self {
		self.more.1 = Some(Box::new(on_click));
		self
	}
}

impl RenderOnce for Stepper {
	fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
		let theme = cx.theme();
		let step = |id: &'static str, drawing, (name, on_click): (SharedString, Option<OnStep>)| {
			div()
				.id(id)
				.role(Role::Button)
				.aria_label(name)
				.flex()
				.items_center()
				.justify_center()
				.size(px(26.))
				.rounded(px(7.))
				.text_color(theme.text_2)
				.child(icon(drawing).size(12.))
				.map(|step| match on_click {
					Some(on_click) => step
						.tab_index(0)
						.hover(|style| style.bg(theme.fill_2).text_color(theme.text_1))
						.focus_visible(|style| style.shadow(focus(theme.accent)))
						.on_click(move |_, window, cx| on_click(window, cx)),
					None => step.opacity(0.4),
				})
		};
		div()
			.id(self.id)
			.role(Role::Group)
			.aria_label(self.name)
			.flex_none()
			.flex()
			.items_center()
			.h(px(26.))
			.rounded(px(7.))
			.bg(theme.fill_2)
			.child(step("less", IconName::Minus, self.less))
			.child(
				div()
					.min_w(px(self.width))
					.text_center()
					.tabular()
					.whitespace_nowrap()
					.child(self.value),
			)
			.child(step("more", IconName::Plus, self.more))
	}
}

/// What is in sight of a [`select`]: the choice made, with its mark if it has one.
pub fn select_face(
	start: Option<AnyElement>,
	label: impl Into<SharedString>,
	open: bool,
	cx: &App,
) -> Div {
	let theme = cx.theme();
	div()
		.flex_none()
		.flex()
		.items_center()
		.gap(px(7.))
		.h(px(26.))
		.pl(px(10.))
		.pr(px(8.))
		.rounded(px(7.))
		.bg(if open { theme.fill_3 } else { theme.fill_2 })
		.hover(|style| style.bg(theme.fill_3))
		.text_color(theme.text_1)
		.children(start)
		.child(div().flex_1().whitespace_nowrap().child(label.into()))
		.child(icon(IconName::ChevronDown).size(12.).color(theme.text_3))
}

/// A choice among many, of which only the one made is in sight.
pub fn select(
	id: impl Into<ElementId>,
	name: impl Into<SharedString>,
	label: impl Into<SharedString>,
	cx: &App,
) -> Menu {
	let label = label.into();
	menu(id, name, select_face(None, label.clone(), false, cx))
		.trigger_when_open(select_face(None, label, true, cx))
		.roomy()
		.place(HintSide::Below, crate::HintAlign::Right)
}

/// How much of something, as bars that grow. The name of the level shows over them.
#[derive(IntoElement)]
pub struct LevelBars {
	id: ElementId,
	name: SharedString,
	level: usize,
	levels: Vec<SharedString>,
	on_choose: Rc<dyn Fn(usize, &mut Window, &mut App)>,
}

/// `level` counts from 0, as `levels`, which has the name of each.
pub fn level_bars(
	id: impl Into<ElementId>,
	name: impl Into<SharedString>,
	level: usize,
	levels: impl IntoIterator<Item = SharedString>,
	on_choose: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> LevelBars {
	LevelBars {
		id: id.into(),
		name: name.into(),
		level,
		levels: levels.into_iter().collect(),
		on_choose: Rc::new(on_choose),
	}
}

impl RenderOnce for LevelBars {
	fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
		const BAR: &str = "level";
		let theme = cx.theme();
		let (level, last) = (self.level, self.levels.len().saturating_sub(1));
		let name = self.levels.get(level).cloned().unwrap_or_default();
		let by_key = self.on_choose.clone();
		let bars = self.levels.into_iter().enumerate().map(|(ix, name)| {
			let on_choose = self.on_choose.clone();
			div()
				.id(ix)
				.role(Role::RadioButton)
				.aria_label(name)
				.aria_toggled(toggled(ix == level))
				.group(BAR)
				.flex()
				.items_end()
				.w(px(9.))
				.h(px(28.))
				.px(px(2.))
				.pb(px(5.))
				.child(
					div()
						.w(px(5.))
						.h(px(7. + 3. * ix as f32))
						.rounded(px(1.5))
						.bg(if ix <= level {
							theme.text_1
						} else {
							theme.fill_3
						})
						.group_hover(BAR, |style| style.bg(theme.accent)),
				)
				.on_click(move |_, window, cx| on_choose(ix, window, cx))
		});
		let bars = div()
			.id("bars")
			.role(Role::RadioGroup)
			.aria_label(self.name)
			.tab_index(0)
			.flex()
			.items_end()
			.h(px(28.))
			.rounded(px(7.))
			.focus_visible(|style| style.shadow(focus(theme.accent)))
			.on_key_down(move |event: &KeyDownEvent, window, cx| {
				let to = match event.keystroke.key.as_str() {
					"left" | "down" => level.saturating_sub(1),
					"right" | "up" => (level + 1).min(last),
					"home" => 0,
					"end" => last,
					_ => return,
				};
				cx.stop_propagation();
				if to != level {
					by_key(to, window, cx);
				}
			})
			.children(bars);
		hint(self.id, name).side(HintSide::Above).child(bars)
	}
}

/// A key as it is on the keyboard.
pub fn keycap(key: impl Into<SharedString>, cx: &App) -> Div {
	let theme = cx.theme();
	div()
		.flex_none()
		.flex()
		.justify_center()
		.min_w(px(22.))
		.h(px(22.))
		.px(px(6.))
		.rounded(px(6.))
		.bg(theme.fill_2)
		.shadow(edge(theme.line_1))
		.text_color(theme.text_1)
		.type_size(12., 22.)
		.whitespace_nowrap()
		.child(key.into())
}

/// How much of something is taken, from 0 to 1.
pub fn meter(part: f32, cx: &App) -> Div {
	let theme = cx.theme();
	div()
		.flex_none()
		.h(px(4.))
		.rounded(px(2.))
		.overflow_hidden()
		.bg(theme.fill_3)
		.child(
			div()
				.h_full()
				.w(gpui::relative(part.clamp(0., 1.)))
				.rounded(px(2.))
				.bg(theme.text_2),
		)
}
