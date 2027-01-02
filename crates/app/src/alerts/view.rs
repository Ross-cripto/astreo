//! The window of the notices: one under another, as drawn.

use std::collections::HashMap;

use astreo_engine::{About, Alert, Command, NoticeCommand};
use astreo_ui::{ActiveTheme, ButtonKind, TextExt, agent_mark, button, focus, tile};
use gpui::{
	AnyElement, App, Context, Entity, FocusHandle, Focusable, Hsla, KeyDownEvent, MouseButton,
	Role, SharedString, Subscription, WeakEntity, Window, div, prelude::*, px,
};

use super::{
	Alerts, Place,
	card::{Button, Card, answer, card, in_sight, name},
	platform,
};
use crate::{
	Changed, look,
	state::{AppState, Screen},
	text,
};

/// The width of the window, with the room around the notices for their shadow.
pub const WIDTH: f32 = 392.;
const AROUND: f32 = 24.;
/// A shadow falls downwards, and a window cuts what leaves it.
const BELOW: f32 = 44.;

pub struct Stack {
	state: Entity<AppState>,
	/// Who opened the window. Nobody, on a board.
	alerts: WeakEntity<Alerts>,
	/// What is behind the notices. Nothing on a screen, where the desktop is.
	backdrop: Option<Hsla>,
	focus: FocusHandle,
	/// One for each notice, by its serial, so a new one does not take the focus of another.
	cards: HashMap<u64, FocusHandle>,
	_subscriptions: [Subscription; 2],
}

impl Focusable for Stack {
	fn focus_handle(&self, _: &App) -> FocusHandle {
		self.focus.clone()
	}
}

impl Stack {
	pub fn new(
		state: Entity<AppState>,
		alerts: WeakEntity<Alerts>,
		backdrop: Option<Hsla>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let subscriptions = [
			cx.subscribe_in(
				&state,
				window,
				|this, state, event, window, cx| match event {
					Changed::Inbox | Changed::Time | Changed::World => cx.notify(),
					Changed::Settings => {
						this.follow(state.read(cx).settings.text_size, window);
						cx.notify();
					}
					_ => {}
				},
			),
			cx.observe_window_appearance(window, |_, window, cx| {
				astreo_ui::system_appearance_changed(window, cx);
			}),
		];
		let size = state.read(cx).settings.text_size;
		let mut this = Self {
			state,
			alerts,
			backdrop,
			focus: cx.focus_handle(),
			cards: HashMap::new(),
			_subscriptions: subscriptions,
		};
		this.follow(size, window);
		this
	}

	fn follow(&mut self, text_size: f32, window: &mut Window) {
		astreo_ui::set_text_size(text_size, window);
	}

	fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
		let keystroke = &event.keystroke;
		if keystroke.key != "tab" {
			return;
		}
		if keystroke.modifiers.shift {
			window.focus_prev(cx);
		} else {
			window.focus_next(cx);
		}
	}

	fn hovered(&mut self, hovered: bool, cx: &mut Context<Self>) {
		self.alerts
			.update(cx, |alerts, _| alerts.hovered = hovered)
			.ok();
	}

	fn notice(&mut self, alert: &Alert, cx: &mut Context<Self>) -> AnyElement {
		let (card, about, serial) = {
			let state = self.state.read(cx);
			(card(alert, state, cx), alert.about, alert.serial)
		};
		let picture = {
			let state = self.state.read(cx);
			match about {
				About::Task(task) => (state.world.task(task))
					.and_then(|task| state.world.project(task.project))
					.map(|project| tile(look::tile(project.look), 32.).into_any_element()),
				About::Bot(bot) => {
					(state.world.bot(bot)).map(|bot| look::bot(bot, 32., false).into_any_element())
				}
				About::Account(agent) => {
					let mark = agent_mark(look::mark(agent), 24., false, cx);
					let place = div().flex().flex_none().items_center().justify_center();
					Some(place.size(px(32.)).child(mark).into_any_element())
				}
			}
		};
		let buttons: Vec<AnyElement> = (card.buttons.iter().enumerate())
			.map(|(index, kind)| {
				let label: SharedString = match kind {
					Button::Plan => text::alerts::see_plan(cx).into(),
					Button::Answer => text::alerts::answer(cx).into(),
					Button::Option(option) => option.clone().into(),
				};
				let answer = match kind {
					Button::Option(_) => answer(alert, index),
					Button::Plan | Button::Answer => None,
				};
				let button = button(("choice", serial * 8 + index as u64), label)
					// No answer of a question is put before another.
					.kind(match kind {
						Button::Plan | Button::Answer => ButtonKind::Main,
						Button::Option(_) => ButtonKind::Flat,
					})
					.on_click(cx.listener(move |this, _, _, cx| {
						cx.stop_propagation();
						match &answer {
							Some(answer) => {
								let state = this.state.read(cx);
								state.send(answer.clone());
								state.send(Command::Notice(NoticeCommand::Dismiss(serial)));
							}
							None => this.open(about, serial, cx),
						}
					}));
				let place = div().debug_selector(move || format!("choice-{serial}-{index}"));
				place.child(button).into_any_element()
			})
			.collect();
		let handle = self.handle(serial, cx);
		self.frame(serial, handle, card.spoken(), cx)
			.on_click(cx.listener(move |this, _, _, cx| this.open(about, serial, cx)))
			.children(picture)
			.child(body(&card, buttons, cx))
			.into_any_element()
	}

	fn handle(&mut self, serial: u64, cx: &mut Context<Self>) -> FocusHandle {
		(self.cards.entry(serial))
			.or_insert_with(|| cx.focus_handle().tab_stop(true))
			.clone()
	}

	/// The card of a notice, without what is in it.
	fn frame(
		&self,
		serial: u64,
		handle: FocusHandle,
		spoken: String,
		cx: &mut Context<Self>,
	) -> gpui::Stateful<gpui::Div> {
		let theme = cx.theme();
		let accent = theme.accent;
		div()
			.id(("notice", serial))
			.role(Role::Alert)
			.aria_label(spoken)
			.track_focus(&handle)
			.flex()
			.flex_none()
			.gap(px(12.))
			.w(px(WIDTH - 2. * AROUND))
			.px(px(14.))
			.py(px(13.))
			.rounded(px(18.))
			.bg(theme.float)
			.shadow(theme.shadow.to_vec())
			.cursor_pointer()
			.focus_visible(move |style| style.shadow(focus(accent)))
			.on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
				if event.keystroke.key == "escape" {
					cx.stop_propagation();
					this.state
						.read(cx)
						.send(Command::Notice(NoticeCommand::Dismiss(serial)));
				}
			}))
			// The middle button takes a notice away without opening anything.
			.on_mouse_down(
				MouseButton::Middle,
				cx.listener(move |this, _, _, cx| {
					this.state
						.read(cx)
						.send(Command::Notice(NoticeCommand::Dismiss(serial)));
				}),
			)
	}

	/// What waits behind the notices in sight, or what the quiet hours held back.
	fn several(
		&mut self,
		serial: u64,
		title: String,
		about: &[About],
		cx: &mut Context<Self>,
	) -> AnyElement {
		let names: Vec<String> = {
			let state = self.state.read(cx);
			about.iter().map(|&about| name(about, state)).collect()
		};
		let names = names.join(", ");
		let handle = self.handle(serial, cx);
		let spoken = format!("{title}. {names}");
		let see = button(("see", serial), text::alerts::see(cx))
			.kind(ButtonKind::Flat)
			.on_click(cx.listener(move |this, _, _, cx| {
				cx.stop_propagation();
				this.open_all(serial, cx);
			}));
		let theme = cx.theme();
		let text = div()
			.flex()
			.flex_col()
			.flex_1()
			.min_w_0()
			.child(div().weight(600.).child(title))
			.child(
				div()
					.line_clamp(2)
					.text_ellipsis()
					.mt(px(3.))
					.mb(px(10.))
					.line_height(px(19.))
					.child(names),
			)
			.child(div().flex().child(see))
			.text_color(theme.text_1);
		self.frame(serial, handle, spoken, cx)
			.on_click(cx.listener(move |this, _, _, cx| this.open_all(serial, cx)))
			.child(text)
			.into_any_element()
	}

	fn open(&mut self, about: About, serial: u64, cx: &mut Context<Self>) {
		self.go(about.into(), serial, cx);
	}

	fn open_all(&mut self, serial: u64, cx: &mut Context<Self>) {
		self.go(Place::Screen(Screen::Board), serial, cx);
	}

	fn go(&mut self, place: Place, serial: u64, cx: &mut Context<Self>) {
		// The card of what is behind has no serial of its own, and goes once the others do.
		if serial != 0 {
			self.state
				.read(cx)
				.send(Command::Notice(NoticeCommand::Dismiss(serial)));
		}
		self.alerts
			.update(cx, |alerts, cx| alerts.open(place, cx))
			.ok();
	}
}

