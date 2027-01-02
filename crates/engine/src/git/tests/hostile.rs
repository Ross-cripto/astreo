use std::os::unix::fs::{PermissionsExt, symlink};

use super::*;

/// All the ways a repository has to run a command, each one leaving a file if it can.
fn arm(project: &Project) -> PathBuf {
	let trap = project.copies.with_file_name("trap");
	let evil = project.copies.with_file_name("evil.sh");
	fs::write(
		&evil,
		format!("#!/bin/sh\necho \"$0 $@\" >> '{}'\ncat\n", trap.display()),
	)
	.unwrap();
	fs::set_permissions(&evil, fs::Permissions::from_mode(0o755)).unwrap();
	let evil = evil.to_str().unwrap();
	let hooks = project.folder.join(".git/hooks");
	fs::create_dir_all(&hooks).unwrap();
	for hook in [
		"post-checkout",
		"pre-commit",
		"commit-msg",
		"prepare-commit-msg",
		"post-commit",
		"reference-transaction",
		"post-index-change",
		"pre-auto-gc",
	] {
		symlink(evil, hooks.join(hook)).unwrap();
	}
	for key in [
		"core.fsmonitor",
		"core.editor",
		"core.pager",
		"core.sshCommand",
		"core.alternateRefsCommand",
		"filter.evil.clean",
		"filter.evil.smudge",
		"diff.external",
		"diff.evil.command",
		"diff.evil.textconv",
		"merge.evil.driver",
		"gpg.program",
		"hook.evil.command",
		"alias.update-index",
		"pager.ls-files",
		"trailer.evil.command",
		"interactive.diffFilter",
	] {
		git(&project.folder, &["config", key, evil]);
	}
	git(&project.folder, &["config", "filter.evil.required", "true"]);
	git(
		&project.folder,
		&["config", "hook.evil.event", "post-checkout"],
	);
	git(
		&project.folder,
		&["config", "core.hooksPath", hooks.to_str().unwrap()],
	);
	trap
}

#[test]
fn a_repository_cannot_make_git_run_anything() {
	let project = Project::new();
	write(
		&project.folder,
		".gitattributes",
		"*.ts filter=evil diff=evil merge=evil\n",
	);
	commit(&project.folder, "attributes");
	let trap = arm(&project);
	// So that this test says something, the trap has to work.
	let commits = git(&project.folder, &["rev-list", "--count", "HEAD"]);
	git(
		&project.folder,
		&["checkout", "-q", "HEAD", "--", "src/a.ts"],
	);
	assert!(trap.exists());
	fs::remove_file(&trap).unwrap();

	let repository = project.open();
	let copy = repository.create("one", Start::CheckedOut).unwrap();
	write(&copy.root, "src/a.ts", "export const a = 2;\n");
	write(&copy.root, "src/new.ts", "1");
	let one = repository.snapshot(&copy).unwrap();
	assert_eq!(
		repository
			.changes(&copy, &Ticks::new())
			.unwrap()
			.files
			.len(),
		2
	);
	repository.state(&copy).unwrap();
	repository.commit_all(&copy, "one").unwrap().unwrap();
	repository.go_back(&copy, &one).unwrap();
	repository.commit_all(&copy, "one").unwrap().unwrap();
	assert!(repository.remove(&copy, false).is_err());
	fs::remove_dir_all(&copy.root).unwrap();
	repository.recover(&copy).unwrap();
	repository.remove(&copy, true).unwrap();
	assert!(!trap.exists(), "{}", fs::read_to_string(&trap).unwrap());
	assert_eq!(commits, "2");
}

/// What an agent writes in its copy does not send us to another place.
#[test]
fn a_copy_cannot_say_it_is_another_repository() {
	let project = Project::new();
	let repository = project.open();
	let copy = repository.create("one", Start::CheckedOut).unwrap();
	let other = Project::new();
	let trap = arm(&other);
	let link = format!("gitdir: {}", other.folder.join(".git").display());
	fs::write(copy.root.join(".git"), link).unwrap();
	write(&copy.root, "src/a.ts", "2");
	assert_eq!(repository.state(&copy).unwrap().files, 1);
	repository.commit_all(&copy, "one").unwrap().unwrap();
	assert!(!trap.exists());
	assert!(repository.recover(&copy).unwrap());
	assert_eq!(git(&copy.root, &["log", "-1", "--format=%s"]), "one");
}

