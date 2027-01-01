//! Pointing at something of a page: what is under the pointer, outlined, and the note about it.

use std::{path::PathBuf, sync::Arc};

use astreo_engine::browser::{Page, Pointed, Spot};
use astreo_ui::{ActiveTheme, Field, FieldEvent, IconName, TextExt, field_area, float, icon};
use gpui::{
	App, Context, Div, Entity, EventEmitter, Pixels, Render, Role, Size, Subscription, Task,
	Window, div, prelude::*, px, white,
};

use crate::text::{browser as text, task};

const NOTE_WIDTH: f32 = 316.;
/// What a note of one line takes, to know if it fits below.
const NOTE_HEIGHT: f32 = 68.;
/// Between what was chosen and its note.
const GAP: f32 = 11.5;
/// The note starts this much before what it is about.
const BEFORE: f32 = 31.5;
const MARGIN: f32 = 12.;
/// The outline, and the air between it and what it surrounds.
const LINE: f32 = 2.;
const AIR: f32 = 3.;

pub(super) enum PointingEvent {
	Changed,
	Said(Arc<Pointed>, String),
	Left,
}

pub(super) struct Pointing {
	page: Arc<Page>,
	project: PathBuf,
	/// The size of what is seen of the page, in the window.
	ground: Size<Pixels>,
	zoom: f32,
	under: Option<Arc<Pointed>>,
	chosen: Option<Arc<Pointed>>,
	note: Option<(Entity<Field>, Subscription)>,
	picking: Option<Task<()>>,
}

impl EventEmitter<PointingEvent> for Pointing {}

impl Pointing {
	pub fn new(page: Arc<Page>, project: PathBuf, _: &mut Context<Self>) -> Self {
		Self {
			page,
			project,
			ground: Size::default(),
			zoom: 1.,
			under: None,
			chosen: None,
			note: None,
			picking: None,
		}
	}

	pub fn has_chosen(&self) -> bool {
		self.chosen.is_some()
	}

	pub fn set_ground(&mut self, ground: Size<Pixels>, zoom: f32, under: Option<Arc<Pointed>>) {
		(self.ground, self.zoom, self.under) = (ground, zoom, under);
	}

	pub fn look_at(&self, at: Option<Spot>) {
		if self.chosen.is_none() {
			self.page.point(at);
		}
	}

	/// Chooses what is there. Another press chooses another thing.
	pub fn pick(&mut self, at: Spot, window: &mut Window, cx: &mut Context<Self>) {
		let (page, project) = (self.page.clone(), self.project.clone());
		// It asks the browser several things and waits for them.
		let picked = cx
			.background_executor()
			.spawn(async move { page.pick(at, &project) });
		self.picking = Some(cx.spawn_in(window, async move |this, cx| {
			if let Some(pointed) = picked.await {
				// The page may have been left meanwhile.
				let _ = this.update_in(cx, |this, window, cx| {
					this.choose(Arc::new(pointed), window, cx);
				});
			}
		}));
	}

	pub fn choose(&mut self, pointed: Arc<Pointed>, window: &mut Window, cx: &mut Context<Self>) {
		self.page.point(None);
		self.chosen = Some(pointed);
		let field = match &self.note {
			Some((field, _)) => field.clone(),
			None => {
				let field = cx.new(|cx| {
					Field::new(window, cx)
						.placeholder(text::what_about_it(cx))
						.type_size(14., 20.)
						.rows(1, 6)
						.enter_sends()
				});
				let subscription = cx.subscribe(&field, |this, _, event, cx| match event {
					FieldEvent::Sent => this.say(cx),
					FieldEvent::Changed => cx.notify(),
					FieldEvent::Cancelled => cx.emit(PointingEvent::Left),
					_ => {}
				});
				self.note = Some((field.clone(), subscription));
				field
			}
		};
		let focus = gpui::Focusable::focus_handle(field.read(cx), cx);
		window.focus(&focus, cx);
		cx.emit(PointingEvent::Changed);
		cx.notify();
	}

	#[cfg(feature = "sample")]
	pub fn write(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
		if let Some((field, _)) = &self.note {
			field.update(cx, |field, cx| field.set_text(text, window, cx));
		}
	}

	fn say(&mut self, cx: &mut Context<Self>) {
		let (Some(pointed), Some((field, _))) = (&self.chosen, &self.note) else {
			return;
		};
		let text = field.read(cx).text().trim().to_owned();
		if !text.is_empty() {
			cx.emit(PointingEvent::Said(pointed.clone(), text));
		}
	}

	/// Left, top, width and height of something of the page, in the window.
	fn place(&self, pointed: &Pointed) -> [f32; 4] {
		let place = pointed.place;
		[place.x, place.y, place.width, place.height].map(|long| long as f32 * self.zoom)
	}

