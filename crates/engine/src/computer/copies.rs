use std::{
	collections::HashSet,
	ffi::OsString,
	fs,
	os::unix::fs::MetadataExt,
	path::{Path, PathBuf},
	sync::mpsc,
};

use super::{ComputerFailure, Copies};
use crate::{GitError, Repository, Update, WorkCopy, desk::APART, engine::State};

/// What is of the tasks in the list.
struct Kept {
	/// Each project, and the branches its tasks are in.
	projects: Vec<(PathBuf, HashSet<String>)>,
	/// The folders where the tasks have their homes, and which of them stay.
	homes: Vec<PathBuf>,
	tasks: HashSet<OsString>,
	/// A task is getting its first copy, and nobody knows yet which one is it.
	making: bool,
}

impl State {
	/// Where the copies of every project are, next to the database.
	pub(crate) fn copies_folder(&self) -> Option<PathBuf> {
		Some(self.data_folder()?.join("copies"))
	}

	pub(crate) fn measure_copies(&mut self) {
		let Some(folder) = self.copies_folder() else {
			return;
		};
		let kept = self.kept(&folder);
		self.work(
			"copies",
			move || measure(&folder, &kept),
			|state, copies| state.change_computer(|computer| computer.copies = copies),
		);
	}

	/// Deletes the copies and the homes of the tasks that are not in the list. The work of each one
	/// stays in its project, and its copy comes back with it if the person brings the task back.
	pub(crate) fn delete_closed_copies(&mut self) {
		let Some(folder) = self.copies_folder() else {
			self.change_computer(|computer| {
				if let Some(copies) = &mut computer.copies {
					copies.closed = 0;
				}
			});
			return;
		};
		let back = self.back();
		self.change_computer(|computer| {
			if let Some(copies) = &mut computer.copies {
				copies.deleting = true;
			}
		});
		self.work_or(
			"copies",
			move || {
				let kept = || {
					let (say, said) = mpsc::channel();
					let folder = folder.clone();
					back.apply(move |state| _ = say.send(state.kept(&folder)));
					said.recv().ok()
				};
				let left = delete(&folder, &kept);
				(kept().and_then(|kept| measure(&folder, &kept)), left)
			},
			|state, (copies, left)| {
				state.change_computer(|computer| computer.copies = copies);
				if left > 0 {
					let failure = ComputerFailure::CopiesKept { count: left };
					state.tell(Update::Failed(failure.into()));
				}
			},
			|state| {
				state.change_computer(|computer| {
					if let Some(copies) = &mut computer.copies {
						copies.deleting = false;
					}
				});
			},
		);
	}

	fn kept(&self, copies: &Path) -> Kept {
		let world = &self.data.world;
		let projects = world.projects.iter();
		Kept {
			projects: projects
				.filter(|project| project.git && !project.missing)
				.map(|project| {
					let branches = project.tasks.iter().filter_map(|task| task.branch.clone());
					(project.path.clone(), branches.collect())
				})
				.collect(),
			homes: ["tasks", APART]
				.map(|name| copies.with_file_name(name))
				.into(),
			tasks: world
				.tasks()
				.map(|task| task.id.0.to_string().into())
				.collect(),
			making: self.is_making_copies(),
		}
	}
}

impl Kept {
	/// The copies of each project, or why they are not known.
	fn copies(
		&self,
		folder: &Path,
	) -> impl Iterator<Item = (&Path, Result<(Repository, Vec<WorkCopy>), GitError>)> {
		self.projects.iter().map(move |(project, _)| {
			let copies = Repository::open(project, folder)
				.and_then(|repository| Ok((repository.copies()?, repository)))
				.map(|(copies, repository)| (repository, copies));
			(project.as_path(), copies)
		})
	}

	/// Whether a copy is of a task in the list.
	fn is_open(&self, project: &Path, copy: &WorkCopy) -> bool {
		let mut projects = self.projects.iter();
		projects.any(|(path, branches)| path == project && branches.contains(&copy.branch))
	}

	/// The home of each task, and whether it is in the list.
	fn homes(&self) -> Vec<(PathBuf, bool)> {
		let homes = self.homes.iter().flat_map(fs::read_dir).flatten();
		homes
			.flatten()
			.map(|home| (home.path(), self.tasks.contains(&home.file_name())))
			.collect()
	}
}

/// There is none while there are no copies.
fn measure(folder: &Path, kept: &Kept) -> Option<Copies> {
	let copies = kept.copies(folder).flat_map(|(project, copies)| {
		let copies = copies.map(|(_, copies)| copies).unwrap_or_default();
		copies.into_iter().map(move |copy| {
			let open = kept.is_open(project, &copy);
			(copy.root, open)
		})
	});
	let mut found = None;
	for (folder, open) in copies.chain(kept.homes()) {
		let found = found.get_or_insert_with(Copies::default);
		let size = size(&folder);
		if open {
			found.open += size;
		} else {
			found.closed += size;
		}
	}
	found
}

