//! What a link of an agent is worth. The text is not trusted: only a few kinds of address are
//! ever opened, and what the person is shown is what would be opened.

use std::ops::Range;

use gpui::{
	App, IntoElement, Pixels, Point, SharedString, anchored, deferred, point, prelude::*, px,
};
use url::{Position, Url};

use crate::{ActiveTheme, TextExt, float};

const LONGEST: usize = 2000;
/// How much of an address is shown.
const SHOWN: usize = 90;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Target {
	/// An `http`, `https` or `mailto` address, already normalised.
	Web(SharedString),
	/// A file of the project, relative to its root.
	File {
		path: SharedString,
		line: Option<u32>,
	},
}

impl Target {
	/// What the hint shows before it opens. Of an address too long, never less than the end of
	/// its host, which is what says whose it is.
	pub fn shown(&self) -> String {
		let (text, whose) = match self {
			Self::Web(url) => {
				let whose = Url::parse(url).map_or(url.len(), |url| match url.has_host() {
					true => url[..Position::AfterPort].len(),
					false => url[..Position::AfterPath].len(),
				});
				(url.to_string(), whose)
			}
			Self::File {
				path,
				line: Some(line),
			} => (format!("{path}:{line}"), 0),
			Self::File { path, line: None } => (path.to_string(), 0),
		};
		let skipped = text[..whose].chars().count().saturating_sub(SHOWN);
		let mut rest = text.chars().skip(skipped);
		let before = if skipped > 0 { "…" } else { "" };
		let shown: String = rest.by_ref().take(SHOWN).collect();
		let after = if rest.next().is_some() { "…" } else { "" };
		format!("{before}{shown}{after}")
	}

	/// What tells, over `at`, where the link under the pointer goes.
	pub fn hint(&self, at: Point<Pixels>, cx: &App) -> impl IntoElement + use<> {
		let label = float(cx)
			.sans()
			.type_size(12., 24.)
			.h(px(24.))
			.px(px(8.))
			.rounded(px(6.))
			.whitespace_nowrap()
			.text_color(cx.theme().text_1)
			.child(self.shown());
		deferred(
			anchored()
				.position(point(at.x, at.y - px(32.)))
				.snap_to_window()
				.child(label),
		)
		.with_priority(1)
	}
}

/// The target of a link written as `[text](address)`.
pub(crate) fn target(address: &str) -> Option<Target> {
	web(address).or_else(|| file(address, false))
}

/// An address to open outside. It loses the name and the password it may have before its host,
/// which are only there to pass for another.
pub(crate) fn web(address: &str) -> Option<Target> {
	if address.len() > LONGEST || address.chars().any(|c| c.is_control() || c == ' ') {
		return None;
	}
	let mut url = Url::parse(address).ok()?;
	if !matches!(url.scheme(), "http" | "https" | "mailto") {
		return None;
	}
	if url.has_host() {
		url.set_username("").ok()?;
		url.set_password(None).ok()?;
	}
	// Parsing writes a foreign-looking host as punycode, so it can't pass for another.
	Some(Target::Web(String::from(url).into()))
}

/// A web address that an agent gives outside its messages, by the rule of its links: what to
/// open and what to show of it before.
pub fn web_link(address: &str) -> Option<(SharedString, String)> {
	let target = web(address)?;
	let shown = target.shown();
	match target {
		Target::Web(url) => Some((url, shown)),
		Target::File { .. } => None,
	}
}

/// `src/a.rs`, `src/a.rs:12`, `src/a.rs:12:3` or `src/a.rs#L12`.
fn file(address: &str, needs_line: bool) -> Option<Target> {
	if address.len() > LONGEST {
		return None;
	}
	let (path, line) = if let Some((path, line)) = address.split_once("#L") {
		let line = line.split('-').next().unwrap_or_default();
		(path, Some(line.parse().ok()?))
	} else {
		let mut parts = address.split(':');
		let path = parts.next()?;
		let numbers: Vec<&str> = parts.collect();
		match numbers.as_slice() {
			[] => (path, None),
			[line] | [line, _] => {
				let line = line.split('-').next().unwrap_or_default();
				(path, Some(line.parse().ok()?))
			}
			_ => return None,
		}
	};
	if needs_line && line.is_none() {
		return None;
	}
	let path = path.strip_prefix("./").unwrap_or(path);
	let inside = !path.is_empty()
		&& !path.starts_with(['/', '-', '~'])
		&& path.split('/').all(|part| !part.is_empty() && part != "..")
		&& path
			.chars()
			.all(|c| c.is_alphanumeric() || "_-./@+[]()".contains(c));
	let name = path.rsplit('/').next()?;
	let (stem, extension) = name.rsplit_once('.')?;
	let named = !extension.is_empty()
		&& extension.len() <= 8
		&& extension.chars().all(|c| c.is_ascii_alphanumeric())
		// `1.5:3` is a ratio, not a file.
		&& extension.chars().any(|c| c.is_ascii_alphabetic())
		&& (!stem.is_empty() || path.len() > name.len() || line.is_some());
	(inside && named).then(|| Target::File {
		path: path.to_owned().into(),
		line,
	})
}

