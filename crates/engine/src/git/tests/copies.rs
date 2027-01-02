use std::{
	sync::atomic::{AtomicBool, Ordering},
	thread,
};

use super::*;

#[test]
fn a_copy_is_apart_from_the_folder_of_the_person() {
	let project = Project::new();
	write(&project.folder, "src/a.ts", "half done\n");
	write(&project.folder, "new.txt", "mine\n");
	git(&project.folder, &["stash", "push", "-q", "--", "src/a.ts"]);
	write(&project.folder, "src/b.ts", "staged\n");
	git(&project.folder, &["add", "src/b.ts"]);
	let status = git(&project.folder, &["status", "--porcelain"]);
	let index = fs::read(project.folder.join(".git/index")).unwrap();

	let repository = project.open();
	let copy = repository
		.create("Exportar a PDF", Start::CheckedOut)
		.unwrap();
	assert_eq!(copy.branch, "exportar-a-pdf");
	assert_eq!(copy.onto.as_deref(), Some("main"));
	assert_eq!(copy.root, project.copies.join("recetas/exportar-a-pdf"));
	assert_eq!(copy.folder, copy.root);
	assert_eq!(read(&copy.root, "src/b.ts"), "export const b = 1;\n");
	assert_eq!(
		git(&copy.root, &["branch", "--show-current"]),
		"exportar-a-pdf"
	);
	assert_eq!(repository.copies().unwrap(), std::slice::from_ref(&copy));

	let state = repository.state(&copy).unwrap();
	assert_eq!((state.files, state.ahead, state.behind), (0, 0, 0));
	assert_eq!(state.branch.as_deref(), Some("exportar-a-pdf"));
	assert!(!state.on_server);

	repository.remove(&copy, false).unwrap();
	assert!(!copy.root.exists());
	assert_eq!(repository.copies().unwrap(), []);
	assert_eq!(
		git(&project.folder, &["branch", "--format=%(refname:short)"]),
		"main"
	);
	assert_eq!(
		git(&project.folder, &["worktree", "list"]).lines().count(),
		1
	);

	assert_eq!(git(&project.folder, &["status", "--porcelain"]), status);
	assert_eq!(git(&project.folder, &["stash", "list"]).lines().count(), 1);
	assert_eq!(fs::read(project.folder.join(".git/index")).unwrap(), index);
}

#[test]
fn a_copy_is_not_gone_while_something_about_it_is_written() {
	let project = Project::new();
	let repository = project.open();
	let copy = repository.create("Menú", Start::CheckedOut).unwrap();
	let tree = repository.tree(&copy).unwrap();
	let is_done = AtomicBool::new(false);
	thread::scope(|scope| {
		scope.spawn(|| {
			for _ in 0..1000 {
				tree.origin.write(&tree.own).unwrap();
			}
			is_done.store(true, Ordering::Relaxed);
		});
		while !is_done.load(Ordering::Relaxed) {
			assert_eq!(repository.tree(&copy).err(), None);
		}
	});
}

#[test]
fn names_do_not_collide() {
	let project = Project::new();
	git(&project.folder, &["branch", "Menu"]);
	git(&project.folder, &["branch", "menu-2/part"]);
	let repository = project.open();
	let names = [(); 2].map(|()| repository.create("Menú", Start::CheckedOut).unwrap().branch);
	assert_eq!(names, ["menu-3", "menu-4"]);
}

