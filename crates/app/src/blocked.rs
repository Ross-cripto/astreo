//! What shows when the data can't be opened, or the engine has failed. Working without them would
//! lose what the person does.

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
	why: Why,
}

enum Why {
	Store(StoreError),
	/// The engine failed while it was being used.
	Stopped,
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
				let why = Why::Store(error);
				cx.new(|_| Blocked { why })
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
			let why = Why::Store(error);
			window.replace_root(cx, |_, _| Blocked { why });
			None
		}
	}
}

/// Says that the engine of that state has failed, in each window that showed what it told.
pub fn stop(state: &Entity<AppState>, cx: &mut App) {
	for window in cx.windows() {
		let shown = window.update(cx, |root, window, cx| {
			let root = root.downcast::<Workspace>();
			if root.is_ok_and(|workspace| workspace.read(cx).state() == state) {
				let why = Why::Stopped;
				window.replace_root(cx, |_, _| Blocked { why });
			}
		});
		// It is closing.
		shown.ok();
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
				self.why = Why::Store(error);
				cx.notify();
			}
		}
	}
}

impl Render for Blocked {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme();
		let (what, detail) = match &self.why {
			Why::Store(error) => text::say_store(error, cx),
			Why::Stopped => (text::stopped(cx), Some(text::stopped_do(cx).into())),
		};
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

#[cfg(test)]
mod tests {
	use astreo_engine::{Data, Engine, Update};
	use gpui::TestAppContext;

	use super::*;

	#[gpui::test]
	fn a_window_says_that_its_engine_failed_and_not_that_it_was_closed(cx: &mut TestAppContext) {
		cx.update(crate::prepare);
		for closes in [true, false] {
			let (engine, _) = Engine::start(Data::default());
			let (tells, updates) = async_channel::unbounded::<Update>();
			tells.try_send(Update::World(Default::default())).unwrap();
			let state = cx.update(|cx| start((engine, updates), cx));
			let shown = state.clone();
			let window = cx.add_window(|window, cx| Workspace::new(shown, window, cx));
			if closes {
				// It is heard when the other end closes, as here.
				drop(state.update(cx, |state, _| state.close()));
			}
			drop(tells);
			cx.run_until_parked();
			let stays = window.root(cx).is_ok();
			assert_eq!(stays, closes);
		}
	}
}
