//! What shows when the data can't be opened. Working without it would lose what the person does.

use astreo_engine::StoreError;
use astreo_ui::{ActiveTheme, ButtonKind, TextExt, button};
use gpui::{
	App, AsyncApp, Context, Entity, Render, Role, Window, WindowOptions, div, prelude::*, px,
};

use crate::{
	AppState, Started, Workspace, alerts, backgrounds, chrome::title_bar, open_engine, start,
	text::failure as text,
};

struct Blocked {
	error: StoreError,
}

pub async fn open_window(
	engine: Result<Started, StoreError>,
	options: WindowOptions,
	cx: &mut AsyncApp,
) -> gpui::Result<()> {
	match engine {
		Ok(engine) => {
			let state = cx.update(|cx| start(engine, cx));
			backgrounds::ready(&state, cx).await;
			let shown = state.clone();
			let window = cx
				.open_window(options, |window, cx| {
					cx.new(|cx| Workspace::new(shown, window, cx))
				})
				.await?;
			cx.update(|cx| alerts::watch(&state, window.into(), cx));
		}
		Err(error) => {
			cx.open_window(options, |window, cx| {
				astreo_ui::system_appearance_changed(window, cx);
				cx.new(|_| Blocked { error })
			})
			.await?;
		}
	}
	Ok(())
}

/// Shows that engine in a window that is open, in place of what it had.
pub fn show(
	engine: Result<Started, StoreError>,
	window: &mut Window,
	cx: &mut App,
) -> Option<Entity<AppState>> {
	match engine {
		Ok(engine) => {
			crate::watch_releases(&engine.0, cx);
			let state = start(engine, cx);
			let shown = state.clone();
			window.replace_root(cx, |window, cx| Workspace::new(shown, window, cx));
			alerts::watch(&state, window.window_handle(), cx);
			Some(state)
		}
		Err(error) => {
			window.replace_root(cx, |_, _| Blocked { error });
			None
		}
	}
}

impl Blocked {
	fn try_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		match open_engine() {
			Ok(engine) => {
				if let Some(database) = astreo_engine::default_database() {
					crate::hear_later_starts(&database, cx);
				}
				show(Ok(engine), window, cx);
			}
			Err(error) => {
				self.error = error;
				cx.notify();
			}
		}
	}
}

impl Render for Blocked {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme();
		let (what, detail) = text::say_store(&self.error, cx);
		div()
			.size_full()
			.flex()
			.flex_col()
			.bg(theme.page)
			.text_color(theme.text_1)
			.sans()
			.type_size(13., 16.)
			.child(title_bar("blocked-bar", window, cx))
			.child(
				div()
					.flex_1()
					.flex()
					.flex_col()
					.items_center()
					.justify_center()
					.gap(px(8.))
					.pb(px(40.))
					.child(
						div()
							.id("blocked")
							.role(Role::Alert)
							.type_size(20., 26.)
							.weight(600.)
							.child(what),
					)
					.children(detail.map(|detail| {
						div()
							.max_w(px(520.))
							.text_center()
							.text_color(theme.text_3)
							.child(detail)
					}))
					.child(
						div()
							.flex()
							.gap(px(8.))
							.mt(px(12.))
							.child(
								button("try-again", text::try_again(cx))
									.kind(ButtonKind::Main)
									.on_click(cx.listener(|this, _, window, cx| {
										this.try_again(window, cx);
									})),
							)
							.child(button("quit", text::quit(cx)).on_click(|_, _, cx| cx.quit())),
					),
			)
	}
}
