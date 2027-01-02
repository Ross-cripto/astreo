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
