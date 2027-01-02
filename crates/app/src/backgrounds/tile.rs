//! One picture to choose, as the galleries and the settings show it.

use std::{cell::RefCell, path::PathBuf, rc::Rc, sync::Arc, time::Duration};

use astreo_ui::{ActiveTheme, IconName, TextExt, icon};
use gpui::{
	Animation, AnimationExt, AnyElement, App, Bounds, ClickEvent, Context, ElementId, Entity,
	FocusHandle, IntoElement, Pixels, RenderImage, RenderOnce, Role, ScrollHandle, SharedString,
	Size, Task, Window, canvas, div, linear_color_stop, linear_gradient_stops, point, prelude::*,
	px, rgb, size, white,
};

use super::{
	behind::paint_image,
	catalog::{Drawing, Picture},
	develop::{Source, develop_lines, develop_small, stretched},
};
use crate::{far::Kept, text::backgrounds as text};

#[derive(Clone, PartialEq)]
pub enum Choice {
	None,
	Picture(&'static Picture),
	Photo,
}

impl Choice {
	pub fn name(&self) -> &'static str {
		match self {
			Self::None => text::NONE,
			Self::Picture(picture) => picture.name,
			Self::Photo => text::PHOTO,
		}
	}

	pub fn author(&self) -> Option<&'static str> {
		match self {
			Self::Picture(picture) => picture.author,
			_ => None,
		}
	}

	fn id(&self) -> &'static str {
		match self {
			Self::None => "none",
			Self::Picture(picture) => picture.id,
			Self::Photo => "photo",
		}
	}
}

/// The miniatures of a gallery that is open, and the place of the keyboard in each.
#[derive(Default)]
pub struct Thumbs {
	/// How big a tile is, in pixels of the screen.
	pub tile: (u32, u32),
	dark: bool,
	photo: Option<PathBuf>,
	ready: Vec<(Choice, Arc<RenderImage>)>,
	focus: RefCell<Vec<(Choice, FocusHandle)>>,
	developing: Vec<Task<()>>,
	/// Those made of lines that are on their way.
	drawing: Vec<(&'static Picture, Task<()>)>,
}

impl Thumbs {
	pub fn new(tile: (u32, u32)) -> Self {
		Self {
			tile,
			..Self::default()
		}
	}

	/// Makes ready the miniatures that are missing, out of the window's thread.
	pub fn follow(
		&mut self,
		choices: impl IntoIterator<Item = Choice>,
		photo: Option<PathBuf>,
		cx: &mut Context<Self>,
	) {
		let dark = cx.theme().is_dark;
		if dark != self.dark {
			self.dark = dark;
			self.clear();
		}
		if photo != self.photo {
			self.photo = photo;
			self.ready.retain(|(choice, _)| *choice != Choice::Photo);
		}
		for choice in choices {
			let source = match &choice {
				Choice::None => continue,
				// Its tile asks for it when it knows its pixels.
				Choice::Picture(picture) if picture.is_lines() => continue,
				Choice::Picture(picture) => Source::Picture(picture),
				Choice::Photo => match &self.photo {
					Some(path) => Source::Photo(Kept::new(path.clone(), cx)),
					None => continue,
				},
			};
			if self.ready.iter().any(|(ready, _)| *ready == choice) {
				continue;
			}
			let (tile, photo) = (self.tile, self.photo.clone());
			let svg = cx.svg_renderer();
			let small =
				cx.background_spawn(async move { develop_small(&source, tile, dark, &svg) });
			self.developing.push(cx.spawn(async move |this, cx| {
				// Without its miniature a tile still has its name.
				let Ok(small) = small.await else { return };
				this.update(cx, |this, cx| {
					let old = this.dark != dark || this.photo != photo;
					if !old && this.ready.iter().all(|(ready, _)| *ready != choice) {
						this.ready.push((choice, small));
						cx.notify();
					}
				})
				.ok();
			}));
		}
	}

	fn is_fit(&self, picture: &'static Picture, tile: (u32, u32)) -> bool {
		let choice = Choice::Picture(picture);
		self.ready.iter().any(|(ready, drawn)| {
			let size = drawn.size(0).map(|side| side.0 as u32);
			*ready == choice && (size.width, size.height) == tile
		})
	}