#[test]
fn a_copy_starts_at_the_newest_main_branch() {
	let server = Project::new();
	let project = Project::empty();
	let from = server.folder.to_str().unwrap();
	git(&project.folder, &["clone", "-q", from, "."]);
	git(&project.folder, &["switch", "-q", "-c", "other"]);
	write(&project.folder, "other", "");
	let other = commit(&project.folder, "other");
	write(&server.folder, "more", "");
	let newest = commit(&server.folder, "more");
	git(&project.folder, &["fetch", "-q"]);

	let repository = project.open();
	let copy = repository.create("one", Start::DefaultBranch).unwrap();
	assert_eq!((copy.base, copy.onto.as_deref()), (newest, Some("main")));
	let copy = repository.create("two", Start::CheckedOut).unwrap();
	assert_eq!((copy.base, copy.onto.as_deref()), (other, Some("other")));

	git(&server.folder, &["switch", "-q", "-c", "theirs"]);
	write(&server.folder, "theirs", "");
	let theirs = commit(&server.folder, "theirs");
	git(&project.folder, &["fetch", "-q"]);
	let mut branches = repository.branches().unwrap();
	branches.sort();
	assert_eq!(branches, ["main", "other", "theirs"]);
	let of = |branch: &str| Start::Branch(branch.into());
	let copy = repository.create("three", of("theirs")).unwrap();
	assert_eq!((copy.base, copy.onto.as_deref()), (theirs, Some("theirs")));
	assert!(repository.create("four", of("gone")).is_err());
}

#[test]
fn a_project_can_be_a_folder_of_its_repository() {
	let project = Project::new();
	let app = project.folder.join("src");
	let repository = Repository::open(&app, &project.copies).unwrap();
	let copy = repository.create("one", Start::CheckedOut).unwrap();
	assert_eq!(copy.folder, copy.root.join("src"));
	assert_eq!(repository.copies().unwrap(), [copy]);

	let stranger = project.folder.join("apart");
	fs::create_dir(&stranger).unwrap();
	let repository = Repository::open(&stranger, &project.copies).unwrap();
	let error = repository.create("one", Start::CheckedOut).unwrap_err();
	assert_eq!(error, GitError::NotARepository);
}

#[test]
fn what_cannot_have_a_copy_says_why() {
	let project = Project::empty();
	let open = || Repository::open(&project.folder, &project.copies);
	assert_eq!(open().err(), Some(GitError::NotARepository));
	git(&project.folder, &["init", "-q"]);
	let error = open().unwrap().create("one", Start::DefaultBranch);
	assert_eq!(error, Err(GitError::NoCommits));
	let gone = Repository::open(&project.folder.join("no"), &project.copies);
	assert_eq!(gone.err(), Some(GitError::Gone));
}

#[test]
fn work_that_is_nowhere_else_is_not_removed() {
	let project = Project::new();
	let repository = project.open();
	let copy = repository.create("one", Start::CheckedOut).unwrap();
	write(&copy.root, "new", "1");
	write(&copy.root, "src/a.ts", "2");
	write(&copy.root, "x.log", "ignored");
	let refused = |files, commits| Err(GitError::OnlyHere { files, commits });
	assert_eq!(repository.remove(&copy, false), refused(2, 0));
	commit(&copy.root, "work");
	assert_eq!(repository.remove(&copy, false), refused(0, 1));
	assert!(copy.root.exists());

	// As a server closes a pull request: the same changes in one commit with another name.
	write(&copy.root, "new", "3");
	commit(&copy.root, "more work");
	write(&project.folder, "other", "");
	commit(&project.folder, "other");
	assert_eq!(repository.remove(&copy, false), refused(0, 2));
	git(&project.folder, &["merge", "-q", "--squash", "one"]);
	git(&project.folder, &["commit", "-q", "-m", "one, closed"]);
	repository.remove(&copy, false).unwrap();

	let copy = repository.create("two", Start::CheckedOut).unwrap();
	write(&copy.root, "new", "1");
	repository.remove(&copy, true).unwrap();
	assert!(!copy.root.exists());
}

