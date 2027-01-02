use std::{fs, path::Path};

use serde::{Deserialize, Serialize};

use super::{
	Error,
	cli::{checked_revision, git},
};

/// Folders of a project without git that nobody wrote by hand.
const NOT_SEEN: [&str; 3] = [".git", "node_modules", "__pycache__"];
/// Without git a folder can be anything, even the whole disk.
const MOST_FILES: usize = 200_000;

/// The files of a project, without what git ignores.
///
/// It keeps only their paths, and says what is inside a folder when asked, so a large project
/// costs nothing until it is opened.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Tree {
	/// From the project's folder, with `/`, in byte order.
	paths: Vec<Box<str>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeEntry {
	pub name: String,
	/// From the project's folder, with `/` and without one at the end.
	pub path: String,
	pub folder: bool,
}

impl Tree {
	/// The files as they are in `folder` now, or as `revision` has them.
	pub fn read(folder: &Path, revision: Option<&str>) -> Result<Self, Error> {
		let Some(revision) = revision else {
			return Self::present(folder).map(|(tree, _)| tree);
		};
		let listed = git(
			folder,
			&[
				"ls-tree",
				"-r",
				"-z",
				"--name-only",
				"--end-of-options",
				checked_revision(revision)?,
			],
		)?;
		Ok(Self::from_paths(split(&listed)))
	}

	/// The files as they are in `folder` now, and apart those that git does not keep yet.
	pub(crate) fn present(folder: &Path) -> Result<(Self, Vec<Box<str>>), Error> {
		let listed = git(
			folder,
			&[
				"ls-files",
				"-z",
				"-t",
				"-c",
				"-o",
				"-d",
				"--exclude-standard",
			],
		)?;
		let (mut paths, mut gone, mut new) = (Vec::new(), Vec::new(), Vec::new());
		for path in split(&listed) {
			match path.split_at_checked(2) {
				Some(("R ", path)) => gone.push(Box::from(path)),
				Some(("? ", path)) => {
					new.push(Box::from(path));
					paths.push(Box::from(path));
				}
				// Left out of the folder on purpose, in a repository that is not whole in it.
				Some(("S ", _)) | None => {}
				Some((_, path)) => paths.push(Box::from(path)),
			}
		}
		gone.sort_unstable();
		let mut tree = Self::from_paths(paths);
		tree.paths.retain(|path| gone.binary_search(path).is_err());
		Ok((tree, new))
	}

	/// The files of a folder without git, which does not say what is not worth seeing.
	pub(crate) fn walk(folder: &Path) -> Result<Self, Error> {
		let mut paths = Vec::new();
		let mut folders = vec![String::new()];
		while let Some(inside) = folders.pop() {
			let entries = match fs::read_dir(folder.join(&inside)) {
				Ok(entries) => entries,
				Err(_) if inside.is_empty() => return Err(Error::NotFound),
				// One that is closed, or that has just gone, is not a reason to show none.
				Err(_) => continue,
			};
			for entry in entries.flatten() {
				let Ok(name) = entry.file_name().into_string() else {
					continue;
				};
				let path = format!("{inside}{name}");
				match entry.file_type() {
					Ok(kind) if kind.is_dir() => {
						if !NOT_SEEN.contains(&name.as_str()) {
							folders.push(path + "/");
						}
					}
					Ok(_) if paths.len() < MOST_FILES => paths.push(path.into()),
					_ => {}
				}
			}
			if paths.len() == MOST_FILES {
				break;
			}
		}
		Ok(Self::from_paths(paths))
	}

	pub(crate) fn from_paths(mut paths: Vec<Box<str>>) -> Self {
		paths.sort_unstable();
		paths.dedup();
		Self { paths }
	}

	/// How many files there are.
	pub fn len(&self) -> usize {
		self.paths.len()
	}

	pub fn is_empty(&self) -> bool {
		self.paths.is_empty()
	}

	pub fn files(&self) -> impl Iterator<Item = &str> {
		self.paths.iter().map(|path| &**path)
	}

