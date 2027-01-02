//! What the person does over a page: the mouse, the keyboard and the input methods.

use std::ops::Range;

use astreo_engine::browser::{Answer, Input, Key, Modifiers, MouseButton};
use gpui::{
	Bounds, Context, EntityInputHandler, KeyDownEvent, KeyUpEvent, Keystroke, MouseDownEvent,
	MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollEvent, UTF16Selection, Window, px,
};

use super::{PageView, is_of_person};
use crate::actions::PageEscape;

/// What a mouse that counts in lines moves with each one.
const LINE: f32 = 40.;

impl PageView {
	pub(super) fn mouse_down(
		&mut self,
		event: &MouseDownEvent,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		if !is_of_person(&self.page) {
			return;
		}
		window.focus(&self.focus, cx);
		if !self.bounds.contains(&event.position) {
			return;
		}
		let at = self.spot(event.position);
		if let Some((pointing, _)) = &self.pointing {
			if event.button == gpui::MouseButton::Left {
				pointing.update(cx, |pointing, cx| pointing.pick(at, window, cx));
			}
			return;
		}
		match event.button {
			gpui::MouseButton::Navigate(gpui::NavigationDirection::Back) => {
				return self.page.back();
			}
			gpui::MouseButton::Navigate(gpui::NavigationDirection::Forward) => {
				return self.page.forward();
			}
			_ => {}
		}
		let Some(button) = button(event.button) else {
			return;
		};
		// What was being written stays where it was, as when the press is in another field.
		self.finish_composing(cx);
		self.held = Some((event.button, event.click_count));
		self.page.input(Input::Press {
			at,
			button,
			clicks: event.click_count,
			modifiers: modifiers(event.modifiers),
		});
	}

	/// Every move of the pointer in the window, so that a drag goes on outside.
	pub(super) fn mouse_move(
		&mut self,
		event: &MouseMoveEvent,
		inside: bool,
		was_inside: bool,
		cx: &mut Context<Self>,
	) {
		// The button was let go where nothing told us.
		if event.pressed_button.is_none() && self.held.is_some() {
			self.release(event.position, event.modifiers);
		}
		let gone = !inside && self.held.is_none();
		if gone && !was_inside {
			return;
		}
		let at = self.spot(event.position);
		if let Some((pointing, _)) = &self.pointing {
			pointing.update(cx, |pointing, _| pointing.look_at((!gone).then_some(at)));
			return;
		}
		if gone {
			return self.page.input(Input::Leave);
		}
		self.page.input(Input::Move {
			at,
			held: self.held.and_then(|(held, _)| button(held)),
			modifiers: modifiers(event.modifiers),
		});
	}

	pub(super) fn mouse_up(&mut self, event: &MouseUpEvent) {
		if self.held.is_some_and(|(held, _)| held == event.button) {
			self.release(event.position, event.modifiers);
		}
	}

	fn release(&mut self, at: Point<Pixels>, held: gpui::Modifiers) {
		let Some((button, clicks)) = self
			.held
			.take()
			.and_then(|(held, clicks)| Some((button(held)?, clicks)))
		else {
			return;
		};
		self.page.input(Input::Release {
			at: self.spot(at),
			button,
			clicks,
			modifiers: modifiers(held),
		});
	}

	pub(super) fn scroll(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
		if !is_of_person(&self.page) {
			return;
		}
		cx.stop_propagation();
		if self.pointing.is_some() && !self.can_scroll_pointing(cx) {
			return;
		}
		let delta = event.delta.pixel_delta(px(LINE));
		let zoom = self.zoom();
		self.page.input(Input::Wheel {
			at: self.spot(event.position),
			x: f64::from(f32::from(delta.x) / zoom),
			y: f64::from(f32::from(delta.y) / zoom),
			modifiers: modifiers(event.modifiers),
		});
	}

	/// What was chosen would move away from its note.
	fn can_scroll_pointing(&self, cx: &Context<Self>) -> bool {
		self.pointing
			.as_ref()
			.is_none_or(|(pointing, _)| !pointing.read(cx).has_chosen())
	}

	/// Escape is for what is nearest: what the page asks, what is being pointed at, or the page.
	pub(super) fn escape(&mut self, _: &PageEscape, window: &mut Window, cx: &mut Context<Self>) {
		if self.ask.is_some() {
			self.page.answer(Answer::No);
		} else if self.pointing.is_some() {
			self.stop_pointing(window, cx);
		} else if self.composing.take().is_some() {
			self.page.input(Input::Composing(String::new()));
			cx.notify();
		} else if is_of_person(&self.page) {
			let key = Key {
				name: "escape".into(),
				..Key::default()
			};
			self.page.input(Input::KeyDown {
				key: key.clone(),
				held: false,
			});
			self.page.input(Input::KeyUp(key));
		} else {
			cx.propagate();
		}
	}

