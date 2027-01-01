//! What belongs to the window more than to a screen: its buttons and the bar on top.

use astreo_ui::{ActiveTheme, IconName, dot, icon_button, pane};
use gpui::{
	Action, AnyElement, App, Div, Entity, FocusHandle, InteractiveElement, IntoElement,
	MouseButton, ParentElement, RenderOnce, SharedString, StatefulInteractiveElement, Window, div,
	prelude::*, px,
};
use smallvec::SmallVec;

use crate::{AppState, text};

/// The height of the bars on top of the sidebar and of the main area.
pub const BAR: f32 = 40.;

/// The row on top of each side of the window. Dragging it moves the window.
pub fn title_bar(id: &'static str, window: &mut Window, cx: &mut App) -> gpui::Stateful<gpui::Div> {
	// The window moves once the pointer does, so a click on a button of the bar stays a click.
	let pressed = window.use_keyed_state((id, 0usize), cx, |_, _| false);
	let set = move |on: bool| {
		let pressed = pressed.clone();
		move |cx: &mut App| pressed.update(cx, |pressed, _| std::mem::replace(pressed, on))
	};
	let (press, release, release_out, drag) = (set(true), set(false), set(false), set(false));
	div()
		.id(id)
		.flex_none()
		.flex()
		.items_center()
		.h(px(BAR))
		.on_mouse_down(MouseButton::Left, move |_, _, cx| {
			press(cx);
		})
		.on_mouse_up(MouseButton::Left, move |_, _, cx| {
			release(cx);
		})
		.on_mouse_down_out(move |_, _, cx| {
			release_out(cx);
		})
		.on_mouse_move(move |event, window, cx| {
			if event.pressed_button == Some(MouseButton::Left) && drag(cx) {
				window.start_window_move();
			}
		})
		.on_click(|event, window, _| {
			if event.click_count() == 2 {
				window.titlebar_double_click();
			}
		})
}

/// The three buttons of the window. macOS draws its own in this place.
pub fn window_buttons(cx: &App) -> impl IntoElement {
	let theme = cx.theme();
	let drawn = cfg!(not(target_os = "macos")) || is_drawing(cx);
	let button = |id: &'static str, act: fn(&mut Window, &mut App)| {
		dot(theme.fill_3, 11.)
			.id(id)
			.hover(|style| style.bg(theme.text_3))
			.on_click(move |_, window, cx| {
				cx.stop_propagation();
				act(window, cx);
			})
	};
	div()
		.flex()
		.gap(px(8.))
		.w(px(49.))
		.flex_none()
		.when(drawn, |buttons| {
			buttons
				.child(button("close", |window, _| window.remove_window()))
				.child(button("minimize", |window, _| window.minimize_window()))
				.child(button("zoom", |window, _| window.zoom_window()))
		})
}

/// True while a screen is being compared with its drawing, which shows what macOS would draw.
pub(crate) fn is_drawing(cx: &App) -> bool {
	#[cfg(feature = "sample")]
	return cx.has_global::<crate::boards::Drawing>();
	#[cfg(not(feature = "sample"))]
	{
		let _ = cx;
		false
	}
}

/// The bar over a screen: where the person is at the left and what they can do at the right.
#[derive(IntoElement)]
pub struct TopBar {
	state: Entity<AppState>,
	children: SmallVec<[AnyElement; 4]>,
	actions: SmallVec<[AnyElement; 2]>,
}

pub fn top_bar(state: &Entity<AppState>) -> TopBar {
	TopBar {
		state: state.clone(),
		children: SmallVec::new(),
		actions: SmallVec::new(),
	}
}

impl TopBar {
	pub fn action(mut self, action: impl IntoElement) -> Self {
		self.actions.push(action.into_any_element());
		self
	}
}

impl ParentElement for TopBar {
	fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
		self.children.extend(elements);
	}
}

impl RenderOnce for TopBar {
	fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
		let alone = !self.state.read(cx).sidebar_open;
		let state = self.state.clone();
		let show = alone.then(|| {
			div()
				.flex()
				.items_center()
				.gap(px(8.))
				.pl(px(2.))
				.child(window_buttons(cx))
				.child(
					icon_button("show-sidebar", IconName::Sidebar, text::sidebar::show(cx))
						.key(key_name("B"))
						.on_click(move |_, _, cx| {
							state.update(cx, |state, cx| state.toggle_sidebar(cx));
						}),
				)
		});
		title_bar("top-bar", window, cx)
			.w_full()
			.gap(px(8.))
			.pl(px(12.))
			.pr(px(10.))
			.children(show)
			.children(self.children)
			.child(
				div()
					.ml_auto()
					.flex_none()
					.flex()
					.items_center()
					.gap(px(2.))
					.children(self.actions),
			)
	}
}

/// The row of panes under the bar of a screen, with the margins of the window.
pub fn panes() -> Div {
	div()
		.flex_1()
		.min_h_0()
		.flex()
		.gap(px(6.))
		.pl(px(2.))
		.pr(px(6.))
		.pb(px(6.))
}

/// The bar and an empty pane.
pub fn blank_screen(state: &Entity<AppState>, cx: &App) -> Div {
	div()
		.size_full()
		.flex()
		.flex_col()
		.child(top_bar(state))
		.child(panes().child(pane(false, cx).flex_1()))
}

/// A key with the one each system uses for commands: «⌘N» or «Ctrl+N».
pub fn key_name(key: &str) -> SharedString {
	if cfg!(target_os = "macos") {
		format!("⌘{key}").into()
	} else {
		format!("Ctrl+{key}").into()
	}
}

/// The keys that do an action from where `place` is, as they are now.
pub fn keys_of(
	action: &dyn Action,
	place: Option<&FocusHandle>,
	window: &Window,
) -> Option<String> {
	let binding = match place {
		Some(place) => window.highest_precedence_binding_for_action_in(action, place),
		None => window.highest_precedence_binding_for_action(action),
	}?;
	let names = binding.keystrokes().iter().map(|stroke| {
		let held = stroke.modifiers();
		let mac = cfg!(target_os = "macos");
		let mut name = String::new();
		for (is_held, sign, word) in [
			(held.control, "⌃", "Ctrl+"),
			(held.alt, "⌥", "Alt+"),
			(held.shift, "⇧", "Shift+"),
			(held.platform, "⌘", "Super+"),
		] {
			if is_held {
				name.push_str(if mac { sign } else { word });
			}
		}
		name.push_str(&match stroke.key() {
			"enter" => "⏎".to_owned(),
			"up" => "↑".to_owned(),
			"down" => "↓".to_owned(),
			"left" => "←".to_owned(),
			"right" => "→".to_owned(),
			"escape" => "esc".to_owned(),
			key => key.to_uppercase(),
		});
		name
	});
	Some(names.collect::<Vec<_>>().join(" "))
}
