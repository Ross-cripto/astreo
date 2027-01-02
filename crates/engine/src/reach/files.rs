//! The files of a project, to look for one by its name.

use std::{fs, path::Path, path::PathBuf};

use serde::{Deserialize, Serialize};

use crate::project::Tree;

/// A file of a project, by its path from the folder of the project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectFile {
	pub path: Box<str>,
	/// Only of pictures and the like, which say nothing with their lines.
	pub size: Option<u64>,
}

/// More files than these are not looked for in a folder without git, which can be anything: a disk,
/// or everything the person has.
const MOST: usize = 20_000;
const DEEPEST: usize = 12;
/// What tools leave, which git would be told to ignore.
const LEFT_BY_TOOLS: [&str; 5] = ["node_modules", "target", "dist", "vendor", "__pycache__"];

const NOT_TEXT: [&str; 22] = [
	"avif", "bmp", "doc", "docx", "gif", "gz", "heic", "ico", "jpeg", "jpg", "mov", "mp3", "mp4",
	"pdf", "png", "psd", "tiff", "wav", "webm", "webp", "xlsx", "zip",
];

/// Whether a file is a picture or something else that is not read as lines, by how its name ends.
pub fn is_text(path: &str) -> bool {
	let end = path.rsplit_once('.').map_or("", |(_, end)| end);
	!NOT_TEXT.iter().any(|known| known.eq_ignore_ascii_case(end))
}

/// The files of a project, or nothing when its folder is not there now.
pub(super) fn list(folder: &Path) -> Option<Vec<ProjectFile>> {
	if !folder.is_dir() {
		return None;
	}
	let found = match Tree::read(folder, None) {
		Ok(tree) => tree.files().map(Box::from).collect(),
		Err(_) => walk(folder),
	};
	let files = found.into_iter().map(|path: Box<str>| ProjectFile {
		size: (!is_text(&path))
			.then(|| fs::symlink_metadata(folder.join(&*path)).ok())
			.flatten()
			.filter(fs::Metadata::is_file)
			.map(|about| about.len()),
		path,
	});
	Some(files.collect())
}

fn walk(root: &Path) -> Vec<Box<str>> {
	let mut found = Vec::new();
	let mut folders: Vec<(PathBuf, String)> = vec![(root.to_owned(), String::new())];
	while let Some((folder, prefix)) = folders.pop() {
		for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
			let (Ok(kind), Ok(name)) = (entry.file_type(), entry.file_name().into_string()) else {
				continue;
			};
			if name.starts_with('.') {
				continue;
			}
			if kind.is_file() {
				found.push(format!("{prefix}{name}").into());
				if found.len() == MOST {
					return found;
				}
			} else if kind.is_dir()
				&& !LEFT_BY_TOOLS.contains(&&*name)
				&& prefix.matches('/').count() < DEEPEST
			{
				folders.push((entry.path(), format!("{prefix}{name}/")));
			}
		}
	}
	found.sort_unstable();
	found
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::project::testing::Folder;

	fn paths(files: &[ProjectFile]) -> Vec<&str> {
		files.iter().map(|file| &*file.path).collect()
	}

	#[test]
	fn a_folder_without_git_has_files_too_but_not_what_tools_leave() {
		let folder = Folder::new();
		for path in [
			"src/a.rs",
			"b.md",
			".hidden",
			".cache/c",
			"web/node_modules/d.js",
		] {
			folder.write(path, "x");
		}
		// A link could lead out of the project, or around for ever.
		std::os::unix::fs::symlink("..", folder.path().join("up")).unwrap();
		assert_eq!(paths(&list(folder.path()).unwrap()), ["b.md", "src/a.rs"]);
	}

	#[test]
	fn a_repository_lists_what_git_sees_and_how_big_its_pictures_are() {
		let folder = Folder::repository();
		folder.write(".gitignore", "out\n");
		folder.write("out/a.js", "x");
		folder.write("photo.JPG", "12345");
		folder.write("a.txt", "12345");
		let files = list(folder.path()).unwrap();
		assert_eq!(paths(&files), [".gitignore", "a.txt", "photo.JPG"]);
		let sizes: Vec<_> = files.iter().map(|file| file.size).collect();
		assert_eq!(sizes, [None, None, Some(5)]);
	}
}