	/// Draws one again for other pixels. The old one shows until then, and while one is on its way
	/// no other starts: its tile asks again if it is no longer what it needs.
	fn draw(
		&mut self,
		picture: &'static Picture,
		tile: (u32, u32),
		exact: (f32, f32),
		cx: &mut Context<Self>,
	) {
		if self.drawing.iter().any(|(drawing, _)| *drawing == picture) {
			return;
		}
		let (dark, svg) = (self.dark, cx.svg_renderer());
		let drawn =
			cx.background_spawn(async move { develop_lines(picture, tile, exact, dark, &svg) });
		let task = cx.spawn(async move |this, cx| {
			let drawn = drawn.await;
			this.update(cx, |this, cx| {
				// This very task goes with it, so nothing can wait after this.
				this.drawing.retain(|(drawing, _)| *drawing != picture);
				let Ok(drawn) = drawn else { return };
				let choice = Choice::Picture(picture);
				this.ready.retain(|(ready, _)| *ready != choice);
				this.ready.push((choice, drawn));
				cx.notify();
			})
			.ok();
		});
		self.drawing.push((picture, task));
	}

	/// Lets go of every miniature, when the gallery is no longer seen.
	pub fn clear(&mut self) {
		self.ready.clear();
		self.developing.clear();
		self.drawing.clear();
	}

	pub fn focus(&self, choice: &Choice, cx: &App) -> FocusHandle {
		let mut known = self.focus.borrow_mut();
		if let Some((_, focus)) = known.iter().find(|(known, _)| known == choice) {
			return focus.clone();
		}
		let focus = cx.focus_handle().tab_stop(true);
		known.push((choice.clone(), focus.clone()));
		focus
	}

	pub fn tile(thumbs: &Entity<Self>, choice: Choice, chosen: &Choice, cx: &App) -> Tile {
		let this = thumbs.read(cx);
		let picture = this
			.ready
			.iter()
			.find(|(ready, _)| *ready == choice)
			.map(|(_, picture)| picture.clone());
		let lines = match choice {
			Choice::Picture(picture) if picture.is_lines() => Some(Lines {
				thumbs: thumbs.clone(),
				picture,
			}),
			_ => None,
		};
		let focus = this.focus(&choice, cx);
		Tile {
			picture,
			lines,
			focus: Some(focus),
			chosen: choice == *chosen,
			..tile(choice)
		}
	}
}

#[derive(IntoElement)]
pub struct Tile {
	choice: Choice,
	name: SharedString,
	picture: Option<Arc<RenderImage>>,
	lines: Option<Lines>,
	focus: Option<FocusHandle>,
	scroll: Option<ScrollHandle>,
	chosen: bool,
	signed: bool,
	in_settings: bool,
	exact: Option<Size<Pixels>>,
	radius: f32,
	on_click: Option<Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>>,
}

pub fn tile(choice: Choice) -> Tile {
	Tile {
		name: choice.name().into(),
		choice,
		picture: None,
		lines: None,
		focus: None,
		scroll: None,
		chosen: false,
		signed: false,
		in_settings: false,
		exact: None,
		radius: 7.,
		on_click: None,
	}
}

impl Tile {
	/// Says who made the picture, and shows all the words of a quote, while the pointer is over it.
	/// It measures `exact` before its edges go to whole pixels.
	pub fn signed(mut self, exact: Size<Pixels>) -> Self {
		self.signed = true;
		self.exact = Some(exact);
		self.radius = 8.;
		self
	}

	/// As the settings show it, with the name it has there: no picture is a cross, and the chosen
	/// one has the colour of what is in use.
	pub fn in_settings(mut self, name: impl Into<SharedString>) -> Self {
		self.in_settings = true;
		self.name = name.into();
		self.radius = 8.;
		self
	}

	/// When the keyboard comes to it, it is brought where it can be seen.
	pub fn revealed_in(mut self, scroll: &ScrollHandle) -> Self {
		self.scroll = Some(scroll.clone());
		self
	}