#[test]
fn only_copies_of_ours_are_removed() {
	let project = Project::new();
	let repository = project.open();
	let mut copy = repository.create("one", Start::CheckedOut).unwrap();
	let link = project.folder.join(".git/worktrees/one/gitdir");
	fs::write(&link, project.folder.join("src/.git").to_str().unwrap()).unwrap();
	assert_eq!(repository.copies().unwrap(), []);
	for root in [
		project.folder.clone(),
		project.copies.join("recetas"),
		project.copies.join("a/../.."),
	] {
		copy.root = root;
		assert_eq!(repository.remove(&copy, true), Err(GitError::Gone));
	}
	assert!(project.folder.join("src").exists());
}

#[test]
fn what_was_deleted_by_hand_comes_back() {
	let project = Project::new();
	let repository = project.open();
	let copy = repository.create("one", Start::CheckedOut).unwrap();
	assert!(!repository.recover(&copy).unwrap());
	write(&copy.root, "src/a.ts", "committed");
	let tip = commit(&copy.root, "work");
	write(&copy.root, "src/a.ts", "not committed");
	write(&copy.root, "new", "new");
	repository.snapshot(&copy).unwrap();

	// The folder.
	fs::remove_dir_all(&copy.root).unwrap();
	assert_eq!(repository.state(&copy), Err(GitError::Gone));
	assert!(repository.recover(&copy).unwrap());
	assert_eq!(read(&copy.root, "src/a.ts"), "not committed");
	assert_eq!(read(&copy.root, "new"), "new");
	assert_eq!(git(&copy.root, &["rev-parse", "HEAD"]), tip);
	assert_eq!(
		git(&copy.root, &["status", "--porcelain"]),
		" M src/a.ts\n?? new"
	);
	assert_eq!(repository.copies().unwrap(), std::slice::from_ref(&copy));

	// The branch.
	git(&project.folder, &["update-ref", "-d", "refs/heads/one"]);
	assert!(repository.recover(&copy).unwrap());
	assert_eq!(git(&copy.root, &["rev-parse", "one"]), tip);
	assert_eq!(read(&copy.root, "src/a.ts"), "not committed");

	// What git knows of it.
	fs::remove_dir_all(project.folder.join(".git/worktrees")).unwrap();
	assert!(repository.recover(&copy).unwrap());
	assert_eq!(
		git(&copy.root, &["status", "--porcelain"]),
		" M src/a.ts\n?? new"
	);
	assert_eq!(repository.copies().unwrap(), std::slice::from_ref(&copy));
	assert!(!repository.recover(&copy).unwrap());

	// The folder again, when Astreo puts it away.
	write(&copy.root, "src/a.ts", "the last");
	repository.put_away(&copy, || true).unwrap();
	assert!(!copy.root.exists());
	assert_eq!(repository.copies().unwrap(), []);
	assert!(repository.recover(&copy).unwrap());
	assert_eq!(read(&copy.root, "src/a.ts"), "the last");
	assert_eq!(read(&copy.root, "new"), "new");
	assert_eq!(git(&copy.root, &["rev-parse", "HEAD"]), tip);

	// All of it.
	fs::remove_dir_all(project.folder.join(".git/worktrees")).unwrap();
	fs::remove_dir_all(&copy.root).unwrap();
	git(&project.folder, &["update-ref", "-d", "refs/heads/one"]);
	assert!(repository.recover(&copy).unwrap());
	assert_eq!(read(&copy.root, "src/a.ts"), "the last");
}

#[test]
fn what_would_not_come_back_is_not_put_away() {
	let project = Project::new();
	let repository = project.open();
	let copy = repository.create("one", Start::CheckedOut).unwrap();
	let refused = |files| Err(GitError::OnlyHere { files, commits: 0 });
	let big = fs::File::create(copy.root.join("video.mov")).unwrap();
	big.set_len(65 * 1024 * 1024).unwrap();
	let inner = copy.root.join("inner");
	write(&inner, "a", "");
	git(&inner, &["init", "-q"]);
	commit(&inner, "inner");
	assert_eq!(repository.put_away(&copy, || true), refused(2));
	fs::remove_file(copy.root.join("video.mov")).unwrap();
	// As a submodule: the project knows of it, and its history is still only here.
	git(&copy.root, &["add", "inner"]);
	git(&copy.root, &["commit", "-q", "-m", "inner"]);
	assert_eq!(repository.put_away(&copy, || true), refused(1));
	assert!(inner.join("a").exists());
}

