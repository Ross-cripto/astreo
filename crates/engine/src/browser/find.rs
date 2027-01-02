//! Which browser of this computer draws the pages.

use std::path::PathBuf;

#[cfg_attr(target_os = "macos", path = "places_macos.rs")]
#[cfg_attr(not(target_os = "macos"), path = "places_linux.rs")]
mod places;

/// A browser of the person, which Astreo starts with a folder of its own and never with theirs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
	pub name: &'static str,
	pub program: PathBuf,
}

/// The browsers that can draw pages here, the one to use first.
///
/// Arc is not among them: what it starts is its own window, with the person's things, even when it is
/// given another folder.
pub fn installed() -> Vec<Installed> {
	places::all()
		.into_iter()
		.filter(|(_, program)| program.is_file())
		.map(|(name, program)| Installed { name, program })
		.collect()
}