	pub(super) fn key_down(
		&mut self,
		event: &KeyDownEvent,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		// What is over the page has keys of its own, and an input method owns them while it composes.
		if !self.focus.is_focused(window) || self.composing.is_some() || self.pointing.is_some() {
			return;
		}
		if !is_of_person(&self.page) {
			return;
		}
		let keystroke = &event.keystroke;
		let gpui::Modifiers {
			control,
			alt,
			platform,
			function,
			..
		} = keystroke.modifiers;
		let mac = cfg!(target_os = "macos");
		let main = if mac {
			platform && !control
		} else {
			control && !platform
		};
		if main && !alt && keystroke.key == "v" {
			if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
				self.page.input(Input::Paste(text));
			}
			return cx.stop_propagation();
		}
		if !mac && platform {
			// They are of the desktop.
			return;
		}
		let writes = keystroke
			.key_char
			.as_ref()
			.is_some_and(|text| !text.chars().any(char::is_control));
		// On macOS option composes letters.
		let plain = !control && !platform && !function && (mac || !alt);
		if writes && plain && self.sight.caret.is_some() && !event.is_held {
			// The input method may want it. If it doesn't, it comes back as text.
			self.typed = Some(keystroke.clone());
			return;
		}
		self.page.input(Input::KeyDown {
			key: key(keystroke),
			held: event.is_held,
		});
		cx.stop_propagation();
	}

	pub(super) fn key_up(
		&mut self,
		event: &KeyUpEvent,
		window: &mut Window,
		_: &mut Context<Self>,
	) {
		if self.focus.is_focused(window) && self.composing.is_none() && self.pointing.is_none() {
			self.page.input(Input::KeyUp(key(&event.keystroke)));
		}
	}

	fn finish_composing(&mut self, cx: &mut Context<Self>) {
		if let Some(text) = self.composing.take() {
			self.page.input(Input::Text(text));
			cx.notify();
		}
	}
}

impl EntityInputHandler for PageView {
	fn accepts_text_input(&self, _: &mut Window, _: &mut Context<Self>) -> bool {
		self.sight.caret.is_some() && self.pointing.is_none() && is_of_person(&self.page)
	}

	fn text_for_range(
		&mut self,
		_: Range<usize>,
		_: &mut Option<Range<usize>>,
		_: &mut Window,
		_: &mut Context<Self>,
	) -> Option<String> {
		None
	}

	fn selected_text_range(
		&mut self,
		_: bool,
		_: &mut Window,
		_: &mut Context<Self>,
	) -> Option<UTF16Selection> {
		let end = self
			.composing
			.as_ref()
			.map_or(0, |text| text.encode_utf16().count());
		Some(UTF16Selection {
			range: end..end,
			reversed: false,
		})
	}

	fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
		self.composing
			.as_ref()
			.map(|text| 0..text.encode_utf16().count())
	}

	fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
		self.finish_composing(cx);
	}

	fn paste(&mut self, item: gpui::ClipboardItem, _: &mut Window, _: &mut Context<Self>) {
		if let Some(text) = item.text() {
			self.page.input(Input::Paste(text));
		}
	}

	fn replace_text_in_range(
		&mut self,
		_: Option<Range<usize>>,
		text: &str,
		_: &mut Window,
		cx: &mut Context<Self>,
	) {
		let typed = self.typed.take();
		let composing = self.composing.take().is_some();
		let plain = typed.filter(|typed| !composing && typed.key_char.as_deref() == Some(text));
		if let Some(typed) = plain {
			// The page expects the key of each letter, not only what it writes.
			self.page.input(Input::KeyDown {
				key: key(&typed),
				held: false,
			});
		} else {
			self.page.input(Input::Text(text.to_owned()));
		}
		cx.notify();
	}

	fn replace_and_mark_text_in_range(
		&mut self,
		_: Option<Range<usize>>,
		text: &str,
		_: Option<Range<usize>>,
		_: &mut Window,
		cx: &mut Context<Self>,
	) {
		self.typed = None;
		self.composing = (!text.is_empty()).then(|| text.to_owned());
		self.page.input(Input::Composing(text.to_owned()));
		cx.notify();
	}

	/// Where the candidates of an input method go.
	fn bounds_for_range(
		&mut self,
		_: Range<usize>,
		_: Bounds<Pixels>,
		_: &mut Window,
		_: &mut Context<Self>,
	) -> Option<Bounds<Pixels>> {
		Some(self.place(self.sight.caret.as_ref()?))
	}

	fn character_index_for_point(
		&mut self,
		_: Point<Pixels>,
		_: &mut Window,
		_: &mut Context<Self>,
	) -> Option<usize> {
		None
	}
}

fn key(keystroke: &Keystroke) -> Key {
	Key {
		name: keystroke.key.clone(),
		text: keystroke.key_char.clone(),
		modifiers: modifiers(keystroke.modifiers),
	}
}

fn modifiers(held: gpui::Modifiers) -> Modifiers {
	Modifiers {
		alt: held.alt,
		control: held.control,
		system: held.platform,
		shift: held.shift,
	}
}

fn button(button: gpui::MouseButton) -> Option<MouseButton> {
	match button {
		gpui::MouseButton::Left => Some(MouseButton::Left),
		gpui::MouseButton::Right => Some(MouseButton::Right),
		gpui::MouseButton::Middle => Some(MouseButton::Middle),
		gpui::MouseButton::Navigate(_) => None,
	}
}
