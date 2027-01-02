use super::*;
use crate::project::testing::Folder;

fn names(folder: &Folder) -> String {
	let said = run::Git::new(folder.path()).run(["ls-tree", "-r", "--name-only", "HEAD"]);
	String::from_utf8(said.unwrap()).unwrap()
}

#[test]
fn a_folder_gets_a_repository_with_what_it_has() {
	let folder = Folder::new();
	for name in [
		"src/app.rs",
		".env",
		".env.example",
		"web/node_modules/left/index.js",
		"target/CACHEDIR.TAG",
		"target/debug/app",
		"target.txt",
		"out/a.log",
		".gitignore",
	] {
		folder.write(name, "out");
	}
	let copies = TempDir::new().unwrap();
	assert_eq!(
		Repository::open(folder.path(), copies.path()).err(),
		Some(GitError::NotARepository)
	);
	begin(folder.path()).unwrap();
	let kept = ".env.example\n.gitignore\nsrc/app.rs\ntarget.txt\n";
	assert_eq!(names(&folder), kept);
	// What it has is not touched.
	folder.write("more", "1");
	begin(folder.path()).unwrap();
	assert_eq!(names(&folder), kept);
	let repository = Repository::open(folder.path(), copies.path()).unwrap();
	repository.create("one", Start::DefaultBranch).unwrap();
}

#[test]
fn a_repository_without_commits_gets_one_of_who_it_says() {
	let folder = Folder::repository();
	folder.git(&["config", "user.name", "Ada"]);
	folder.git(&["config", "user.email", "ada@example.com"]);
	begin(folder.path()).unwrap();
	let git = run::Git::new(folder.path());
	assert_eq!(git.line(["log", "--format=%an"]).unwrap(), "Ada");
}

#[test]
fn a_folder_inside_the_repository_of_another_thing_gets_its_own() {
	let home = Folder::repository();
	home.write("settings", "1");
	home.commit("settings");
	home.write("work/app/a", "1");
	let project = home.path().join("work/app");
	begin(&project).unwrap();
	assert!(project.join(".git").is_dir());
	// One that is already part of it stays so.
	home.write("part/a", "1");
	home.git(&["add", "part"]);
	home.commit("part");
	begin(&home.path().join("part")).unwrap();
	assert!(!home.path().join("part/.git").exists());
}
