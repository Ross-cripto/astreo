//! Goes to something by its name: it comes into sight and is lit for a moment.

use std::time::Duration;

use gpui::{
	Animation, AnimationExt, App, Bounds, Global, IntoElement, Pixels, RenderOnce, SharedString,
	Window, canvas, div, prelude::*, px,
};

use crate::ActiveTheme;

const LASTS: Duration = Duration::from_millis(1600);
/// The part of it that it takes to go away.
const FADES: f32 = 0.4;

struct Sought {
	name: SharedString,
	/// Tells it from the same one looked for again.
	serial: usize,
	/// Where it was drawn, until somebody goes there.
	at: Option<Bounds<Pixels>>,
	is_reached: bool,
}

#[derive(Default)]
struct Seeking {
	sought: Option<Sought>,
	serials: usize,
}

impl Global for Seeking {}

/// Lights what has this name, now or as soon as it is drawn.
pub fn seek(name: impl Into<SharedString>, cx: &mut App) {
	let seeking = cx.default_global::<Seeking>();
	seeking.serials += 1;
	let serial = seeking.serials;
	seeking.sought = Some(Sought {
		name: name.into(),
		serial,
		at: None,
		is_reached: false,
	});
	cx.refresh_windows();
	cx.spawn(async move |cx| {
		cx.background_executor().timer(LASTS).await;
		cx.update(|cx| {
			let sought = &mut cx.global_mut::<Seeking>().sought;
			if sought.take_if(|sought| sought.serial == serial).is_some() {
				cx.refresh_windows();
			}
		});
	})
	.detach();
}

/// What is looked for now.
pub fn sought(cx: &App) -> Option<SharedString> {
	let seeking = cx.try_global::<Seeking>()?;
	seeking.sought.as_ref().map(|sought| sought.name.clone())
}

/// Where it was drawn, only once, for whoever scrolls.
pub fn take_sought(cx: &mut App) -> Option<Bounds<Pixels>> {
	let sought = cx.try_global::<Seeking>()?.sought.as_ref()?;
	sought.at.filter(|_| !sought.is_reached)?;
	let sought = cx.global_mut::<Seeking>().sought.as_mut()?;
	sought.is_reached = true;
	sought.at
}

/// What is lit when somebody goes to `name`. It takes the whole of what it is in, which has to be
/// `relative`, without what `inset` leaves around it.
#[derive(IntoElement)]
pub struct Spot {
	name: SharedString,
	inset: f32,
}

pub fn spot(name: impl Into<SharedString>) -> Spot {
	Spot {
		name: name.into(),
		inset: 4.,
	}
}

impl Spot {
	pub fn inset(mut self, inset: f32) -> Self {
		self.inset = inset;
		self
	}
}

impl RenderOnce for Spot {
	fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
		let sought = cx.try_global::<Seeking>();
		let sought = sought.and_then(|seeking| seeking.sought.as_ref());
		let Some(sought) = sought.filter(|sought| sought.name == self.name) else {
			return gpui::Empty.into_any_element();
		};
		let id = ("spot", sought.serial);
		let here = canvas(
			|bounds, _, cx| {
				let seeking = cx.try_global::<Seeking>();
				let sought = seeking.and_then(|seeking| seeking.sought.as_ref());
				if sought.is_some_and(|sought| sought.at.is_none())
					&& let Some(sought) = &mut cx.global_mut::<Seeking>().sought
				{
					sought.at = Some(bounds);
				}
			},
			|_, (), _, _| {},
		);
		let light = div()
			.absolute()
			.inset(px(self.inset))
			.rounded(px(7.))
			.bg(cx.theme().accent_soft)
			.child(here.size_full());
		if cx.reduce_motion() {
			return light.into_any_element();
		}
		light
			.with_animation(id, Animation::new(LASTS), |light, at| {
				light.opacity(((1. - at) / FADES).min(1.))
			})
			.into_any_element()
	}
}
