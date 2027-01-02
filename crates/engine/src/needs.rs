//! What the tests need of the computer where they run, besides Astreo.

use crate::browser::{self, Installed};

/// Whether there is such a program in the `PATH`.
pub(crate) fn program(name: &str) -> bool {
	let path = std::env::var_os("PATH").unwrap_or_default();
	let found = std::env::split_paths(&path).find(|folder| folder.join(name).is_file());
	or_say(found, name).is_some()
}

pub(crate) fn browser() -> Option<Installed> {
	or_say(browser::installed().into_iter().next(), "browser")
}

/// Where every change is tried, a test that gives up would pass for one that saw that all is well.
fn or_say<T>(found: Option<T>, what: &str) -> Option<T> {
	if found.is_none() {
		assert!(
			std::env::var_os("CI").is_none(),
			"there is no {what} here, and without it this test proves nothing"
		);
		eprintln!("there is no {what} here to try with");
	}
	found
}
