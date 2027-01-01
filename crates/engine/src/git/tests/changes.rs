use std::os::unix::fs::{PermissionsExt, symlink};

use super::*;
use crate::{Changes, Fate, FileChange, LineChange, Row, Unshown};

/// Each file as `<sign> <path> +<added> -<removed>`.
pub(super) fn told(changes: &Changes) -> Vec<String> {
	let files = changes.files.iter();
	files
		.map(|file| {
			let sign = match &file.fate {
				Fate::Modified => "M".to_owned(),
				Fate::Added => "A".to_owned(),
				Fate::Removed => "D".to_owned(),
				Fate::Renamed { from } => format!("R {from}"),
			};
			format!("{sign} {} +{} -{}", file.path, file.added, file.removed)
		})
		.collect()
}

pub(super) fn lines(file: &FileChange) -> Vec<(u32, &str)> {
	let rows = file.rows.iter();
	rows.filter_map(|row| match row {
		Row::Line(line) => Some((line.number, &*line.code.text)),
		Row::Fold { .. } => None,
	})
	.collect()
}

pub(super) fn numbers(from: usize, to: usize) -> String {
	(from..=to).map(|line| format!("line {line}\n")).collect()
}

#[test]
fn all_that_can_happen_to_a_file() {
	let project = Project::new();
	let person = &project.folder;
	write(person, "gone", "1\n2\n");
	write(person, "moved/old.txt", &numbers(1, 20));
	write(person, "same", "1\n");
	write(person, "script", "1\n");
	write(person, "picture", "\0one");
	write(person, "committed", "1\n");
	commit(person, "more");
	let repository = project.open();
	let copy = repository.create("one", Start::CheckedOut).unwrap();
	let root = &copy.root;
	assert_eq!(repository.changes(&copy, &Ticks::new()).unwrap().files, []);

	write(root, "committed", "1\n2\n");
	commit(root, "work");
	fs::remove_file(root.join("gone")).unwrap();
	fs::rename(root.join("moved"), root.join("here")).unwrap();
	write(root, "here/old.txt", &numbers(2, 20));
	write(root, "same", "1\n");
	write(root, "picture", "\0two");
	write(root, "huge", &"x\n".repeat(3 * 1024 * 1024));
	write(root, "ñandú/with\ttab \"quotes\"\n", "a");
	write(root, "x.log", "ignored");
	write(root, "src/a.ts", "export const b = 1;\n");
	let script = root.join("script");
	fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
	symlink("/etc/hosts", root.join("link")).unwrap();
	let inner = root.join("inner");
	fs::create_dir(&inner).unwrap();
	git(&inner, &["init", "-q"]);
	write(&inner, "a", "");

	let changes = repository.changes(&copy, &Ticks::new()).unwrap();
	assert_eq!(
		told(&changes),
		[
			"M committed +1 -0",
			"D gone +0 -2",
			"R moved/old.txt here/old.txt +0 -1",
			"A huge +0 -0",
			"A inner +0 -0",
			"A link +1 -0",
			"M picture +0 -0",
			"M script +0 -0",
			"M src/a.ts +1 -1",
			"A ñandú/with\ttab \"quotes\"\n +1 -0",
		]
	);
	let file = |path: &str| changes.files.iter().find(|file| file.path == path).unwrap();
	assert_eq!(file("huge").unshown, Some(Unshown::TooLarge));
	assert_eq!(file("inner").unshown, Some(Unshown::Repository));
	assert_eq!(file("picture").unshown, Some(Unshown::Binary));
	assert_eq!(lines(file("link")), [(1, "/etc/hosts")]);
	let [Row::Line(old), Row::Line(new)] = &file("src/a.ts").rows[..] else {
		panic!();
	};
	assert_eq!(
		(old.change, new.change),
		(LineChange::Removed, LineChange::Added)
	);
	assert_eq!((old.words.len(), new.words.len()), (1, 1));
	assert_eq!((&old.words[0], &new.words[0]), (&(13..14), &(13..14)));
	assert_eq!((new.code.spans[0].start, new.code.spans[0].end), (0, 6));
}

#[test]
fn a_whole_file() {
	let project = Project::new();
	write(&project.folder, "long", &numbers(1, 40));
	commit(&project.folder, "long");
	let repository = project.open();
	let copy = repository.create("one", Start::CheckedOut).unwrap();
	let file = repository.file(&copy, "long").unwrap();
	assert_eq!((lines(&file).len(), file.added), (40, 0));
	fs::rename(copy.root.join("long"), copy.root.join("other")).unwrap();
	write(&copy.root, "other", &numbers(1, 41));
	let file = repository.file(&copy, "other").unwrap();
	assert_eq!(
		(lines(&file).len(), file.rows.len(), file.added),
		(41, 41, 1)
	);
	for path in ["long", "no", "../../../recetas/long", "/etc/hosts", "src"] {
		assert_eq!(repository.file(&copy, path), Err(GitError::Gone), "{path}");
	}
}

#[test]
fn a_ticked_file_stays_read_until_it_changes() {
	let project = Project::new();
	let repository = project.open();
	let copy = repository.create("one", Start::CheckedOut).unwrap();
	write(&copy.root, "src/a.ts", "2");
	write(&copy.root, "src/b.ts", "2");
	let changes = repository.changes(&copy, &Ticks::new()).unwrap();
	assert_eq!(changes.read(), 0);
	let files = changes.files.iter();
	let ticks: Ticks = files
		.map(|file| (file.path.clone(), file.version))
		.collect();
	assert_eq!(repository.changes(&copy, &ticks).unwrap().read(), 2);
	write(&copy.root, "src/b.ts", "3");
	let changes = repository.changes(&copy, &ticks).unwrap();
	assert!(changes.files[0].read && !changes.files[1].read);
}

#[test]
fn what_comes_from_the_main_branch_is_not_work_of_the_task() {
	let project = Project::new();
	let repository = project.open();
	let copy = repository.create("one", Start::CheckedOut).unwrap();
	let changes = || told(&repository.changes(&copy, &Ticks::new()).unwrap());
	write(&copy.root, "mine", "1\n");
	commit(&copy.root, "mine");
	write(&project.folder, "theirs", "1\n");
	commit(&project.folder, "theirs");
	assert_eq!(changes(), ["A mine +1 -0"]);
	git(&copy.root, &["merge", "-q", "-m", "merge", "main"]);
	assert_eq!(changes(), ["A mine +1 -0"]);
	assert_eq!(repository.state(&copy).unwrap().ahead, 2);
	// The person takes what the task did: it is still what the task did.
	git(&project.folder, &["merge", "-q", "one"]);
	assert_eq!(changes(), ["A mine +1 -0"]);
}

#[test]
fn so_many_new_files_are_only_named() {
	let project = Project::new();
	let repository = project.open();
	let copy = repository.create("one", Start::CheckedOut).unwrap();
	write(&copy.root, "src/a.ts", "2");
	for file in 0..2001 {
		write(&copy.root, &format!("library/{file}.js"), "1");
	}
	let changes = repository.changes(&copy, &Ticks::new()).unwrap();
	assert_eq!(changes.files.len(), 2002);
	assert_eq!(changes.files[0].unshown, Some(Unshown::TooMany));
	assert_eq!(changes.files[2001].added, 1);
}
