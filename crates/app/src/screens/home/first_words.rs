//! Where the person writes on the first day, which begins the conversation with the bot that comes
//! with Astreo.

use std::{cell::Cell, rc::Rc};

use astreo_engine::{bots::BotCommand, reach::Beside};
use astreo_ui::{Field, FieldEvent, composer};
use gpui::{
	App, Context, Entity, FocusHandle, Focusable, Pixels, Render, Subscription, Window, prelude::*,
};

use super::starter::{over_its_menu, send_button};
use crate::{
	AppState, Changed, Screen,
	bring::{self, Bring},
	screens::bots::writer::model,
	text::home as text,
};

pub struct FirstWords {
	state: Entity<AppState>,
	field: Entity<Field>,
	bring: Entity<Bring>,
	/// It goes as soon as what was pasted is there.
	is_going: bool,
	bottom: Rc<Cell<Pixels>>,
	_subscriptions: [Subscription; 3],
}

impl Focusable for FirstWords {
	fn focus_handle(&self, cx: &App) -> FocusHandle {
		self.field.focus_handle(cx)
	}
}

impl FirstWords {
	pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
		let field = cx.new(|cx| {
			Field::new(window, cx)
				.placeholder(text::first_placeholder(cx))
				.label(text::first_placeholder(cx))
				.type_size(14., 20.)
				.rows(1, 10)
				.enter_sends()
				.triggers("@/")
		});
		let bring =
			cx.new(|cx| Bring::new(state.clone(), field.clone(), Beside::Nothing, window, cx));
		let subscriptions = [
			cx.subscribe(&state, |this, _, event, cx| match event {
				Changed::Settings => {
					let placeholder = text::first_placeholder(cx);
					this.field
						.update(cx, |field, cx| field.set_placeholder(placeholder, cx));
					cx.notify();
				}
				Changed::World | Changed::Bot(_) => cx.notify(),
				_ => {}
			}),
			cx.subscribe_in(&field, window, |this, _, event, window, cx| {
				if matches!(event, FieldEvent::Sent) {
					this.say(window, cx);
				}
			}),
			cx.observe_in(&bring, window, |this: &mut Self, _, window, cx| {
				if std::mem::take(&mut this.is_going) {
					this.say(window, cx);
				}
				cx.notify();
			}),
		];
		Self {
			state,
			field,
			bring,
			is_going: false,
			bottom: Rc::default(),
			_subscriptions: subscriptions,
		}
	}

	fn say(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let bring = self.bring.read(cx);
		if bring.is_waiting() {
			self.is_going = true;
			return;
		}
		let text = bring.written(cx);
		let Some(bot) = self.state.read(cx).helper() else {
			return;
		};
		if text.is_empty() {
			return;
		}
		self.field.update(cx, |field, cx| field.clear(window, cx));
		self.state.update(cx, |state, cx| {
			state.send_bots(BotCommand::Say { bot, text });
			state.open(Screen::Bot(bot), cx);
		});
	}
}

impl Render for FirstWords {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let state = self.state.read(cx);
		let model = state.helper().and_then(|bot| {
			let inside = state.inside(bot);
			let now = inside.agent.zip(inside.model.clone());
			model(bot, now, &self.state, cx)
		});
		let writer = composer(text::first_placeholder(cx))
			.field(&self.field)
			.children(model);
		let writer = bring::actions(writer, &self.bring, cx).action(
			send_button(cx).on_click(cx.listener(|this, _, window, cx| this.say(window, cx))),
		);
		over_its_menu(writer, &self.bring, &self.bottom, window, cx)
			.debug_selector(|| "first-words".into())
	}
}

#[cfg(all(test, feature = "sample"))]
mod tests {
	use std::time::{Duration, Instant, SystemTime};

	use astreo_engine::{
		Engine,
		bots::{Piece, What},
		sample,
	};
	use gpui::{Bounds, Modifiers, Pixels, TestAppContext, VisualTestContext};

	use super::*;
	use crate::screens::home::HomeScreen;

	/// The first day, when who answers is already there.
	fn first_day(cx: &mut TestAppContext) -> (Entity<AppState>, &mut VisualTestContext) {
		// The engine answers from its own thread.
		cx.executor().allow_parking();
		let data = sample::begins(SystemTime::now());
		let state = cx.update(|cx| {
			crate::prepare(cx);
			crate::start(Engine::start(data), cx)
		});
		let of_window = state.clone();
		let (_, cx) = cx.add_window_view(|window, cx| HomeScreen::new(of_window, window, cx));
		until(&state, cx, |state| state.helper().is_some());
		(state, cx)
	}

	fn until(
		state: &Entity<AppState>,
		cx: &mut VisualTestContext,
		seen: impl Fn(&AppState) -> bool,
	) {
		let start = Instant::now();
		loop {
			cx.run_until_parked();
			if state.read_with(cx, |state, _| seen(state)) {
				return;
			}
			assert!(start.elapsed() < Duration::from_secs(5), "it did not come");
			std::thread::sleep(Duration::from_millis(2));
		}
	}

	/// Where it is, once it is there: the ways in come when the folders of the computer have been read.
	fn place(cx: &mut VisualTestContext, name: &'static str) -> Bounds<Pixels> {
		let start = Instant::now();
		loop {
			cx.run_until_parked();
			if let Some(bounds) = cx.debug_bounds(name) {
				return bounds;
			}
			assert!(start.elapsed() < Duration::from_secs(5), "no {name}");
			std::thread::sleep(Duration::from_millis(2));
		}
	}

	/// Anywhere in the talk: the engine may have answered already.
	fn was_said(state: &AppState, is_it: impl Fn(&What) -> bool) -> bool {
		let talk = state.talk(sample::AYUDANTE);
		talk.said.iter().any(|said| is_it(&said.what))
	}

	#[gpui::test]
	fn the_first_words_begin_the_conversation(cx: &mut TestAppContext) {
		let (state, cx) = first_day(cx);
		let field = place(cx, "first-words");
		cx.simulate_click(field.center(), Modifiers::none());
		cx.simulate_input("A page for my plants");
		cx.simulate_keystrokes("enter");
		until(&state, cx, |state| {
			state.screen == Screen::Bot(sample::AYUDANTE)
				&& was_said(state, |what| {
					matches!(what, What::Person { text, .. }
						if text.as_text() == Some("A page for my plants"))
				})
		});
	}

	#[gpui::test]
	fn beginning_from_nothing_is_asked_about(cx: &mut TestAppContext) {
		let (state, cx) = first_day(cx);
		let way = place(cx, "from-scratch");
		cx.simulate_click(way.center(), Modifiers::none());
		until(&state, cx, |state| {
			state.screen == Screen::Bot(sample::AYUDANTE)
				&& was_said(state, |what| {
					matches!(what, What::Bot { pieces }
						if matches!(pieces.first().map(|it| &**it), Some(Piece::NewProject)))
				})
		});
	}
}
