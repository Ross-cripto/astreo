use std::{rc::Rc, time::Duration};

use gpui::{
	Animation, AnimationExt, App, ElementId, IntoElement, RenderOnce, Role, SharedString, Toggled,
	Window, div, ease_out_quint, prelude::*, px, white,
};

use crate::{ActiveTheme, button::focus};

type OnChange = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// Something that is on or off and changes at once.
#[derive(IntoElement)]
pub struct Switch {
	id: ElementId,
	name: SharedString,
	on: bool,
	on_change: Option<OnChange>,
}

pub fn switch(id: impl Into<ElementId>, name: impl Into<SharedString>, on: bool) -> Switch {
	Switch {
		id: id.into(),
		name: name.into(),
		on,
		on_change: None,
	}
}

impl Switch {
	pub fn on_change(mut self, on_change: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
		self.on_change = Some(Rc::new(on_change));
		self
	}
}

const KNOB: f32 = 14.;
const EDGE: f32 = 2.;
const WIDTH: f32 = 30.;

impl RenderOnce for Switch {
	fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
		// It only slides when it changes, not when it comes into sight.
		let known = window.use_keyed_state((self.id.clone(), "knob"), cx, |_, _| (self.on, false));
		if known.read(cx).0 != self.on {
			known.update(cx, |known, _| *known = (self.on, true));
		}
		let slides = known.read(cx).1 && !cx.reduce_motion();
		let theme = cx.theme();
		let (on, on_change) = (self.on, self.on_change);
		let place = |on: bool| if on { WIDTH - KNOB - EDGE } else { EDGE };
		let knob = div()
			.absolute()
			.top(px(EDGE))
			.left(px(place(on)))
			.size(px(KNOB))
			.rounded_full()
			.bg(white());
		let knob = if slides {
			let (from, to) = (place(!on), place(on));
			let slide = Animation::new(Duration::from_millis(140)).with_easing(ease_out_quint());
			knob.with_animation(("slide", usize::from(on)), slide, move |knob, share| {
				knob.left(px(from + (to - from) * share))
			})
			.into_any_element()
		} else {
			knob.into_any_element()
		};
		div()
			.id(self.id)
			.role(Role::Switch)
			.aria_label(self.name)
			.aria_toggled(if on { Toggled::True } else { Toggled::False })
			.tab_index(0)
			.relative()
			.flex_none()
			.w(px(WIDTH))
			.h(px(KNOB + 2. * EDGE))
			.rounded(px(KNOB / 2. + EDGE))
			.bg(if on { theme.accent_fill } else { theme.fill_3 })
			.focus_visible(|style| style.shadow(focus(theme.accent)))
			.child(knob)
			.when_some(on_change, |switch, on_change| {
				switch.on_click(move |_, window, cx| {
					cx.stop_propagation();
					on_change(!on, window, cx);
				})
			})
	}
}
