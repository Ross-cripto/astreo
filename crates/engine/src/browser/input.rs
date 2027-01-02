//! What the person does on the page, as the browser expects it.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// A place of the page that is on screen, in its own pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Spot {
	pub x: f64,
	pub y: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Modifiers {
	pub alt: bool,
	pub control: bool,
	/// Command on macOS.
	pub system: bool,
	pub shift: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MouseButton {
	Left,
	Middle,
	Right,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Input {
	Move {
		at: Spot,
		held: Option<MouseButton>,
		modifiers: Modifiers,
	},
	/// The pointer is no longer over the page.
	Leave,
	Press {
		at: Spot,
		button: MouseButton,
		clicks: usize,
		modifiers: Modifiers,
	},
	Release {
		at: Spot,
		button: MouseButton,
		clicks: usize,
		modifiers: Modifiers,
	},
	/// How much the content moves: down and to the right are positive.
	Wheel {
		at: Spot,
		x: f64,
		y: f64,
		modifiers: Modifiers,
	},
	KeyDown {
		key: Key,
		held: bool,
	},
	KeyUp(Key),
	/// Written without a key of its own, such as what an input method ends with.
	Text(String),
	/// What an input method has so far, to show it where it will go.
	Composing(String),
	Paste(String),
}

/// A key with the name that GPUI gives it: `a`, `enter`, `left`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key {
	pub name: String,
	/// What it writes, if it does.
	pub text: Option<String>,
	pub modifiers: Modifiers,
}

impl Modifiers {
	pub(super) fn bits(self) -> u8 {
		u8::from(self.alt)
			| u8::from(self.control) << 1
			| u8::from(self.system) << 2
			| u8::from(self.shift) << 3
	}
}

impl MouseButton {
	pub(super) fn name(self) -> &'static str {
		match self {
			Self::Left => "left",
			Self::Middle => "middle",
			Self::Right => "right",
		}
	}

	pub(super) fn bit(self) -> u8 {
		match self {
			Self::Left => 1,
			Self::Right => 2,
			Self::Middle => 4,
		}
	}
}

impl Key {
	pub(super) fn event(&self, down: bool, held: bool) -> Value {
		let (key, code, number) = self.identity();
		let mut event = json!({
			"modifiers": self.modifiers.bits(),
			"key": key,
			"code": code,
			"windowsVirtualKeyCode": number,
		});
		if !down {
			event["type"] = "keyUp".into();
			return event;
		}
		let plain = !self.modifiers.control && !self.modifiers.system;
		let text = match self.name.as_str() {
			"enter" => Some("\r"),
			_ if plain => self.text.as_deref(),
			_ => None,
		};
		event["type"] = if text.is_some() {
			"keyDown"
		} else {
			"rawKeyDown"
		}
		.into();
		event["autoRepeat"] = held.into();
		if let Some(text) = text {
			event["text"] = text.into();
		}
		let commands = if cfg!(target_os = "macos") {
			mac_commands(&self.name, self.modifiers)
		} else {
			&[]
		};
		if !commands.is_empty() {
			event["commands"] = json!(commands);
		}
		event
	}

	/// The names that a page knows the key by, and its number.
	fn identity(&self) -> (String, String, u32) {
		let named = |key: &str, number| (key.to_owned(), key.to_owned(), number);
		match self.name.as_str() {
			"enter" => named("Enter", 13),
			"tab" => named("Tab", 9),
			"backspace" => named("Backspace", 8),
			"escape" => named("Escape", 27),
			"delete" => named("Delete", 46),
			"insert" => named("Insert", 45),
			"home" => named("Home", 36),
			"end" => named("End", 35),
			"pageup" => named("PageUp", 33),
			"pagedown" => named("PageDown", 34),
			"left" => named("ArrowLeft", 37),
			"up" => named("ArrowUp", 38),
			"right" => named("ArrowRight", 39),
			"down" => named("ArrowDown", 40),
			"space" => (" ".into(), "Space".into(), 32),
			name => {
				if let Some(number) = name.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()) {
					return named(&format!("F{number}"), 111 + number);
				}
				let mut letters = name.chars();
				let (Some(letter), None) = (letters.next(), letters.next()) else {
					return (self.text.clone().unwrap_or_default(), String::new(), 0);
				};
				let key = self.text.clone().unwrap_or_else(|| {
					if self.modifiers.shift {
						letter.to_uppercase().to_string()
					} else {
						letter.to_string()
					}
				});
				let (code, number) = place_of(letter);
				(key, code, number)
			}
		}
	}
}

