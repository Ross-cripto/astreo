use std::{env, path::PathBuf};

const APPS: [(&str, &str); 7] = [
	("Google Chrome", "Google Chrome"),
	("Brave", "Brave Browser"),
	("Microsoft Edge", "Microsoft Edge"),
	("Chromium", "Chromium"),
	("Vivaldi", "Vivaldi"),
	("Helium", "Helium"),
	("Google Chrome for Testing", "Google Chrome for Testing"),
];

pub(super) fn all() -> Vec<(&'static str, PathBuf)> {
	let folders = [
		Some("/Applications".into()),
		env::home_dir().map(|home| home.join("Applications")),
	];
	let folders: Vec<PathBuf> = folders.into_iter().flatten().collect();
	APPS.iter()
		.flat_map(|(name, app)| {
			folders.iter().map(move |folder| {
				(
					*name,
					folder.join(format!("{app}.app/Contents/MacOS/{app}")),
				)
			})
		})
		.collect()
}
