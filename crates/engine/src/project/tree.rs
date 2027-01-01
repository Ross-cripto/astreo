use std::path::Path;

use super::{
	Error,
	cli::{checked_revision, git},
};

/// The files of a project, without what git ignores.
///
/// It keeps only their paths, and says what is inside a folder when asked, so a large project
/// costs nothing until it is opened.
#[derive(Clone, Debug, Default, PartialEq)]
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
			let present = git(
				folder,
				&["ls-files", "-z", "-c", "-o", "--exclude-standard"],
			)?;
			let deleted = git(folder, &["ls-files", "-z", "-d"])?;
			let mut paths = split(&present);
			paths.sort_unstable();
			paths.dedup();
			let mut deleted = split(&deleted);
			deleted.sort_unstable();
			paths.retain(|path| deleted.binary_search(path).is_err());
			return Ok(Self { paths });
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
	fn a_revision_is_never_an_option() {
		let project = Folder::repository();
		assert_eq!(
			Tree::read(project.path(), Some("--help")),
			Err(Error::NotFound)
		);
	}
}
