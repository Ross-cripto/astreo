//! Every picture that can go behind the window.

use std::time::Duration;

use astreo_ui::{ActiveTheme, HintAlign, HintSide, IconName, TextExt, icon_button};
use gpui::{
	Animation, AnimationExt, AnyElement, ClickEvent, Context, Div, Entity, FocusHandle, Render,
	Role, ScrollHandle, Subscription, Window, div, prelude::*, px, size,
};

use crate::{
	AppState, Changed, Screen,
	actions::{CloseLayer, LAYER},
	backgrounds::{Choice, GALLERY, GROUPS, Thumbs, add_tile, sheet, walk},
	chrome::{panes, top_bar},
	text::backgrounds as text,
};

const TILE_SHAPE: f32 = 1.6;
const COLUMNS: u16 = 6;
/// A tile is not narrower than this, so its name fits.
const NARROWEST: f32 = 116.;
const NAMES: f32 = 104.;
const GAP: f32 = 12.;

pub struct BackgroundsScreen {
	state: Entity<AppState>,
	thumbs: Entity<Thumbs>,
	focus: FocusHandle,
	scroll: ScrollHandle,
	/// Where the keyboard goes back to.
	focus_before: Option<FocusHandle>,
	open: bool,
	/// Each time it opens, it appears.
	times: usize,
	_subscriptions: [Subscription; 2],
}

impl BackgroundsScreen {
	pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
		let thumbs = cx.new(|_| Thumbs::default());
		let subscriptions = [
			cx.subscribe_in(&state, window, |this, _, event, window, cx| match event {
				Changed::Screen => this.enter_or_leave(window, cx),
				Changed::Settings | Changed::Background if this.open => this.follow(cx),
				_ => {}
			}),
			cx.observe(&thumbs, |_, _, cx| cx.notify()),
		];
		let mut this = Self {
			state,
			thumbs,
			focus: cx.focus_handle(),
			scroll: ScrollHandle::new(),
			focus_before: None,
			open: false,
			times: 0,
			_subscriptions: subscriptions,
		};
		this.enter_or_leave(window, cx);
		this
	}

	fn enter_or_leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let open = self.state.read(cx).screen == Screen::Backgrounds;
		if open == self.open {
			return;
		}
		self.open = open;
		if open {
			self.times += 1;
			let (_, wide) = columns(self.state.read(cx).sidebar_open, window);
			let pixels = |side: f32| (side * window.scale_factor()).round() as u32;
			let tile = (pixels(wide), pixels(wide / TILE_SHAPE));
			self.thumbs.update(cx, |thumbs, _| thumbs.tile = tile);
			self.focus_before = window.focused(cx);
			let chosen = self.state.read(cx).background();
			let focus = self.thumbs.read(cx).focus(&chosen, cx);
			// After the window has put the keyboard where it goes by itself on every screen.
			window.defer(cx, move |window, cx| focus.focus(window, cx));
			self.follow(cx);
		} else {
			self.thumbs.update(cx, |thumbs, _| thumbs.clear());
			if let Some(focus) = self.focus_before.take() {
				focus.focus(window, cx);
			}
		}
	}

	fn follow(&mut self, cx: &mut Context<Self>) {
		let pictures = GROUPS.iter().flat_map(|group| group.pictures);
		let choices = pictures
			.map(Choice::Picture)
			.chain(std::iter::once(Choice::Photo));
		let photo = self.state.read(cx).settings.photo.clone();
		self.thumbs
			.update(cx, |thumbs, cx| thumbs.follow(choices, photo, cx));
		cx.notify();
	}

	fn close(&mut self, cx: &mut Context<Self>) {
		self.state
			.update(cx, |state, cx| state.leave_backgrounds(cx));
	}

	fn tile(&self, choice: Choice, wide: f32, cx: &mut Context<Self>) -> AnyElement {
		let chosen = self.state.read(cx).background();
		let on_click = {
			let choice = choice.clone();
			cx.listener(move |this, _, _, cx| {
				this.state.update(cx, |state, cx| {
					state.choose_background(choice.clone(), cx);
				});
			})
		};
		let tile = Thumbs::tile(&self.thumbs, choice, &chosen, cx);
		let exact = size(px(wide), px(wide / TILE_SHAPE));
		tile.signed(exact)
			.revealed_in(&self.scroll)
			.on_click(on_click)
			.into_any_element()
	}

	/// No picture, and the photo of the person.
	fn own(&self, wide: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
		let state = self.state.read(cx);
		let has_photo = state.settings.photo.is_some();
		let taking = state.behind.is_taking_photo();
		let label = match (taking, has_photo) {
			(true, _) => text::TAKING_PHOTO,
			(false, true) => text::ANOTHER_PHOTO,
			(false, false) => text::PHOTO,
		};
		let choose = cx.listener(|this, _: &ClickEvent, _, cx| {
			this.state.update(cx, |state, cx| state.choose_photo(cx));
		});
		let mut tiles = vec![self.tile(Choice::None, wide, cx)];
		if has_photo {
			tiles.push(self.tile(Choice::Photo, wide, cx));
		}
		tiles.push(add_tile(label, (!taking).then_some(choose), cx));
		tiles
	}
}

