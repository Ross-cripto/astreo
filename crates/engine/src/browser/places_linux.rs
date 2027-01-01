use std::path::PathBuf;

/// The program of each one where its package leaves it. What is in the `PATH` is often a script that
/// closes the pipes, so those come last.
const PLACES: [(&str, &str); 14] = [
	("Google Chrome", "/opt/google/chrome/chrome"),
	("Brave", "/opt/brave.com/brave/brave"),
	("Microsoft Edge", "/opt/microsoft/msedge/msedge"),
	("Chromium", "/usr/lib/chromium/chromium"),
	("Chromium", "/usr/lib64/chromium-browser/chromium-browser"),
	("Chromium", "/usr/lib/chromium-browser/chromium-browser"),
	("Vivaldi", "/opt/vivaldi/vivaldi-bin"),
	("Helium", "/opt/helium/helium"),
	("Google Chrome", "/usr/bin/google-chrome-stable"),
	("Google Chrome", "/usr/bin/google-chrome"),
	("Brave", "/usr/bin/brave-browser"),
	("Microsoft Edge", "/usr/bin/microsoft-edge-stable"),
	("Chromium", "/usr/bin/chromium"),
	("Chromium", "/usr/bin/chromium-browser"),
];

pub(super) fn all() -> Vec<(&'static str, PathBuf)> {
	PLACES
		.iter()
		.map(|(name, place)| (*name, PathBuf::from(place)))
		.collect()
}