/// The addresses written without markup: bare web addresses and, with their line, files.
pub(crate) fn find(text: &str) -> impl Iterator<Item = (Range<usize>, Target)> + '_ {
	text.split(char::is_whitespace).filter_map(move |word| {
		// Cheap before careful: almost no word has either.
		if !word.contains(':') && !word.contains("#L") {
			return None;
		}
		let trimmed = word.trim_start_matches(['(', '[', '{', '<', '"', '\'', '«', '“']);
		let mut trimmed = trimmed.trim_end_matches([
			']', '}', '>', '"', '\'', '»', '”', '.', ',', ';', ':', '!', '?',
		]);
		// A closing parenthesis belongs to the address only if it was opened inside it.
		let (opened, closed) = (trimmed.matches('(').count(), trimmed.matches(')').count());
		for _ in opened..closed {
			let Some(shorter) = trimmed.strip_suffix(')') else {
				break;
			};
			trimmed = shorter.trim_end_matches(['.', ',', ';', ':']);
		}
		let schemes = ["http://", "https://", "mailto:"];
		let found = if schemes.iter().any(|scheme| trimmed.starts_with(scheme)) {
			web(trimmed)
		} else {
			file(trimmed, true)
		}?;
		let start = trimmed.as_ptr() as usize - text.as_ptr() as usize;
		Some((start..start + trimmed.len(), found))
	})
}

#[cfg(test)]
mod tests {
	use super::*;

	fn file_at(path: &str, line: Option<u32>) -> Option<Target> {
		Some(Target::File {
			path: path.to_owned().into(),
			line,
		})
	}

	#[test]
	fn a_link_outside_a_message_does_not_hide_where_it_goes() {
		let host = format!("{}.evil.example", "bank.example.".repeat(10));
		let (open, shown) = web_link(&format!("https://bank.example@{host}/pay")).unwrap();
		assert_eq!(open, format!("https://{host}/pay"));
		assert!(shown.starts_with('…') && shown.ends_with("evil.example…"));
		assert_eq!(web_link("src/a.rs:1"), None);
	}

	#[test]
	fn only_web_and_mail_are_opened() {
		for bad in [
			"javascript:alert(1)",
			"file:///etc/passwd",
			"data:text/html,x",
			"vscode://x",
			"/etc/passwd",
			"../../x.rs",
			"src/../../x.rs:1",
			"~/x.rs",
			"-rf.rs",
			"ssh://host",
			"http://a b",
			"C:\\x.exe",
		] {
			assert_eq!(target(bad), None, "{bad}");
		}
		assert!(matches!(
			target("https://example.com/a?b=1"),
			Some(Target::Web(_))
		));
		assert!(matches!(
			target("mailto:a@example.com"),
			Some(Target::Web(_))
		));
	}

	#[test]
	fn a_host_that_imitates_another_is_shown_as_it_is() {
		let Some(Target::Web(url)) = target("https://аpple.com") else {
			panic!("a web address");
		};
		assert!(url.contains("xn--"), "{url}");
		let hidden = target("https://bank.example:pw@evil.example/a@b").unwrap();
		assert_eq!(hidden.shown(), "https://evil.example/a@b");
		assert_eq!(hidden, Target::Web("https://evil.example/a@b".into()));
	}

	#[test]
	fn an_address_too_long_still_says_whose_it_is() {
		let path = "a".repeat(200);
		let shown = |address: &str| target(address).unwrap().shown();
		let short = shown(&format!("https://example.com/{path}"));
		assert!(short.starts_with("https://example.com/aa") && short.ends_with("a…"));
		assert_eq!(short.chars().count(), SHOWN + 1);
		let host = format!("bank.example.{}evil.example", "login.".repeat(30));
		let long = shown(&format!("https://{host}/{path}"));
		assert!(
			long.starts_with('…') && long.ends_with(".evil.example…"),
			"{long}"
		);
		let mail = shown(&format!(
			"mailto:{}@evil.example?subject={path}",
			"a.".repeat(60)
		));
		assert!(mail.ends_with("@evil.example…"), "{mail}");
		assert!(shown(&format!("src/{}/ñ.rs", "ñ".repeat(200))).ends_with("ñ…"));
	}

	#[test]
	fn files_of_the_project_with_their_line() {
		assert_eq!(target("src/a.rs:12"), file_at("src/a.rs", Some(12)));
		assert_eq!(target("./src/a.rs:12:4"), file_at("src/a.rs", Some(12)));
		assert_eq!(target("a.rs#L3"), file_at("a.rs", Some(3)));
		assert_eq!(target("README.md"), file_at("README.md", None));
	}

	#[test]
	fn addresses_are_found_in_running_text() {
		let text = "Mira (src/a.rs:12), https://example.com/x. A 1.5:1 y 10:30 no.";
		let found: Vec<_> = find(text).map(|(range, _)| &text[range]).collect();
		assert_eq!(found, ["src/a.rs:12", "https://example.com/x"]);
	}
}