/// Where a letter is in a keyboard of the United States, which is how pages name the keys.
fn place_of(letter: char) -> (String, u32) {
	let upper = letter.to_ascii_uppercase();
	let (code, number) = match letter {
		'a'..='z' | 'A'..='Z' => return (format!("Key{upper}"), upper.into()),
		'0'..='9' => return (format!("Digit{letter}"), letter.into()),
		';' | ':' => ("Semicolon", 186),
		'=' | '+' => ("Equal", 187),
		',' | '<' => ("Comma", 188),
		'-' | '_' => ("Minus", 189),
		'.' | '>' => ("Period", 190),
		'/' | '?' => ("Slash", 191),
		'`' | '~' => ("Backquote", 192),
		'[' | '{' => ("BracketLeft", 219),
		'\\' | '|' => ("Backslash", 220),
		']' | '}' => ("BracketRight", 221),
		'\'' | '"' => ("Quote", 222),
		_ => ("", 0),
	};
	(code.into(), number)
}

/// On macOS the window turns keys into these before the page sees them, and there is no window.
fn mac_commands(name: &str, modifiers: Modifiers) -> &'static [&'static str] {
	let Modifiers {
		alt,
		control,
		system,
		shift,
	} = modifiers;
	match (name, control, alt, system, shift) {
		("left", false, false, false, false) => &["moveLeft"],
		("right", false, false, false, false) => &["moveRight"],
		("up", false, false, false, false) => &["moveUp"],
		("down", false, false, false, false) => &["moveDown"],
		("left", false, false, false, true) => &["moveLeftAndModifySelection"],
		("right", false, false, false, true) => &["moveRightAndModifySelection"],
		("up", false, false, false, true) => &["moveUpAndModifySelection"],
		("down", false, false, false, true) => &["moveDownAndModifySelection"],
		("left", false, true, false, false) => &["moveWordLeft"],
		("right", false, true, false, false) => &["moveWordRight"],
		("up", false, true, false, false) => &["moveBackward", "moveToBeginningOfParagraph"],
		("down", false, true, false, false) => &["moveForward", "moveToEndOfParagraph"],
		("left", false, true, false, true) => &["moveWordLeftAndModifySelection"],
		("right", false, true, false, true) => &["moveWordRightAndModifySelection"],
		("up", false, true, false, true) => &["moveParagraphBackwardAndModifySelection"],
		("down", false, true, false, true) => &["moveParagraphForwardAndModifySelection"],
		("left", false, false, true, false) => &["moveToLeftEndOfLine"],
		("right", false, false, true, false) => &["moveToRightEndOfLine"],
		("up", false, false, true, false) => &["moveToBeginningOfDocument"],
		("down", false, false, true, false) => &["moveToEndOfDocument"],
		("left", false, false, true, true) => &["moveToLeftEndOfLineAndModifySelection"],
		("right", false, false, true, true) => &["moveToRightEndOfLineAndModifySelection"],
		("up", false, false, true, true) => &["moveToBeginningOfDocumentAndModifySelection"],
		("down", false, false, true, true) => &["moveToEndOfDocumentAndModifySelection"],
		("home", false, false, false, false) => &["scrollToBeginningOfDocument"],
		("end", false, false, false, false) => &["scrollToEndOfDocument"],
		("home", false, false, false, true) => &["moveToBeginningOfDocumentAndModifySelection"],
		("end", false, false, false, true) => &["moveToEndOfDocumentAndModifySelection"],
		("pageup", false, false, false, _) => &["scrollPageUp"],
		("pagedown", false, false, false, _) => &["scrollPageDown"],
		("backspace", false, false, false, _) => &["deleteBackward"],
		("backspace", false, true, false, _) => &["deleteWordBackward"],
		("backspace", false, false, true, _) => &["deleteToBeginningOfLine"],
		("delete", false, false, false, _) => &["deleteForward"],
		("delete", false, true, false, _) => &["deleteWordForward"],
		("a", false, false, true, false) => &["selectAll"],
		("c", false, false, true, false) => &["copy"],
		("x", false, false, true, false) => &["cut"],
		("z", false, false, true, false) => &["undo"],
		("z", false, false, true, true) => &["redo"],
		("a", true, false, false, false) => &["moveToBeginningOfParagraph"],
		("e", true, false, false, false) => &["moveToEndOfParagraph"],
		("b", true, false, false, false) => &["moveBackward"],
		("f", true, false, false, false) => &["moveForward"],
		("p", true, false, false, false) => &["moveUp"],
		("n", true, false, false, false) => &["moveDown"],
		("d", true, false, false, false) => &["deleteForward"],
		("h", true, false, false, false) => &["deleteBackward"],
		("k", true, false, false, false) => &["deleteToEndOfParagraph"],
		_ => &[],
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_key_writes_unless_it_is_a_shortcut() {
		let key = |modifiers| Key {
			name: "a".into(),
			text: Some("a".into()),
			modifiers,
		};
		let typed = key(Modifiers::default()).event(true, false);
		assert_eq!(typed["type"], "keyDown");
		assert_eq!(typed["text"], "a");
		assert_eq!(typed["code"], "KeyA");
		assert_eq!(typed["windowsVirtualKeyCode"], 65);
		let shortcut = key(Modifiers {
			control: true,
			..Modifiers::default()
		});
		let shortcut = shortcut.event(true, false);
		assert_eq!(shortcut["type"], "rawKeyDown");
		assert!(shortcut.get("text").is_none());
	}
}
