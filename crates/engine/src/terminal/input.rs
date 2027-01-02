//! What the person does, as the bytes a program expects (xterm's).

use alacritty_terminal::term::TermMode;
use serde::{Deserialize, Serialize};

/// A key by its name: `a`, `enter`, `up`, `f5`, `pageup`…
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key {
	pub name: String,
	/// What it would type, which differs from the name with shift or another layout.
	pub text: Option<String>,
	pub control: bool,
	pub alt: bool,
	pub shift: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MouseButton {
	Left,
	Middle,
	Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MouseAction {
	Press,
	Release,
	/// With the button held, if any.
	Move,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mouse {
	pub action: MouseAction,
	pub button: Option<MouseButton>,
	pub column: u16,
	pub row: u16,
	pub control: bool,
	pub alt: bool,
	pub shift: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wheel {
	/// Positive towards the history.
	pub lines: i32,
	pub column: u16,
	pub row: u16,
	pub control: bool,
	pub alt: bool,
	/// Scrolls the history even if the program wants the mouse.
	pub shift: bool,
}

pub(super) fn key(key: &Key, mode: TermMode) -> Option<Vec<u8>> {
	let modifiers = 1 + key.shift as u8 + 2 * key.alt as u8 + 4 * key.control as u8;
	let modified = modifiers > 1;
	// Arrows, home, end and the first function keys end in a letter.
	let letter = |letter: char, ss3: bool| {
		if modified {
			format!("\x1b[1;{modifiers}{letter}")
		} else if ss3 {
			format!("\x1bO{letter}")
		} else {
			format!("\x1b[{letter}")
		}
		.into_bytes()
	};
	let tilde = |code: u8| {
		if modified {
			format!("\x1b[{code};{modifiers}~")
		} else {
			format!("\x1b[{code}~")
		}
		.into_bytes()
	};
	let cursor = mode.contains(TermMode::APP_CURSOR);
	let meta = |bytes: &[u8]| {
		let mut out = Vec::with_capacity(bytes.len() + 1);
		if key.alt {
			out.push(0x1b);
		}
		out.extend_from_slice(bytes);
		out
	};

	Some(match key.name.as_str() {
		"up" => letter('A', cursor),
		"down" => letter('B', cursor),
		"right" => letter('C', cursor),
		"left" => letter('D', cursor),
		"home" => letter('H', cursor),
		"end" => letter('F', cursor),
		"f1" => letter('P', true),
		"f2" => letter('Q', true),
		"f3" => letter('R', true),
		"f4" => letter('S', true),
		"f5" => tilde(15),
		"f6" => tilde(17),
		"f7" => tilde(18),
		"f8" => tilde(19),
		"f9" => tilde(20),
		"f10" => tilde(21),
		"f11" => tilde(23),
		"f12" => tilde(24),
		"insert" => tilde(2),
		"delete" => tilde(3),
		"pageup" => tilde(5),
		"pagedown" => tilde(6),
		// A new line without sending: what agents and shells read for shift and alt.
		"enter" if key.shift || key.alt => b"\x1b\r".to_vec(),
		"enter" if mode.contains(TermMode::LINE_FEED_NEW_LINE) => b"\r\n".to_vec(),
		"enter" => b"\r".to_vec(),
		"tab" if key.shift => meta(b"\x1b[Z"),
		"tab" => meta(b"\t"),
		"backspace" if key.control => meta(b"\x08"),
		"backspace" => meta(b"\x7f"),
		"escape" => meta(b"\x1b"),
		"space" if key.control => meta(b"\0"),
		"space" => meta(b" "),
		name => {
			let mut chars = name.chars();
			let (first, None) = (chars.next()?, chars.next()) else {
				return None;
			};
			if key.control {
				let typed = key.text.as_deref().and_then(|text| text.chars().next());
				let byte = control(first).or_else(|| typed.and_then(control))?;
				meta(&[byte])
			} else {
				let text = match &key.text {
					Some(text) => text.clone(),
					None if key.shift => name.to_uppercase(),
					None => name.to_string(),
				};
				meta(text.as_bytes())
			}
		}
	})
}

fn control(c: char) -> Option<u8> {
	Some(match c.to_ascii_lowercase() {
		c @ 'a'..='z' => c as u8 - b'a' + 1,
		'@' | '2' => 0,
		'[' | '3' => 27,
		'\\' | '4' => 28,
		']' | '5' => 29,
		'^' | '6' => 30,
		'_' | '7' | '/' | '-' => 31,
		'?' | '8' => 127,
		_ => return None,
	})
}

/// Pasted text. Control characters are dropped, so a paste can't end the bracket or press keys.
pub(super) fn paste(text: &str, mode: TermMode) -> Vec<u8> {
	let text = text.replace("\r\n", "\n").replace('\n', "\r");
	let clean: String = text
		.chars()
		.filter(|&c| !c.is_control() || c == '\r' || c == '\t')
		.collect();
	if mode.contains(TermMode::BRACKETED_PASTE) {
		format!("\x1b[200~{clean}\x1b[201~").into_bytes()
	} else {
		clean.into_bytes()
	}
}

/// A mouse report, if the program asked for this kind of event.
pub(super) fn mouse(mouse: Mouse, mode: TermMode) -> Option<Vec<u8>> {
	let wanted = match mouse.action {
		MouseAction::Press | MouseAction::Release => mode.intersects(TermMode::MOUSE_MODE),
		MouseAction::Move => {
			mode.contains(TermMode::MOUSE_MOTION)
				|| (mode.contains(TermMode::MOUSE_DRAG) && mouse.button.is_some())
		}
	};
	if !wanted {
		return None;
	}
	let button = match mouse.button {
		Some(MouseButton::Left) => 0,
		Some(MouseButton::Middle) => 1,
		Some(MouseButton::Right) => 2,
		None => 3,
	};
	let motion = if mouse.action == MouseAction::Move {
		32
	} else {
		0
	};
	let code = button + motion + modifiers(mouse.shift, mouse.alt, mouse.control);
	Some(report(
		code,
		mouse.column,
		mouse.row,
		mouse.action == MouseAction::Release,
		mode,
	))
}

/// One step of the wheel for a program that wants the mouse.
pub(super) fn wheel(wheel: Wheel, mode: TermMode) -> Vec<u8> {
	let code = if wheel.lines > 0 { 64 } else { 65 };
	let code = code + modifiers(false, wheel.alt, wheel.control);
	report(code, wheel.column, wheel.row, false, mode)
}

fn modifiers(shift: bool, alt: bool, control: bool) -> u8 {
	4 * shift as u8 + 8 * alt as u8 + 16 * control as u8
}

fn report(code: u8, column: u16, row: u16, release: bool, mode: TermMode) -> Vec<u8> {
	let (column, row) = (column as u32 + 1, row as u32 + 1);
	if mode.contains(TermMode::SGR_MOUSE) {
		let end = if release { 'm' } else { 'M' };
		return format!("\x1b[<{code};{column};{row}{end}").into_bytes();
	}
	// The old form has one byte for each number and no room to say which button was let go.
	let code = if release { code | 3 } else { code };
	let byte = |value: u32| (32 + value).min(255) as u8;
	vec![0x1b, b'[', b'M', 32 + code, byte(column), byte(row)]
}