	pub fn on_click(
		mut self,
		on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
	) -> Self {
		self.on_click = Some(Rc::new(on_click));
		self
	}
}

const MOVES: Duration = Duration::from_millis(120);

fn ease_out(t: f32) -> f32 {
	1. - (1. - t).powi(2)
}

fn place_in(picture: &RenderImage, tile: Bounds<Pixels>, exact: Size<Pixels>) -> Bounds<Pixels> {
	let sides = |size: Size<Pixels>| (size.width.into(), size.height.into());
	let pixels = picture.size(0).map(|side| side.0.max(1) as f32);
	let picture = (pixels.width, pixels.height);
	let (width, height) = stretched(picture, sides(tile.size), sides(exact));
	Bounds::centered_at(tile.center(), size(px(width), px(height)))
}

/// What makes a drawing for the pixels of its tile, once it is known which they are.
#[derive(Clone)]
struct Lines {
	thumbs: Entity<Thumbs>,
	picture: &'static Picture,
}

impl Lines {
	fn fit(&self, tile: Size<Pixels>, exact: Size<Pixels>, window: &Window, cx: &mut App) {
		let scale = window.scale_factor();
		let pixels = |side: Pixels| f32::from(side) * scale;
		let tile = (
			pixels(tile.width).round() as u32,
			pixels(tile.height).round() as u32,
		);
		if tile.0 == 0 || tile.1 == 0 || self.thumbs.read(cx).is_fit(self.picture, tile) {
			return;
		}
		let exact = (pixels(exact.width), pixels(exact.height));
		let this = self.clone();
		cx.defer(move |cx| {
			this.thumbs
				.update(cx, |thumbs, cx| thumbs.draw(this.picture, tile, exact, cx));
		});
	}
}

/// Scrolls until a tile, or whatever has the keyboard, can be seen.
pub fn reveal(tile: Bounds<Pixels>, scroll: &ScrollHandle, window: &Window) {
	// With room for the ring around it.
	let (tile, view) = (tile.dilate(px(12.)), scroll.bounds());
	let moves = if tile.top() < view.top() {
		view.top() - tile.top()
	} else if tile.bottom() > view.bottom() {
		view.bottom() - tile.bottom()
	} else {
		return;
	};
	let before = scroll.offset();
	let y = (before.y + moves).clamp(-scroll.max_offset().y, px(0.));
	if y != before.y {
		scroll.set_offset(point(before.x, y));
		window.on_next_frame(|window, _| window.refresh());
	}
}

/// Whether the name shows, and whether it ever did: what was never there does not go away.
#[derive(Clone, Copy, Default, PartialEq)]
struct Named {
	now: bool,
	before: bool,
}

impl RenderOnce for Tile {
	fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
		let theme = cx.theme();
		let id = self.choice.id();
		let over = window.use_keyed_state((id, 0usize), cx, |_, _| false);
		let named = window.use_keyed_state((id, 1usize), cx, |_, _| Named::default());
		let focused = self
			.focus
			.as_ref()
			.is_some_and(|focus| focus.is_focused(window) && window.last_input_was_keyboard());
		let is_picture = self.choice != Choice::None;
		let show = is_picture && (*over.read(cx) || focused);
		let mut state = *named.read(cx);
		if state.now != show {
			state = Named {
				now: show,
				before: true,
			};
			// Asked for by this very frame, which already draws it.
			named.write(cx, state);
		}
		let moving = move |t: f32| if state.now { t } else { 1. - t };
		let animation = || Animation::new(MOVES).with_easing(ease_out);
		let is_quote = matches!(&self.choice, Choice::Picture(picture) if picture.look.drawing == Drawing::Words);
		let (exact, lines) = (self.exact, self.lines.clone());
		let scroll = self.scroll.clone().filter(|_| focused);
		let paint = move |picture: Option<Arc<RenderImage>>, up: f32| {
			let (lines, scroll) = (lines.clone(), scroll.clone());
			canvas(
				|_, _, _| {},
				move |bounds: Bounds<Pixels>, (), window, cx| {
					if let Some(scroll) = &scroll {
						reveal(bounds, scroll, window);
					}
					let exact = exact.unwrap_or(bounds.size);
					if let Some(lines) = &lines {
						lines.fit(bounds.size, exact, window, cx);
					}
					let Some(picture) = picture else { return };
					let mut place = match &lines {
						Some(_) => bounds,
						None => place_in(&picture, bounds, exact),
					};
					place.origin.y -= px(18.) * up;
					paint_image(place, &picture, window);
				},
			)
			.absolute()
			.inset_0()
		};
		let picture = self.picture.clone();
		let picture = if is_quote && self.signed && state.before {
			div()
				.absolute()
				.inset_0()
				.with_animation(("words", usize::from(state.now)), animation(), {
					move |place, t| place.child(paint(picture.clone(), moving(t)))
				})
				.into_any_element()
		} else {
			paint(picture, 0.).into_any_element()
		};
		let name = state.before.then(|| {
			self.name()
				.with_animation(("name", usize::from(state.now)), animation(), {
					move |name, t| name.opacity(moving(t))
				})
		});
		let ring = |out: f32, color| {
			div()
				.absolute()
				.top(px(-out))
				.bottom(px(-out))
				.left(px(-out))
				.right(px(-out))
				.rounded(px(self.radius + out))
				.border_2()
				.border_color(color)
		};
		let label: SharedString = match self.choice.author() {
			Some(author) => format!("{}, {author}", self.name).into(),
			None => self.name.clone(),
		};
		let ground = if is_quote && self.signed && theme.is_dark {
			rgb(0x14120f).into()
		} else if self.in_settings {
			theme.page
		} else {
			theme.pane
		};
		div()
			.id(id)
			.role(Role::RadioButton)
			.aria_label(label)
			.aria_selected(self.chosen)
			.when_some(self.focus.as_ref(), |tile, focus| tile.track_focus(focus))
			.relative()
			.size_full()
			.type_size(12., 16.)
			.weight(500.)
			.text_color(if self.signed {
				theme.text_1.opacity(0.9)
			} else if self.in_settings {
				theme.text_3
			} else {
				theme.text_2
			})
			.hover(|style| style.text_color(theme.text_1))
			.on_hover(move |now, _, cx| over.write(cx, *now))
			.child(
				div()
					.relative()
					.size_full()
					.overflow_hidden()
					.rounded(px(self.radius))
					.bg(ground)
					.flex()
					.items_center()
					.justify_center()
					.child(picture)
					.when(!is_picture, |tile| {
						if self.in_settings {
							tile.child(icon(IconName::Close).size(14.))
						} else {
							tile.child(self.name.clone())
						}
					})
					.child(
						div()
							.absolute()
							.inset_0()
							.rounded(px(self.radius))
							.when(!self.chosen, |line| {
								line.border_1().border_color(theme.line_2)
							}),
					)
					.children(name),
			)
			.when(self.chosen || focused, |tile| {
				let color = match (self.in_settings, focused, self.chosen) {
					(true, false, _) | (false, true, false) => theme.accent,
					_ => theme.text_1,
				};
				tile.child(ring(2., theme.pane)).child(ring(4., color))
			})
			.when_some(self.on_click, |tile, on_click| {
				tile.on_click(move |event, window, cx| on_click(event, window, cx))
			})
	}
}