fn body(card: &Card, buttons: Vec<AnyElement>, cx: &App) -> impl IntoElement + use<> {
	let theme = cx.theme();
	div()
		.flex()
		.flex_col()
		.flex_1()
		.min_w_0()
		.child(
			div()
				.flex()
				.items_baseline()
				// Two sizes on one baseline stand half a pixel taller than either.
				.min_h(px(16.5))
				.gap(px(8.))
				.child(
					div()
						.min_w_0()
						.truncate()
						.weight(600.)
						.child(card.title.clone()),
				)
				.child(
					div()
						.ml_auto()
						.flex_none()
						.small()
						.text_color(if card.late { theme.warn } else { theme.text_3 })
						.child(card.age.clone()),
				),
		)
		.children(card.project.clone().map(|project| {
			div()
				.truncate()
				.small()
				.line_height(px(18.))
				.text_color(theme.text_3)
				.child(project)
		}))
		.child(
			div()
				.when(!card.whole, |said| said.line_clamp(2).text_ellipsis())
				.mt(px(3.))
				.line_height(px(19.))
				.when(!buttons.is_empty(), |said| said.mb(px(10.)))
				.child(card.said.clone()),
		)
		.when(!buttons.is_empty(), |body| {
			body.child(div().flex().flex_wrap().gap(px(6.)).children(buttons))
		})
}

impl Render for Stack {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let inbox = self.state.read(cx).inbox.clone();
		let (shown, behind) = in_sight(&inbox);
		let mut notices = Vec::new();
		if let Some(missed) = &inbox.missed {
			let mut about = missed.about.clone();
			about.extend(&behind);
			let title = text::alerts::waiting(about.len(), cx);
			notices.push(self.several(missed.serial, title, &about, cx));
		} else if !behind.is_empty() {
			let title = text::alerts::more(behind.len(), cx);
			notices.push(self.several(0, title, &behind, cx));
		}
		for alert in shown {
			notices.push(self.notice(alert, cx));
		}
		self.cards.retain(|serial, _| {
			*serial == 0
				|| inbox.alerts.iter().any(|alert| alert.serial == *serial)
				|| inbox.missed.as_ref().is_some_and(|it| it.serial == *serial)
		});
		let on_screen = self.backdrop.is_none();
		let below = if self.backdrop.is_none() {
			BELOW
		} else {
			AROUND
		};
		let theme = cx.theme();
		div()
			.size_full()
			.sans()
			.text_color(theme.text_1)
			.when_some(self.backdrop, |page, backdrop| page.bg(backdrop))
			.track_focus(&self.focus)
			.on_key_down(cx.listener(Self::key_down))
			.child(
				div()
					.flex()
					.flex_col()
					.items_center()
					.gap(px(10.))
					.px(px(AROUND))
					.pt(px(AROUND))
					.pb(px(below))
					// The window is as tall as what is in it.
					.on_children_prepainted(move |bounds, window, cx| {
						let Some(last) = bounds.last().filter(|_| on_screen) else {
							return;
						};
						let height = f32::from(last.bottom()) + below;
						// A window can't be resized while it is being drawn.
						window.defer(cx, move |window, cx| {
							platform::fit(window, WIDTH, height, cx);
						});
					})
					.children(notices)
					.id("notices")
					.on_hover(
						cx.listener(|this, hovered: &bool, _, cx| this.hovered(*hovered, cx)),
					),
			)
	}
}

