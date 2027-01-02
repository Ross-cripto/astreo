//! What is written after `astreo` in a terminal, when all that it asks for is to be answered there.

use astreo_engine::{BY_ITSELF, WITHOUT_WINDOW};

use crate::{
	serve::{ADD, LISTEN, SET_UP},
	text::{Language, devices as words},
};

/// Shows the data of the drawings.
pub const SAMPLE: &str = "--sample";

#[derive(Debug, PartialEq, Eq)]
enum Asked {
	Version,
	Help,
	NotKnown(String),
}

/// Answers it, and says with what it ends. `None` is for what starts Astreo.
pub fn answer() -> Option<i32> {
	let said = words::terminal(Language::of_the_system());
	let help = format!(
		"astreo\n\t{}\nastreo {WITHOUT_WINDOW} [{LISTEN} <IP>]\n\t{}\nastreo --version\n\t{}",
		said.opens, said.serves, said.version
	);
	match asked(std::env::args().skip(1))? {
		Asked::Version => println!("{}", env!("CARGO_PKG_VERSION")),
		Asked::Help => println!("{help}"),
		Asked::NotKnown(option) => {
			eprintln!("{} {option}\n\n{help}", said.not_an_option);
			return Some(2);
		}
	}
	Some(0)
}

fn asked(given: impl Iterator<Item = String>) -> Option<Asked> {
	// Those of one dash are left alone: macOS gives its own to what it opens.
	given
		.filter(|it| it == "-h" || it.starts_with("--"))
		.find_map(|option| match option.as_str() {
			"--version" => Some(Asked::Version),
			"--help" | "-h" => Some(Asked::Help),
			WITHOUT_WINDOW | BY_ITSELF | SET_UP | ADD | LISTEN => None,
			SAMPLE if cfg!(feature = "sample") => None,
			_ => Some(Asked::NotKnown(option)),
		})
}

#[cfg(test)]
mod tests {
	use super::{Asked, asked};

	fn of(given: &[&str]) -> Option<Asked> {
		asked(given.iter().map(|it| it.to_string()))
	}

	#[test]
	fn only_what_starts_astreo_opens_it() {
		assert_eq!(of(&[]), None);
		assert_eq!(of(&["--serve", "--listen", "127.0.0.1"]), None);
		assert_eq!(of(&["--serve", "--by-itself"]), None);
		assert_eq!(of(&["--serve", "--set-up"]), None);
		assert_eq!(of(&["--serve", "--add"]), None);
		assert_eq!(of(&["-AppleLanguages", "(es)"]), None);
		assert_eq!(of(&["astreo://join/somewhere"]), None);
		assert_eq!(of(&["--version"]), Some(Asked::Version));
		assert_eq!(of(&["--serve", "--help"]), Some(Asked::Help));
		assert_eq!(of(&["-h"]), Some(Asked::Help));
		let wrong = Asked::NotKnown("--server".into());
		assert_eq!(of(&["--server"]), Some(wrong));
	}
}