	fn outline(&self, pointed: &Pointed, cx: &App) -> Div {
		// Where its edges are painted, which is in whole pixels of the screen.
		let scale = self.page.scale();
		let edge = |at: f32| (at * scale).round() / scale;
		let [left, top, width, height] = self.place(pointed);
		let (width, height) = (
			edge(left + width) - edge(left),
			edge(top + height) - edge(top),
		);
		let (left, top) = (edge(left), edge(top));
		let out = LINE + AIR;
		div()
			.absolute()
			.left(px(left - out))
			.top(px(top - out))
			.w(px(width + 2. * out))
			.h(px(height + 2. * out))
			.rounded(px(pointed.radius as f32 * self.zoom + out))
			.border_2()
			.border_color(cx.theme().accent_fill)
	}

	/// How it is called, while nothing is chosen.
	fn name(&self, pointed: &Pointed, cx: &App) -> Div {
		const HEIGHT: f32 = 24.;
		let [left, top, _, height] = self.place(pointed);
		let out = LINE + AIR + 4.;
		let above = top - out - HEIGHT;
		let top = if above >= 0. {
			above
		} else {
			(top + height + out).min(f32::from(self.ground.height) - HEIGHT - 4.)
		};
		let room = (f32::from(self.ground.width) - 2. * MARGIN).max(0.);
		div()
			.absolute()
			.top(px(top))
			.left_0()
			.right_0()
			.px(px(MARGIN))
			.flex()
			.child(
				float(cx)
					.ml(px(
						(left - LINE - AIR - MARGIN).clamp(0., (room - 120.).max(0.))
					))
					.max_w(px(360.))
					.min_w_0()
					.h(px(HEIGHT))
					.px(px(8.))
					.rounded(px(6.))
					.sans()
					.type_size(12., HEIGHT)
					.weight(500.)
					.truncate()
					.text_color(cx.theme().text_1)
					.child(text::pointed(pointed, cx)),
			)
	}

	fn note(&self, pointed: &Pointed, field: &Entity<Field>, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let [left, top, _, height] = self.place(pointed);
		let (wide, tall) = (f32::from(self.ground.width), f32::from(self.ground.height));
		let width = NOTE_WIDTH.min(wide - 2. * MARGIN);
		let left = (left - BEFORE).clamp(MARGIN, (wide - width - MARGIN).max(MARGIN));
		let below = top + height + GAP;
		let above = top - GAP;
		let fits = below + NOTE_HEIGHT + MARGIN <= tall;
		let empty = field.read(cx).text().trim().is_empty();
		let note = float(cx).absolute().left(px(left)).w(px(width));
		let note = if fits {
			note.top(px(below))
		} else if above - NOTE_HEIGHT >= MARGIN {
			note.bottom(px(tall - above))
		} else {
			note.bottom(px(MARGIN))
		};
		note.occlude()
			.pt(px(10.))
			.pr(px(8.))
			.pb(px(8.))
			.pl(px(14.))
			.rounded(px(14.))
			.sans()
			.text_color(theme.text_1)
			.child(
				div()
					.type_size(12., 16.)
					.text_color(theme.text_3)
					.truncate()
					.child(text::pointed(pointed, cx)),
			)
			.child(
				div()
					.flex()
					.items_end()
					.gap(px(8.))
					.mt(px(3.))
					.child(
						field_area(field, cx)
							.flex_1()
							.min_w_0()
							.mb(px(4.))
							.type_size(14., 20.)
							.child(field.clone()),
					)
					.child(
						div()
							.id("say-it")
							.role(Role::Button)
							.aria_label(task::send(cx))
							.tab_index(0)
							.flex_none()
							.size(px(30.))
							.rounded_full()
							.flex()
							.items_center()
							.justify_center()
							.bg(theme.accent_fill)
							.text_color(white())
							.when(empty, |send| send.opacity(0.45))
							.when(!empty, |send| {
								send.hover(|style| style.bg(theme.accent_fill.opacity(0.9)))
							})
							.on_click(cx.listener(|this, _, _, cx| this.say(cx)))
							.child(icon(IconName::Enter).size(14.)),
					),
			)
	}
}

impl Render for Pointing {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let over = div().absolute().inset_0();
		match (self.chosen.clone(), self.note.as_ref(), self.under.clone()) {
			(Some(chosen), Some((field, _)), _) => {
				let field = field.clone();
				over.child(self.outline(&chosen, cx))
					.child(self.note(&chosen, &field, cx))
			}
			(_, _, Some(under)) => over
				.child(self.outline(&under, cx))
				.child(self.name(&under, cx)),
			_ => over,
		}
	}
}
