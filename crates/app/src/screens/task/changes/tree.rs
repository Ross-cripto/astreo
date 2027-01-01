//! The files of a change inside their folders.

use std::collections::HashSet;

use astreo_engine::Changes;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Branch {
	Folder {
		/// From the project's folder, without a `/` at the end.
		path: String,
		depth: usize,
	},
	File {
		file: usize,
		depth: usize,
	},
}

#[derive(Default)]
struct Folder<'a> {
	path: &'a str,
	folders: Vec<Self>,
	/// The place of each file in the change, and its name.
	files: Vec<(usize, &'a str)>,
}

impl<'a> Folder<'a> {
	fn add(&mut self, file: usize, path: &'a str) {
		let mut folder = self;
		let mut start = 0;
		while let Some(end) = path[start..].find('/').map(|at| start + at) {
			let name = &path[..end];
			let at = folder.folders.iter().position(|inner| inner.path == name);
			let at = at.unwrap_or_else(|| {
				folder.folders.push(Self {
					path: name,
					..Self::default()
				});
				folder.folders.len() - 1
			});
			folder = &mut folder.folders[at];
			start = end + 1;
		}
		folder.files.push((file, &path[start..]));
	}

	fn write(mut self, depth: usize, closed: &HashSet<String>, branches: &mut Vec<Branch>) {
		for folder in self.folders {
			branches.push(Branch::Folder {
				path: folder.path.to_owned(),
				depth,
			});
			if !closed.contains(folder.path) {
				folder.write(depth + 1, closed, branches);
			}
		}
		self.files.sort_by_key(|(_, name)| name.to_lowercase());
		let files = self.files.into_iter();
		branches.extend(files.map(|(file, _)| Branch::File { file, depth }));
	}
}

/// The folders, and the files of those that are not closed.
pub fn branches(changes: &Changes, closed: &HashSet<String>) -> Vec<Branch> {
	let mut root = Folder::default();
	for (file, change) in changes.files.iter().enumerate() {
		root.add(file, &change.path);
	}
	let mut branches = Vec::new();
	root.write(0, closed, &mut branches);
	branches
}

/// The files in the order the tree has them.
pub fn order(changes: &Changes) -> Vec<usize> {
	let branches = branches(changes, &HashSet::new()).into_iter();
	branches
		.filter_map(|branch| match branch {
			Branch::File { file, .. } => Some(file),
			Branch::Folder { .. } => None,
		})
		.collect()
}
