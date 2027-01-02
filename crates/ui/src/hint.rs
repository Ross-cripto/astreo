use gpui::{
	AnyElement, App, ElementId, Global, Hsla, IntoElement, ParentElement, RenderOnce, SharedString,
	Window, deferred, div, prelude::*, px,
};
use smallvec::SmallVec;

use crate::{ActiveTheme, TextExt, float};

/// Where the name sits over what it names.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HintSide {
	Above,
	#[default]
	Below,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HintAlign {
	Left,
	#[default]
	Center,
	Right,
}

/// The name that shows without the pointer, to compare a screen with its drawing.
pub struct ShownHint(pub ElementId);

impl Global for ShownHint {}

pub(crate) fn is_shown(id: &ElementId, cx: &App) -> bool {
	cx.try_global::<ShownHint>()
		.is_some_and(|shown| shown.0 == *id)
}

/// Shows the name of what it wraps while the pointer is over it, with its key beside it.
#[derive(IntoElement)]
pub struct Hint {
	id: ElementId,
	name: SharedString,
	key: Option<SharedString>,
	note: Option<SharedString>,
	count: Option<(SharedString, Hsla)>,
	says: Option<SharedString>,
	side: HintSide,
	align: HintAlign,
	column: Option<f32>,
	children: SmallVec<[AnyElement; 1]>,
}

pub fn hint(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Hint {
	Hint {
		id: id.into(),
		name: name.into(),
		key: None,
		note: None,
		count: None,
		says: None,
		side: HintSide::default(),
		align: HintAlign::default(),
		column: None,
		children: SmallVec::new(),
	}
}

impl Hint {
	pub fn key(mut self, key: impl Into<SharedString>) -> Self {
		self.key = Some(key.into());
		self
	}

	/// A few quiet words after the name.
	pub fn note(mut self, note: impl Into<SharedString>) -> Self {
		self.note = Some(note.into());
		self
	}

	/// Whole sentences under the name, in as many lines as they take.
	pub fn says(mut self, says: impl Into<SharedString>) -> Self {
		self.says = Some(says.into());
		self
	}

	/// How many things wait there, in its colour.
	pub fn count(mut self, count: impl Into<SharedString>, color: Hsla) -> Self {
		self.count = Some((count.into(), color));
		self
	}

	pub fn side(mut self, side: HintSide) -> Self {
		self.side = side;
		self
	}

	pub fn align(mut self, align: HintAlign) -> Self {
		self.align = align;
		self
	}

	/// It wraps a column of a chart, filled up to this height. It takes its part of the row, and
	/// its name stands over what is filled.
	pub fn column(mut self, filled: f32) -> Self {
		self.column = Some(filled);
		self
	}
}

impl ParentElement for Hint {
	fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
		self.children.extend(elements);
	}
}

impl RenderOnce for Hint {
	fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
		let theme = cx.theme();
		let hovered = window.use_keyed_state(self.id.clone(), cx, |_, _| false);
		let shown = *hovered.read(cx) || is_shown(&self.id, cx);
		let name = shown.then(|| {
			let label = float(cx)
				.flex_none()
				.flex()
				.map(|label| match self.says {
					Some(_) => label.flex_wrap().w(px(300.)).py(px(4.)),
					None => label.h(px(24.)).whitespace_nowrap(),
				})
				.px(px(8.))
				.rounded(px(6.))
				.sans()
				.type_size(12., 24.)
				.weight(500.)
				.text_color(theme.text_1)
				.child(self.name)
				.children(self.note.map(|note| {
					div()
						.ml(px(7.))
						.weight(400.)
						.text_color(theme.text_2)
						.child(note)
				}))
				.children(self.key.map(|key| {
					div()
						.ml(px(7.))
						.weight(400.)
						.text_color(theme.text_3)
						.child(key)
				}))
				.children(self.count.map(|(count, color)| {
					div().ml(px(7.)).weight(400.).text_color(color).child(count)
				}))
				.children(self.says.map(|says| {
					div()
						.w_full()
						.type_size(12., 17.)
						.weight(400.)
						.text_color(theme.text_2)
						.child(says)
				}));
			// A box without width, so a label wider than what it names stays centred on it.
			let place = div().absolute().flex().w_0();
			let place = match (self.column, self.side) {
				(Some(filled), _) => place.bottom(px(filled + 6.)),
				(None, HintSide::Above) => place.bottom_full().mb(px(6.)),
				(None, HintSide::Below) => place.top_full().mt(px(6.)),
			};
			let place = match self.align {
				HintAlign::Left => place.left_0().justify_start(),
				HintAlign::Center => place.left_1_2().justify_center(),
				HintAlign::Right => place.right_0().justify_end(),
			};
			deferred(place.child(label)).with_priority(1)
		});
		div()
			.id(self.id)
			.relative()
			.map(|hint| match self.column {
				Some(_) => hint.flex_1().min_w_0().h_full(),
				None => hint.flex_none(),
			})
			.on_hover(move |over, _, cx| {
				hovered.update(cx, |hovered, cx| {
					*hovered = *over;
					cx.notify();
				});
			})
			.children(self.children)
			.children(name)
	}
}