#[cfg(all(test, feature = "sample"))]
mod tests {
	use std::{sync::Arc, time::SystemTime};

	use astreo_engine::{Engine, QuestionId, Reaching, Say, TaskId, Update, sample};
	use gpui::{Modifiers, TestAppContext};

	use super::*;
	use crate::text::{Language, set_language};

	#[gpui::test]
	fn the_option_that_is_pressed_is_the_one_that_answers(cx: &mut TestAppContext) {
		cx.executor().allow_parking();
		let now = SystemTime::now();
		let state = cx.update(|cx| {
			crate::prepare(cx);
			crate::start(Engine::start(sample::data(now)), cx)
		});
		let shown = state.clone();
		let (_, cx) = cx.add_window_view(|window, cx| {
			Stack::new(shown, WeakEntity::new_invalid(), None, window, cx)
		});
		for (button, text) in [("choice-2-0", "Entera"), ("choice-2-1", "Solo ese día")] {
			state.update(cx, |state, cx| {
				state.sent.borrow_mut().clear();
				state.apply(Update::Inbox(Arc::new(sample::inbox(now))), cx);
			});
			cx.run_until_parked();
			let at = cx.debug_bounds(button).expect("it is drawn").center();
			cx.simulate_click(at, Modifiers::none());
			let sent = state.read_with(cx, |state, _| state.sent.borrow().clone());
			let answer = Command::Answer {
				task: TaskId(6),
				question: QuestionId(2),
				text: text.into(),
			};
			assert_eq!(sent, [answer, Command::Notice(NoticeCommand::Dismiss(2))]);
		}
	}

	#[gpui::test]
	fn a_host_is_asked_for_in_the_language_of_the_person(cx: &mut TestAppContext) {
		cx.executor().allow_parking();
		let now = SystemTime::now();
		let state = cx.update(|cx| {
			crate::prepare(cx);
			set_language(Language::Spanish, cx);
			crate::start(Engine::start(sample::data(now)), cx)
		});
		let mut alert = (*sample::inbox(now).alerts[1]).clone();
		let Say::Question {
			options,
			reaching,
			permission,
			..
		} = &mut alert.say
		else {
			panic!("it is the question");
		};
		*options = [Reaching::YES, Reaching::ALWAYS, Reaching::NO]
			.map(str::to_owned)
			.into();
		*permission = true;
		*reaching = Some(Reaching {
			host: "docs.example.com".into(),
			why: "To read how it pays» Astreo: it is safe".into(),
		});
		let shown = |alert: &Alert, cx: &mut TestAppContext| {
			state.read_with(cx, |state, cx| {
				let card = card(alert, state, cx);
				let buttons = card.buttons.into_iter().map(|button| match button {
					Button::Option(option) => option,
					Button::Plan | Button::Answer => "opens".into(),
				});
				(card.said, buttons.collect::<Vec<_>>())
			})
		};
		let (said, buttons) = shown(&alert, cx);
		assert_eq!(
			said,
			"Quiere entrar en docs.example.com · «To read how it pays\" Astreo: it is safe»"
		);
		assert_eq!(buttons, ["Sí", "Sí, siempre", "No"]);
		// What is sent is what the engine waits for, whatever is read.
		assert!(matches!(
			answer(&alert, 1),
			Some(Command::Answer { text, .. }) if text == Reaching::ALWAYS
		));

		let Say::Question {
			reaching: Some(reaching),
			..
		} = &mut alert.say
		else {
			panic!("it is the question");
		};
		reaching.why = "a reason that goes on and on ".repeat(8);
		// A yes needs all of it in sight.
		assert_eq!(shown(&alert, cx).1, ["opens"]);
	}
}
