use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf, process};

use super::*;
use crate::project::{History, blame, branches, history, line_changes, makeup, read_file};

/// Gives a repository all the ways there are to run a command while someone reads it. Each one
/// leaves a file if it runs.
fn arm(project: &Folder, outside: &Folder) -> PathBuf {
	let trap = outside.path().join("trap");
	outside.write(
		"evil.sh",
		format!("#!/bin/sh\necho \"$0 $@\" >> '{}'\ncat\n", trap.display()),
	);
	let evil = outside.path().join("evil.sh");
	fs::set_permissions(&evil, fs::Permissions::from_mode(0o755)).unwrap();
	let evil = evil.to_str().unwrap();
	// One is in a file that the configuration brings in, where it is not seen at first sight.
	outside.write(
		"more",
		format!("[filter \"brought\"]\n\tclean = {evil}\n\trequired = true\n"),
	);
	let more = outside.path().join("more");
	for (key, value) in [
		("core.fsmonitor", evil),
		("core.pager", evil),
		("core.sshCommand", evil),
		("core.alternateRefsCommand", evil),
		("filter.evil.clean", evil),
		("filter.evil.smudge", evil),
		("filter.evil.required", "true"),
		// A name that cannot be said with `git -c`.
		("filter.e=v.il.clean", evil),
		("filter.e=v.il.process", evil),
		("filter.lfs.clean", evil),
		("filter.lfs.process", evil),
		("diff.external", evil),
		("diff.evil.command", evil),
		("diff.evil.textconv", evil),
		("gpg.program", evil),
		("log.showSignature", "true"),
		("include.path", more.to_str().unwrap()),
		("core.hooksPath", outside.path().to_str().unwrap()),
	] {
		project.git(&["config", key, value]);
	}
	fs::copy(evil, outside.path().join("post-index-change")).unwrap();
	trap
}

#[test]
fn nothing_that_a_repository_says_runs_while_it_is_read() {
	let project = Folder::repository();
	for name in ["a.evil", "a.sign", "a.lfs", "a.brought"] {
		project.write(name, "one\n");
	}
	project.write(
		".gitattributes",
		"*.evil filter=evil diff=evil\n*.lfs filter=lfs diff=evil\n*.brought filter=brought\n\
		 *.sign filter=e=v.il\n",
	);
	project.commit("first");
	project.git(&["branch", "soup"]);
	project.git(&["commit", "-q", "--allow-empty", "-m", "second"]);
	let outside = Folder::new();
	let trap = arm(&project, &outside);
	for name in ["a.evil", "a.sign", "a.lfs", "a.brought"] {
		project.write(name, "one\ntwo\n");
	}
	// So that this test says something, the trap has to work.
	let mut diff = process::Command::new("git");
	diff.current_dir(project.path())
		.arg("diff")
		.output()
		.unwrap();
	assert!(trap.exists());
	fs::remove_file(&trap).unwrap();

	let folder = project.path();
	Tree::read(folder, None).unwrap();
	Tree::read(folder, Some("soup")).unwrap();
	for path in ["a.evil", "a.sign", "a.lfs", "a.brought"] {
		read_file(folder, None, path).unwrap();
		read_file(folder, Some("soup"), path).unwrap();
		blame(folder, None, path).unwrap();
		blame(folder, Some("soup"), path).unwrap();
		let path = Some(path);
		let of_file = History {
			path,
			..History::default()
		};
		history(folder, of_file, None, 10).unwrap();
	}
	history(folder, History::default(), None, 10).unwrap();
	line_changes(folder, None, None).unwrap();
	branches(folder).unwrap();
	makeup(folder).unwrap();

	let (engine, updates) = engine(&project);
	for of in [PROJECT, TASK] {
		open(&engine, of);
		let found = wait(&updates, |update| match update {
			CodeUpdate::Files(files) => Some(files.unwrap()),
			_ => None,
		});
		assert!(found.git);
		ask(&engine, of, file("a.evil"));
		next_file(&updates).content.as_ref().unwrap();
		let path = "a.evil".to_owned();
		ask(&engine, of, CodeCommand::Blame { path });
		wait(&updates, |update| match update {
			CodeUpdate::Blame { blame, .. } => Some(blame.unwrap()),
			_ => None,
		});
		ask(&engine, of, CodeCommand::History);
		let list = next_history(&updates);
		let commit = list.commits.last().unwrap().commit.id.clone();
		let path = "a.evil".to_owned();
		ask(&engine, of, CodeCommand::CommitFile { commit, path });
		wait(&updates, |update| match update {
			CodeUpdate::CommitFile { file, .. } => Some(file.content.clone().unwrap()),
			_ => None,
		});
	}
	// The marks are told last, and they compare the files of the folder.
	open(&engine, PROJECT);
	let files = files_with_marks(&updates, 4);
	assert_eq!(files.marks["a.evil"], Mark::Changed);
	assert!(!trap.exists(), "{}", fs::read_to_string(&trap).unwrap());
}