	/// What is directly inside `folder`, which is empty for the project itself: folders first,
	/// then files, both by name without minding capitals.
	pub fn children(&self, folder: &str) -> Vec<TreeEntry> {
		let prefix = match folder.trim_end_matches('/') {
			"" => String::new(),
			folder => format!("{folder}/"),
		};
		let mut at = self.paths.partition_point(|path| **path < *prefix);
		let mut entries = Vec::new();
		while let Some(rest) = self
			.paths
			.get(at)
			.and_then(|path| path.strip_prefix(&prefix))
		{
			let (name, inside) = match rest.split_once('/') {
				Some((name, _)) => (name, true),
				None => (rest, false),
			};
			entries.push(TreeEntry {
				name: name.to_owned(),
				path: format!("{prefix}{name}"),
				folder: inside,
			});
			at = if inside {
				// '0' follows '/', so this is the first path after all that is inside.
				let after = format!("{prefix}{name}0");
				at + self.paths[at..].partition_point(|path| **path < *after)
			} else {
				at + 1
			};
		}
		entries.sort_by_cached_key(|entry| {
			(!entry.folder, entry.name.to_lowercase(), entry.name.clone())
		});
		entries
	}

	/// The files whose path has `query` in it, without minding capitals: first those that have it
	/// in their name.
	pub fn find(&self, query: &str, limit: usize) -> Vec<&str> {
		let query = query.to_lowercase();
		let mut by_name = Vec::new();
		let mut by_path = Vec::new();
		for path in self.files() {
			let name = path.rsplit('/').next().unwrap_or(path);
			if name.to_lowercase().contains(&query) {
				by_name.push(path);
				if by_name.len() == limit {
					break;
				}
			} else if by_path.len() < limit && path.to_lowercase().contains(&query) {
				by_path.push(path);
			}
		}
		by_name.extend(by_path);
		by_name.truncate(limit);
		by_name
	}
}

/// A name that is not UTF-8 could not be opened again, so it is left out.
fn split(listed: &[u8]) -> Vec<Box<str>> {
	listed
		.split(|byte| *byte == 0)
		.filter_map(|path| std::str::from_utf8(path).ok())
		// A repository inside this one is listed as a folder.
		.map(|path| path.trim_end_matches('/'))
		.filter(|path| !path.is_empty())
		.map(Box::from)
		.collect()
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::project::testing::Folder;

	fn names(tree: &Tree, folder: &str) -> Vec<String> {
		let entries = tree.children(folder);
		entries.into_iter().map(|entry| entry.name).collect()
	}

	#[test]
	fn folders_come_first_and_ignored_and_deleted_files_are_not_there() {
		let project = Folder::repository();
		for path in [
			"src/receta/Pasos.tsx",
			"src/App.tsx",
			"src/main.tsx",
			"src-old/a",
			"src.md",
			".gitignore",
			"README.md",
			"gone.txt",
		] {
			project.write(path, "x");
		}
		project.write(".gitignore", "node_modules\n");
		project.write("node_modules/dep/index.js", "x");
		project.commit("one");
		std::fs::remove_file(project.path().join("gone.txt")).unwrap();
		project.write("src/new.ts", "x");

		let tree = Tree::read(project.path(), None).unwrap();
		assert_eq!(
			names(&tree, ""),
			["src", "src-old", ".gitignore", "README.md", "src.md"]
		);
		assert_eq!(
			names(&tree, "src"),
			["receta", "App.tsx", "main.tsx", "new.ts"]
		);
		assert_eq!(tree.find("pas", 5), ["src/receta/Pasos.tsx"]);

		let committed = Tree::read(project.path(), Some("HEAD")).unwrap();
		assert!(names(&committed, "").contains(&"gone.txt".to_owned()));
		assert!(!names(&committed, "src").contains(&"new.ts".to_owned()));
	}

	#[test]
	fn a_folder_without_git_is_walked() {
		let project = Folder::new();
		for path in ["a/b/c", "a/d", "e", "node_modules/x/y"] {
			project.write(path, "x");
		}
		std::os::unix::fs::symlink(project.path(), project.path().join("a/loop")).unwrap();
		let tree = Tree::walk(project.path()).unwrap();
		assert_eq!(
			tree.files().collect::<Vec<_>>(),
			["a/b/c", "a/d", "a/loop", "e"]
		);
	}

	#[test]
	fn a_revision_is_never_an_option() {
		let project = Folder::repository();
		assert_eq!(
			Tree::read(project.path(), Some("--help")),
			Err(Error::NotFound)
		);
	}
}
