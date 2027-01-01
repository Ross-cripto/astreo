use super::*;

#[test]
fn a_snapshot_touches_nothing_and_going_back_can_be_undone() {
	let project = Project::new();
	let repository = project.open();
	let copy = repository.create("one", Start::CheckedOut).unwrap();
	let root = &copy.root;
	write(root, "src/a.ts", "turn one");
	write(root, "new/one.txt", "one");
	git(root, &["add", "src/a.ts"]);
	let before = || {
		(
			git(root, &["status", "--porcelain"]),
			git(
				root,
				&["log", "--all", "--format=%H", "--exclude=refs/astreo/*"],
			),
			git(root, &["rev-parse", "HEAD"]),
		)
	};
	let (status, _, head) = before();
	let one = repository.snapshot(&copy).unwrap();
	assert_eq!((before().0, before().2), (status, head.clone()));
	assert_eq!(repository.snapshot(&copy).unwrap(), one);

	write(root, "src/a.ts", "turn two");
	fs::remove_dir_all(root.join("new")).unwrap();
	fs::remove_file(root.join("src/b.ts")).unwrap();
	write(root, "two.txt", "two");
	write(root, "node_modules/x/index.js", "library");
	let commit = commit(root, "turn two");
	write(root, "two.txt", "two, changed");

	let back = repository.go_back(&copy, &one).unwrap();
	assert_eq!(read(root, "src/a.ts"), "turn one");
	assert_eq!(read(root, "src/b.ts"), "export const b = 1;\n");
	assert_eq!(read(root, "new/one.txt"), "one");
	assert!(!root.join("two.txt").exists());
	assert_eq!(read(root, "node_modules/x/index.js"), "library");
	assert_eq!(git(root, &["rev-parse", "one"]), head);
	assert_eq!(
		git(root, &["status", "--porcelain"]),
		" M src/a.ts\n?? new/"
	);

	let again = repository.go_back(&copy, &back).unwrap();
	assert_eq!(read(root, "two.txt"), "two, changed");
	assert_eq!(read(root, "src/a.ts"), "turn two");
	assert!(!root.join("new").exists() && !root.join("src/b.ts").exists());
	assert_eq!(git(root, &["rev-parse", "one"]), commit);
	assert_eq!(git(root, &["status", "--porcelain"]), " M two.txt");
	assert_eq!(read(root, ".gitignore"), "node_modules/\n*.log\n");
	repository.go_back(&copy, &again).unwrap();
	assert_eq!(read(root, "src/a.ts"), "turn one");

	assert_eq!(repository.go_back(&copy, &head), Err(GitError::Gone));
}

#[test]
fn commits_a_server_has_are_not_undone() {
	let server = Project::new();
	git(
		&server.folder,
		&["config", "receive.denyCurrentBranch", "ignore"],
	);
	let project = Project::empty();
	git(
		&project.folder,
		&["clone", "-q", server.folder.to_str().unwrap(), "."],
	);
	let repository = project.open();
	let copy = repository.create("one", Start::CheckedOut).unwrap();
	let one = repository.snapshot(&copy).unwrap();
	write(&copy.root, "src/a.ts", "two");
	let pushed = commit(&copy.root, "two");
	git(&copy.root, &["push", "-q", "origin", "one"]);
	repository.go_back(&copy, &one).unwrap();
	assert_eq!(git(&copy.root, &["rev-parse", "HEAD"]), pushed);
	assert_eq!(read(&copy.root, "src/a.ts"), "export const a = 1;\n");
	assert!(repository.state(&copy).unwrap().on_server);
}

#[test]
fn a_file_that_became_ignored_is_not_lost() {
	let project = Project::new();
	let repository = project.open();
	let copy = repository.create("one", Start::CheckedOut).unwrap();
	write(&copy.root, "notes.txt", "first");
	let one = repository.snapshot(&copy).unwrap();
	write(&copy.root, "notes.txt", "second");
	write(&copy.root, ".gitignore", "notes.txt\n");
	let back = repository.go_back(&copy, &one).unwrap();
	assert_eq!(read(&copy.root, "notes.txt"), "first");
	repository.go_back(&copy, &back).unwrap();
	assert_eq!(read(&copy.root, "notes.txt"), "second");
}