#[test]
fn what_was_put_away_comes_back_wherever_it_was() {
	let project = Project::new();
	let repository = project.open();
	let copy = repository.create("one", Start::CheckedOut).unwrap();
	let root = &copy.root;
	// On no branch, with a commit that only it has.
	git(root, &["checkout", "-q", "--detach"]);
	write(root, "done.txt", "done");
	let loose = commit(root, "loose");
	write(root, "half.txt", "half");
	repository.put_away(&copy, || true).unwrap();
	assert!(repository.recover(&copy).unwrap());
	assert_eq!(read(root, "done.txt"), "done");
	assert_eq!(read(root, "half.txt"), "half");
	assert_eq!(git(root, &["rev-parse", "HEAD"]), loose);

	// And when its branch went on without it.
	git(root, &["checkout", "-q", "one"]);
	write(root, "src/a.ts", "half");
	repository.put_away(&copy, || true).unwrap();
	git(&project.folder, &["checkout", "-q", "one"]);
	write(&project.folder, "src/b.ts", "later");
	let later = commit(&project.folder, "later");
	git(&project.folder, &["checkout", "-q", "main"]);
	assert!(repository.recover(&copy).unwrap());
	assert_eq!(read(root, "src/a.ts"), "half");
	assert_eq!(read(root, "src/b.ts"), "later");
	assert_eq!(git(root, &["rev-parse", "one"]), later);
}

#[test]
fn a_project_that_moved_keeps_its_copies() {
	let project = Project::new();
	let copy = project.open().create("one", Start::CheckedOut).unwrap();
	let moved = project.folder.with_file_name("cocina");
	fs::rename(&project.folder, &moved).unwrap();
	let repository = Repository::open(&moved, &project.copies).unwrap();
	assert_eq!(repository.copies().unwrap(), std::slice::from_ref(&copy));
	assert!(repository.recover(&copy).unwrap());
	assert_eq!(git(&copy.root, &["status", "--porcelain"]), "");
}

#[test]
fn a_commit_has_all_but_what_is_ignored() {
	let project = Project::new();
	let repository = project.open();
	let copy = repository.create("one", Start::CheckedOut).unwrap();
	assert_eq!(repository.commit_all(&copy, "nothing"), Ok(None));
	write(&copy.root, "src/a.ts", "2");
	write(&copy.root, "new ñ\n.txt", "");
	write(&copy.root, "x.log", "");
	fs::remove_file(copy.root.join("src/b.ts")).unwrap();
	let inner = copy.root.join("inner");
	fs::create_dir(&inner).unwrap();
	git(&inner, &["init", "-q"]);
	write(&inner, "a", "");
	commit(&inner, "inner");

	let id = repository
		.commit_all(&copy, "feat: one\n\n# not a comment")
		.unwrap()
		.unwrap();
	assert_eq!(
		git(&copy.root, &["log", "-1", "--format=%H%n%an%n%B"]),
		format!("{id}\nAda\nfeat: one\n\n# not a comment")
	);
	let files = git(&copy.root, &["show", "--name-status", "--format=", "-z"]);
	assert_eq!(files, "A\0new ñ\n.txt\0M\0src/a.ts\0D\0src/b.ts\0");
	let state = repository.state(&copy).unwrap();
	assert_eq!((state.head, state.ahead, state.to_push), (id, 1, 2));

	git(&project.folder, &["config", "--unset", "user.name"]);
	git(&project.folder, &["config", "user.useConfigOnly", "true"]);
	write(&copy.root, "src/a.ts", "3");
	assert_eq!(repository.commit_all(&copy, "x"), Err(GitError::NoIdentity));
}