impl Tile {
	/// The name over the foot of the picture, which is light or dark whatever the window is.
	fn name(&self) -> gpui::Div {
		let shade = gpui::Hsla::from(rgb(0x08080a));
		let fade = linear_gradient_stops(
			0.,
			&[
				linear_color_stop(shade.opacity(0.92), 0.52),
				linear_color_stop(shade.opacity(0.), 1.),
			],
		);
		div()
			.absolute()
			.left_0()
			.right_0()
			.bottom_0()
			.pt(px(16.))
			.px(px(8.))
			.pb(px(5.))
			.bg(fade)
			.type_size(12., 15.)
			.text_color(white())
			.child(div().truncate().child(self.name.clone()))
			.children(self.choice.author().filter(|_| self.signed).map(|author| {
				div()
					.truncate()
					.text_px(11.)
					.text_color(white().opacity(0.84))
					.child(author)
			}))
	}
}

/// A tile that does something instead of being chosen.
pub fn add_tile(
	label: &'static str,
	on_click: Option<impl Fn(&ClickEvent, &mut Window, &mut App) + 'static>,
	cx: &App,
) -> AnyElement {
	let theme = cx.theme();
	div()
		.id(ElementId::from("add-photo"))
		.role(Role::Button)
		.aria_label(label)
		.size_full()
		.flex()
		.items_center()
		.justify_center()
		.gap(px(6.))
		.rounded(px(8.))
		.border_1()
		.border_color(theme.line_2)
		.bg(theme.fill_2)
		.type_size(12., 16.)
		.weight(500.)
		.text_color(theme.text_1.opacity(0.9))
		.when_some(on_click, |tile, on_click| {
			tile.tab_index(0)
				.hover(|style| style.bg(theme.fill_3).text_color(theme.text_1))
				.focus_visible(|style| style.border_2().border_color(theme.accent))
				.child(icon(IconName::Plus).size(13.))
				.on_click(on_click)
		})
		.child(label)
		.into_any_element()
}