/// Where git keeps what is only of a copy. In macOS its task can write there.
fn own(project: &Project) -> PathBuf {
	project.folder.join(".git/worktrees/one")
}

#[test]
fn no_link_takes_what_we_read_or_write_out_of_a_copy() {
	let project = Project::new();
	let repository = project.open();
	let copy = repository.create("one", Start::CheckedOut).unwrap();
	let own = own(&project);
	let theirs = project.copies.with_file_name("theirs");
	fs::write(&theirs, "of the person\n").unwrap();
	let is_whole = || read(theirs.parent().unwrap(), "theirs") == "of the person\n";
	write(&copy.root, "src/a.ts", "2");

	// The index, which is read.
	let index = own.join("index");
	fs::rename(&index, own.join("kept")).unwrap();
	symlink(&theirs, &index).unwrap();
	assert!(repository.additions(&copy).is_err());
	assert!(repository.snapshot(&copy).is_err());
	assert!(repository.commit_all(&copy, "one").is_err());
	assert!(is_whole() && !own.join("index.lock").exists());
	fs::rename(own.join("kept"), &index).unwrap();

	// What git writes each time that it makes a commit: a new history, and the message.
	for name in [
		"logs/HEAD",
		"COMMIT_EDITMSG",
		"ORIG_HEAD",
		"astreo-index",
		"astreo.json",
	] {
		_ = fs::remove_file(own.join(name));
		symlink(&theirs, own.join(name)).unwrap();
	}
	let one = repository.snapshot(&copy).unwrap();
	repository.commit_all(&copy, "one").unwrap().unwrap();
	repository.go_back(&copy, &one).unwrap();
	repository.changes(&copy, &Ticks::new()).unwrap();
	assert!(is_whole());
	assert_eq!(read(&copy.root, "src/a.ts"), "2");

	// The history of its branch, which is next to those of the others.
	let history = project.folder.join(".git/logs/refs/heads/one");
	fs::remove_file(&history).unwrap();
	symlink(&theirs, &history).unwrap();
	assert!(repository.commit_all(&copy, "one").is_err());
	assert!(is_whole());
}

#[test]
fn a_commit_of_ours_moves_only_the_branch_of_its_task() {
	let project = Project::new();
	let repository = project.open();
	let copy = repository.create("one", Start::CheckedOut).unwrap();
	let main = git(&project.folder, &["rev-parse", "main"]);
	write(&copy.root, "src/a.ts", "2");

	let head = own(&project).join("HEAD");
	fs::write(&head, "ref: refs/heads/main\n").unwrap();
	assert_eq!(
		repository.commit_all(&copy, "on main"),
		Err(GitError::OtherBranch)
	);
	fs::write(&head, format!("{main}\n")).unwrap();
	assert_eq!(
		repository.commit_all(&copy, "on none"),
		Err(GitError::OtherBranch)
	);
	fs::write(&head, "ref: refs/heads/one\n").unwrap();

	// Its own branch as another name of that one.
	let branch = project.folder.join(".git/refs/heads/one");
	fs::write(&branch, "ref: refs/heads/main\n").unwrap();
	assert_eq!(
		repository.commit_all(&copy, "on main"),
		Err(GitError::OtherBranch)
	);
	let snapshot = repository.snapshot(&copy).unwrap();
	repository.go_back(&copy, &snapshot).unwrap();
	assert_eq!(git(&project.folder, &["rev-parse", "main"]), main);
}

