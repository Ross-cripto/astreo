//! Choosing a folder of the computer that has the projects from another, which can't open its window
//! to choose one.

use std::{
	env, fs, io,
	path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

const MOST: usize = 2000;

/// What is inside a folder, without its files.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folders {
	pub at: PathBuf,
	pub inside: Vec<Folder>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folder {
	pub name: String,
	/// It has a repository of git.
	pub git: bool,
}

impl Folders {
	/// Of the home of the person, unless it is another that is asked for.
	pub(super) fn of(at: Option<PathBuf>) -> io::Result<Self> {
		let at = (at.or_else(env::home_dir)).ok_or(io::ErrorKind::NotFound)?;
		let listed = fs::read_dir(&at)?;
		let mut inside: Vec<Folder> = (listed.filter_map(Result::ok))
			.filter(|entry| is_folder(&entry.path()))
			.filter_map(|entry| {
				let name = entry.file_name().into_string().ok()?;
				let git = entry.path().join(".git").exists();
				(!name.starts_with('.')).then_some(Folder { name, git })
			})
			.take(MOST)
			.collect();
		inside.sort_by_cached_key(|folder| folder.name.to_lowercase());
		Ok(Self { at, inside })
	}
}

/// On macOS an app is one too, for the system and not for the person.
fn is_folder(path: &Path) -> bool {
	path.is_dir() && path.extension().is_none_or(|end| end != "app")
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn only_the_folders_are_told() {
		let home = tempfile::tempdir().unwrap();
		for folder in ["b/.git", "A", ".hidden", "Some.app"] {
			fs::create_dir_all(home.path().join(folder)).unwrap();
		}
		fs::write(home.path().join("file"), "").unwrap();
		let found = Folders::of(Some(home.path().into())).unwrap();
		let found: Vec<_> = (found.inside.iter())
			.map(|folder| (&*folder.name, folder.git))
			.collect();
		assert_eq!(found, [("A", false), ("b", true)]);
		assert!(Folders::of(Some(home.path().join("nothing"))).is_err());
	}
}