/// How many tiles fit in a row and how wide each is.
fn columns(sidebar_open: bool, window: &Window) -> (u16, f32) {
	let sidebar = if sidebar_open { 256. } else { 0. };
	// The margins of the window and of the gallery, and the names.
	let room = f32::from(window.viewport_size().width) - sidebar - 8. - 56. - NAMES;
	let count = ((room / (NARROWEST + GAP)) as u16).clamp(2, COLUMNS);
	(count, room / f32::from(count) - GAP)
}

/// A name at the left and its tiles in a row, or in more when the window is narrow.
fn row(name: Div, tiles: Vec<AnyElement>, columns: u16) -> Div {
	let tiles = tiles
		.into_iter()
		.map(|tile| div().w_full().aspect_ratio(TILE_SHAPE).child(tile));
	div()
		.flex_none()
		.flex()
		.items_start()
		.gap(px(GAP))
		.child(name.flex_none().w(px(NAMES)))
		.child(
			div()
				.flex_1()
				.min_w_0()
				.grid()
				.grid_cols(columns)
				.gap(px(GAP))
				.children(tiles),
		)
}

impl Render for BackgroundsScreen {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme();
		let (columns, wide) = columns(self.state.read(cx).sidebar_open, window);
		let own = row(
			div().type_size(16., 20.).weight(600.).child(text::TITLE),
			self.own(wide, cx),
			columns,
		);
		let groups: Vec<_> = GROUPS
			.iter()
			.map(|group| {
				let name = div()
					.type_size(13., 18.)
					.weight(500.)
					.text_color(theme.text_1.opacity(0.9))
					.child(group.name);
				let tiles = group
					.pictures
					.iter()
					.map(|picture| self.tile(Choice::Picture(picture), wide, cx))
					.collect();
				row(name, tiles, columns)
			})
			.collect();
		// Pictures go under the button once the gallery has moved.
		let moved = self.scroll.offset().y < px(0.);
		let gallery = div()
			.id("backgrounds")
			.key_context(LAYER)
			.track_focus(&self.focus)
			.role(Role::RadioGroup)
			.aria_label(text::TITLE)
			.relative()
			.flex_1()
			.min_w_0()
			.overflow_hidden()
			.rounded(px(12.))
			.on_action(cx.listener(|this, _: &CloseLayer, _, cx| this.close(cx)))
			.on_key_down(cx.listener(|this, event, window, cx| {
				walk(&this.focus, event, window, cx);
			}))
			.child(sheet(&self.state, GALLERY, 12., theme.pane, cx))
			.child(
				div()
					.id("backgrounds-scroll")
					.size_full()
					.overflow_y_scroll()
					.track_scroll(&self.scroll)
					.child(
						div()
							.min_h_full()
							.flex()
							.flex_col()
							.justify_between()
							.gap(px(18.))
							.px(px(28.))
							.py(px(24.))
							.child(own)
							.children(groups),
					),
			)
			.child(
				div()
					.absolute()
					.inset_0()
					.rounded(px(12.))
					.border_1()
					.border_color(theme.line_2),
			)
			.child(
				div().absolute().top(px(14.)).right(px(14.)).child(
					icon_button("close-backgrounds", IconName::Close, text::close(cx))
						.size(32., 14.)
						.radius(8.)
						.color(theme.text_1.opacity(0.9))
						.over(theme.fill_3)
						.when(moved, |close| close.background(theme.float))
						.hint(HintSide::Below, HintAlign::Right)
						.on_click(cx.listener(|this, _, _, cx| this.close(cx))),
				),
			)
			.with_animation(
				("backgrounds", self.times),
				Animation::new(Duration::from_millis(140)).with_easing(|t| 1. - (1. - t).powi(2)),
				|gallery, t| gallery.opacity(t),
			);
		div()
			.size_full()
			.flex()
			.flex_col()
			.child(top_bar(&self.state))
			.child(panes().child(gallery))
	}
}
