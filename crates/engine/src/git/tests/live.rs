use crate::testing::PATIENCE;
use std::{
	sync::{
		Arc,
		mpsc::{self, Receiver},
	},
	time::Instant,
};

use super::{
	changes::{lines, numbers, told},
	*,
};
use crate::{Changes, Row};

type Told = Result<Arc<Changes>, GitError>;

struct Watch {
	copy: WorkCopy,
	watching: Watching,
	told: Receiver<Told>,
	_project: Project,
}

/// Much longer than it takes, for a computer that is doing other things.

impl Watch {
	fn new(one_by_one: bool, prepare: impl FnOnce(&Path)) -> Self {
		let project = Project::new();
		prepare(&project.folder);
		let repository = project.open();
		let copy = repository.create("one", Start::CheckedOut).unwrap();
		let (send, told) = mpsc::channel();
		let tell = move |told| send.send(told).is_ok();
		let watching = repository
			.watch_with(&copy, Ticks::new(), one_by_one, tell)
			.unwrap();
		Self {
			copy,
			watching,
			told,
			_project: project,
		}
	}

	/// Waits until what is told is this.
	#[track_caller]
	fn until(&self, is_it: impl Fn(&Changes) -> bool) -> Arc<Changes> {
		let end = Instant::now() + PATIENCE;
		let mut last = None;
		loop {
			let left = end.saturating_duration_since(Instant::now());
			match self.told.recv_timeout(left) {
				Ok(Ok(changes)) if is_it(&changes) => return changes,
				Ok(other) => last = Some(other.map(|changes| told(&changes))),
				Err(_) => panic!("the last was {last:?}"),
			}
		}
	}

	#[track_caller]
	fn until_told(&self, expected: &[&str]) -> Arc<Changes> {
		self.until(|changes| told(changes) == expected)
	}
}

fn both_ways(test: impl Fn(bool)) {
	for one_by_one in [false, true] {
		test(one_by_one);
	}
}

#[test]
fn each_change_is_told() {
	both_ways(|one_by_one| {
		let watch = Watch::new(one_by_one, |_| {});
		let root = &watch.copy.root;
		watch.until_told(&[]);
		write(root, "src/a.ts", "2\n");
		let first = watch.until_told(&["M src/a.ts +1 -1"]);
		write(root, "src/deep/er/new.ts", "1\n");
		let second = watch.until_told(&["M src/a.ts +1 -1", "A src/deep/er/new.ts +1 -0"]);
		assert!(Arc::ptr_eq(&first.files[0], &second.files[0]));
		write(root, "src/deep/er/new.ts", "1\n2\n");
		watch.until_told(&["M src/a.ts +1 -1", "A src/deep/er/new.ts +2 -0"]);
		fs::rename(root.join("src/deep"), root.join("src/far")).unwrap();
		watch.until_told(&["M src/a.ts +1 -1", "A src/far/er/new.ts +2 -0"]);
		write(root, "src/far/er/new.ts", "1\n");
		watch.until_told(&["M src/a.ts +1 -1", "A src/far/er/new.ts +1 -0"]);
		// As it was.
		write(root, "src/a.ts", "export const a = 1;\n");
		watch.until_told(&["A src/far/er/new.ts +1 -0"]);
		commit(root, "work");
		fs::remove_dir_all(root.join("src/far")).unwrap();
		watch.until_told(&[]);
		fs::write(root.join(".gitignore"), "").unwrap();
		write(root, "x.log", "1\n");
		watch.until_told(&["M .gitignore +0 -2", "A x.log +1 -0"]);
	});
}

#[test]
fn what_is_ignored_is_not_told() {
	both_ways(|one_by_one| {
		let watch = Watch::new(one_by_one, |_| {});
		let root = &watch.copy.root;
		watch.until_told(&[]);
		for file in 0..300 {
			write(root, &format!("node_modules/{}/{file}.js", file % 30), "1");
		}
		write(root, "src/a.ts", "2\n");
		let told = watch.told.recv_timeout(PATIENCE).unwrap().unwrap();
		assert_eq!(super::changes::told(&told), ["M src/a.ts +1 -1"]);
	});
}

#[test]
fn the_person_opens_folds_and_ticks_files() {
	let watch = Watch::new(false, |person| {
		write(person, "long", &numbers(1, 60));
		commit(person, "long");
	});
	watch.until_told(&[]);
	let text = numbers(1, 60).replace("line 30\n", "line thirty\n");
	write(&watch.copy.root, "long", &text);
	let changes = watch.until_told(&["M long +1 -1"]);
	assert_eq!(lines(&changes.files[0]).len(), 8);
	watch.watching.open(&changes.files[0], 0);
	let changes = watch.until(|changes| lines(&changes.files[0]).len() == 34);
	let fold = changes.files[0].rows.len() - 1;
	assert!(matches!(
		&changes.files[0].rows[fold],
		Row::Fold { count: 27, .. }
	));

	watch.watching.tick(&changes.files[0], true);
	watch.until(|changes| changes.read() == 1);
	// What was open stays open, and what changes has to be read again.
	write(&watch.copy.root, "long", &text.replace("line 31\n", ""));
	let changes = watch.until(|changes| changes.read() == 0);
	assert_eq!(lines(&changes.files[0]).len(), 35);
	let fold = changes.files[0].rows.len() - 1;
	watch.watching.open(&changes.files[0], fold);
	watch.until(|changes| changes.files[0].rows.len() == 61);
}

#[test]
fn it_ends_when_the_copy_is_gone_or_nobody_listens() {
	let watch = Watch::new(false, |_| {});
	watch.until_told(&[]);
	fs::remove_dir_all(&watch.copy.root).unwrap();
	let last = std::iter::from_fn(|| watch.told.recv_timeout(PATIENCE).ok()).last();
	assert_eq!(last, Some(Err(GitError::Gone)));

	let Watch { watching, told, .. } = Watch::new(false, |_| {});
	drop(watching);
	while told.recv_timeout(PATIENCE).is_ok() {}
	assert!(told.recv().is_err());
}
