use super::*;

#[test]
fn a_snapshot_touches_nothing() {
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
}