/// Says how many could not be deleted. What is `kept` is asked again right before each one: a task can have
/// come back to the list.
fn delete(folder: &Path, kept: &dyn Fn() -> Option<Kept>) -> usize {
	let Some(known) = kept() else {
		return 0;
	};
	let mut left = 0;
	for (project, copies) in known.copies(folder) {
		let (repository, copies) = match copies {
			Ok(copies) => copies,
			Err(GitError::NotARepository | GitError::Gone) => continue,
			Err(_) => {
				left += 1;
				continue;
			}
		};
		for copy in copies.iter().filter(|copy| !known.is_open(project, copy)) {
			let unused = || kept().is_some_and(|now| !now.making && !now.is_open(project, copy));
			match repository.put_away(copy, unused) {
				Ok(()) | Err(GitError::Gone) => {}
				Err(_) => left += 1,
			}
		}
	}
	for (home, _) in known.homes().iter().filter(|(_, open)| !open) {
		let name = home.file_name().unwrap_or_default();
		if kept().is_some_and(|now| !now.tasks.contains(name)) {
			left += usize::from(fs::remove_dir_all(home).is_err());
		}
	}
	left
}

/// What a folder takes in the disk. A file with two names counts once, and links are not followed.
fn size(folder: &Path) -> u64 {
	let mut seen = HashSet::new();
	let mut total = 0;
	let mut folders = vec![folder.to_owned()];
	while let Some(folder) = folders.pop() {
		let entries = fs::read_dir(&folder).into_iter().flatten().flatten();
		for entry in entries {
			let Ok(data) = entry.metadata() else {
				continue;
			};
			if data.is_dir() {
				folders.push(entry.path());
			} else if data.nlink() < 2 || seen.insert((data.dev(), data.ino())) {
				total += data.blocks() * 512;
			}
		}
	}
	total
}

#[cfg(test)]
mod tests {
	use std::process::Command;

	use super::*;
	use crate::Start;

	fn git(folder: &Path, arguments: &[&str]) {
		let done = Command::new("git")
			.current_dir(folder)
			.env("GIT_CONFIG_GLOBAL", "/dev/null")
			.env("GIT_CONFIG_NOSYSTEM", "1")
			.args(["-c", "user.name=a", "-c", "user.email=a@example.com"])
			.args(arguments)
			.output()
			.unwrap();
		assert!(done.status.success(), "{done:?}");
	}

	#[test]
	fn deletes_what_closed_tasks_take_and_keeps_their_work() {
		let place = tempfile::tempdir().unwrap();
		let (project, folder) = (place.path().join("recetario"), place.path().join("copies"));
		fs::create_dir(&project).unwrap();
		git(&project, &["init", "-q", "-b", "main"]);
		fs::write(project.join("one.txt"), "one\n").unwrap();
		git(&project, &["add", "."]);
		git(&project, &["commit", "-q", "-m", "one"]);

		let repository = Repository::open(&project, &folder).unwrap();
		let [open, closed, unsaved] = ["open", "closed", "unsaved"]
			.map(|title| repository.create(title, Start::CheckedOut).unwrap());
		fs::write(unsaved.root.join("two.txt"), "only here\n").unwrap();
		let homes = place.path().join("tasks");
		for task in ["1", "2"] {
			fs::create_dir_all(homes.join(task)).unwrap();
			fs::write(homes.join(task).join("cache"), "x").unwrap();
		}
		let kept = |making| Kept {
			projects: vec![(project.clone(), HashSet::from([open.branch.clone()]))],
			homes: vec![homes.clone()],
			tasks: HashSet::from(["1".into()]),
			making,
		};

		let before = measure(&folder, &kept(false)).unwrap();
		assert!(before.open > 0 && before.closed > before.open);
		// One of them can be of a task that starts right now.
		assert_eq!(delete(&folder, &|| Some(kept(true))), 2);
		assert!(unsaved.root.exists() && closed.root.exists());
		assert_eq!(delete(&folder, &|| Some(kept(false))), 0);
		assert!(open.root.exists() && !unsaved.root.exists() && !closed.root.exists());
		assert!(homes.join("1").exists() && !homes.join("2").exists());
		let after = measure(&folder, &kept(false)).unwrap();
		assert_eq!((after.open, after.closed), (before.open, 0));

		assert!(repository.recover(&unsaved).unwrap());
		let saved = fs::read_to_string(unsaved.root.join("two.txt")).unwrap();
		assert_eq!(saved, "only here\n");
	}

	#[test]
	fn without_copies_there_is_nothing_to_say() {
		let place = tempfile::tempdir().unwrap();
		let kept = Kept {
			projects: vec![(place.path().into(), HashSet::new())],
			homes: vec![place.path().join("tasks")],
			tasks: HashSet::new(),
			making: false,
		};
		assert_eq!(measure(&place.path().join("copies"), &kept), None);
	}
}