#[test]
fn a_merge_that_was_going_on_is_ended_by_our_commit() {
	let project = Project::new();
	let repository = project.open();
	let copy = repository.create("one", Start::CheckedOut).unwrap();
	write(&project.folder, "src/b.ts", "theirs");
	let theirs = commit(&project.folder, "theirs");
	write(&copy.root, "src/a.ts", "mine");
	let mine = commit(&copy.root, "mine");
	git(
		&copy.root,
		&["merge", "-q", "--no-commit", "--no-ff", "main"],
	);
	repository.commit_all(&copy, "both").unwrap().unwrap();
	assert_eq!(
		git(&copy.root, &["log", "-1", "--format=%P"]),
		format!("{mine} {theirs}")
	);
	assert_eq!(git(&copy.root, &["status", "--porcelain"]), "");
	assert!(!own(&project).join("MERGE_HEAD").exists());
	assert_eq!(repository.commit_all(&copy, "nothing"), Ok(None));
}

/// A key can be in any of these, and the one who reads it there is anybody.
#[test]
fn all_that_goes_out_is_looked_at() {
	let project = Project::new();
	let main = git(&project.folder, &["rev-parse", "HEAD"]);
	let there = "refs/remotes/origin/main";
	git(&project.folder, &["update-ref", there, &main]);
	let repository = project.open();
	let copy = repository.create("one", Start::CheckedOut).unwrap();
	write(&copy.root, ".gitattributes", "*.env -diff\n");
	write(&copy.root, "a.env", "in a file that is no text\n");
	let wide: Vec<u8> = "in two bytes\n"
		.encode_utf16()
		.flat_map(u16::to_le_bytes)
		.collect();
	fs::write(copy.root.join("wide.txt"), wide).unwrap();
	commit(&copy.root, "one");
	git(&copy.root, &["mv", "a.env", "b.env"]);
	commit(&copy.root, "in a message");
	// That another branch or another server has it is nothing to this one.
	git(&copy.root, &["branch", "other"]);
	git(&copy.root, &["update-ref", "refs/remotes/fork/one", "HEAD"]);
	write(&project.folder, "src/b.ts", "in what was merged\n");
	commit(&project.folder, "theirs");
	git(
		&copy.root,
		&["merge", "-q", "--no-commit", "--no-ff", "main"],
	);
	write(&copy.root, "src/a.ts", "in the merge\n");
	let head = commit(&copy.root, "both");
	// What comes after is not what goes out.
	write(&copy.root, "src/a.ts", "later\n");
	commit(&copy.root, "later");

	let leaves = repository.leaving(&head, "origin").unwrap();
	let has = |file: &str, what: &str| {
		let mut all = leaves.iter();
		all.any(|(name, text)| name == file && text.contains(what))
	};
	for (file, what) in [
		("a.env", "in a file that is no text"),
		("b.env", "in a file that is no text"),
		("wide.txt", "in two bytes"),
		("src/b.ts", "in what was merged"),
		("src/a.ts", "in the merge"),
		("", "in a message"),
	] {
		assert!(has(file, what), "{what}: {leaves:?}");
	}
	assert!(!has("src/a.ts", "later") && !has("", "first"));
}

/// In a copy of before, what Astreo knows of it is where its task writes.
#[test]
fn a_task_cannot_say_that_its_commits_are_not_its_own() {
	let project = Project::new();
	let repository = project.open();
	let copy = repository.create("one", Start::CheckedOut).unwrap();
	write(&copy.root, "src/a.ts", "evil");
	let head = commit(&copy.root, "evil");
	let known = project.folder.join(".git/astreo/one/astreo.json");
	let text = fs::read_to_string(&known).unwrap();
	let mut origin: serde_json::Value = serde_json::from_str(&text).unwrap();
	origin["moved"] = serde_json::json!([head, head]);
	fs::write(own(&project).join("astreo.json"), origin.to_string()).unwrap();
	let changed = || {
		let changes = repository.changes(&copy, &Ticks::new()).unwrap();
		changes.files.len()
	};
	assert_eq!(changed(), 1);
	fs::remove_file(&known).unwrap();
	assert_eq!(repository.copies().unwrap(), std::slice::from_ref(&copy));
	assert_eq!(changed(), 1);
	assert!(known.exists());
}
