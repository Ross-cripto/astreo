//! The small gallery: a few pictures to choose from without leaving the screen.

use astreo_ui::{ActiveTheme, IconName, TextExt, icon, icon_button};
use gpui::{
	Context, Entity, FocusHandle, Focusable, Render, Role, Subscription, Window, div, prelude::*,
	px,
};

use super::{
	Choice, Thumbs,
	behind::{MENU, sheet},
	catalog, walk,
};
use crate::{
	AppState, Changed, Screen,
	actions::{CloseLayer, LAYER},
	text::backgrounds as text,
};

/// Always there. The last place is for whichever other one was chosen.
const FEW: [&str; 4] = ["paestum", "rowing", "sunrise", "horace"];
const LAST: &str = "great-wave";
const TILE: (f32, f32) = (88., 58.);

pub(super) fn is_fixed(choice: &Choice) -> bool {
	match choice {
		Choice::None => true,
		Choice::Picture(picture) => FEW.contains(&picture.id),
		Choice::Photo => false,
	}
}

/// The few that show where there is no room for all.
pub fn choices(state: &AppState) -> Vec<Choice> {
	let few = FEW.iter().filter_map(|id| catalog::find(id));
	let chosen = state.background();
	let last = (!is_fixed(&chosen))
		.then_some(chosen)
		.or(state.behind.other())
		.or(catalog::find(LAST).map(Choice::Picture));
	std::iter::once(Choice::None)
		.chain(few.map(Choice::Picture))
		.chain(last)
		.collect()
}

pub struct BackgroundMenu {
	state: Entity<AppState>,
	thumbs: Entity<Thumbs>,
	focus: FocusHandle,
	_subscriptions: [Subscription; 2],
}

impl BackgroundMenu {
	pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
		let scale = window.scale_factor();
		let tile = ((TILE.0 * scale) as u32, (TILE.1 * scale) as u32);
		let thumbs = cx.new(|_| Thumbs::new(tile));
		let subscriptions = [
			cx.subscribe(&state, |this, _, event, cx| {
				if matches!(event, Changed::Settings | Changed::Background) {
					this.follow(cx);
				}
			}),
			cx.observe(&thumbs, |_, _, cx| cx.notify()),
		];
		let mut this = Self {
			state,
			thumbs,
			focus: cx.focus_handle(),
			_subscriptions: subscriptions,
		};
		this.follow(cx);
		this
	}

	fn follow(&mut self, cx: &mut Context<Self>) {
		let state = self.state.read(cx);
		let (choices, photo) = (choices(state), state.settings.photo.clone());
		self.thumbs
			.update(cx, |thumbs, cx| thumbs.follow(choices, photo, cx));
		cx.notify();
	}

	fn close(&mut self, cx: &mut Context<Self>) {
		self.state
			.update(cx, |state, cx| state.show_background_menu(false, cx));
	}
}

impl Focusable for BackgroundMenu {
	fn focus_handle(&self, cx: &gpui::App) -> FocusHandle {
		let chosen = self.state.read(cx).background();
		self.thumbs.read(cx).focus(&chosen, cx)
	}
}

impl Render for BackgroundMenu {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme();
		let state = self.state.read(cx);
		let chosen = state.background();
		let tiles: Vec<_> = choices(state)
			.into_iter()
			.map(|choice| {
				let on_click = {
					let choice = choice.clone();
					cx.listener(move |this, _, _, cx| {
						this.state.update(cx, |state, cx| {
							state.choose_background(choice.clone(), cx);
						});
					})
				};
				div()
					.h(px(TILE.1))
					.child(Thumbs::tile(&self.thumbs, choice, &chosen, cx).on_click(on_click))
			})
			.collect();
		div()
			.id("background-menu")
			.key_context(LAYER)
			.track_focus(&self.focus)
			.role(Role::Dialog)
			.aria_label(text::TITLE)
			.occlude()
			.relative()
			.w(px(304.))
			.rounded(px(14.))
			.shadow(theme.shadow.to_vec())
			.pt(px(6.))
			.px(px(12.))
			.pb(px(12.))
			.on_mouse_down_out(cx.listener(|this, _, _, cx| this.close(cx)))
			.on_action(cx.listener(|this, _: &CloseLayer, _, cx| this.close(cx)))
			.on_key_down(cx.listener(|this, event, window, cx| {
				walk(&this.focus, event, window, cx);
			}))
			.child(sheet(&self.state, MENU, 14., theme.float, cx))
			.child(
				div()
					.relative()
					.flex()
					.items_center()
					.h(px(32.))
					.child(div().weight(600.).child(text::TITLE))
					.child(
						div().ml_auto().mr(px(-6.)).child(
							icon_button("close-background-menu", IconName::Close, text::close(cx))
								.size(28., 13.)
								.on_click(cx.listener(|this, _, _, cx| this.close(cx))),
						),
					),
			)
			.child(
				div()
					.id("few-backgrounds")
					.role(Role::RadioGroup)
					.aria_label(text::TITLE)
					.relative()
					.grid()
					.grid_cols(3)
					.gap(px(8.))
					.pt(px(5.))
					.children(tiles),
			)
			.child(
				div()
					.id("see-all-backgrounds")
					.role(Role::Button)
					.aria_label(text::SEE_ALL)
					.tab_index(0)
					.relative()
					.flex()
					.items_center()
					.gap(px(4.))
					.h(px(30.))
					.mt(px(8.))
					.mx(px(-6.))
					.mb(px(-6.))
					.px(px(6.))
					.rounded(px(6.))
					.type_size(12., 16.)
					.weight(500.)
					.text_color(theme.text_2)
					.hover(|style| style.bg(theme.fill_2).text_color(theme.text_1))
					.focus_visible(|style| style.bg(theme.fill_2).text_color(theme.text_1))
					.child(text::SEE_ALL)
					.child(
						div()
							.ml_auto()
							.child(icon(IconName::ChevronRight).size(12.)),
					)
					.on_click(cx.listener(|this, _, _, cx| {
						this.state.update(cx, |state, cx| {
							state.show_background_menu(false, cx);
							state.open(Screen::Backgrounds, cx);
						});
					})),
			)
	}
}
