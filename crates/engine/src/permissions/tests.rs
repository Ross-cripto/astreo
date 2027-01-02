use super::*;
use crate::{
	Settings,
	limits::tests::Computer,
	permissions::{
		library,
		web::{self, Starts},
	},
};

#[test]
fn a_project_keeps_only_what_it_wants_otherwise() {
	let all = Permissions::default();
	let mut own = OwnPermissions::default();
	let change = |own: &mut OwnPermissions, change: fn(&mut Permissions)| {
		let was = own.over(&all);
		let mut to = was.clone();
		change(&mut to);
		own.change(&was, &to, &all);
	};
	change(&mut own, |it| it.opens_pull = true);
	change(&mut own, |it| it.ask_for(Delicate::Library, false));
	change(&mut own, |it| it.files = 3);
	let holds = own.over(&all);
	assert!(holds.opens_pull && !holds.asks_for(Delicate::Library));
	assert_eq!(holds.plan_rule().files, Some(3));

	// The rest goes on as in all.
	let later = Permissions {
		searches: false,
		plan: vec![Delicate::Data, Delicate::Library],
		..all.clone()
	};
	let holds = own.over(&later);
	assert!(!holds.searches);
	assert_eq!(holds.plan, [Delicate::Data]);

	change(&mut own, |it| it.opens_pull = false);
	change(&mut own, |it| it.ask_for(Delicate::Library, true));
	change(&mut own, |it| it.files = 10);
	assert!(own.is_empty());
}

#[test]
fn two_changes_of_a_project_made_at_once_are_both_kept() {
	let all = Permissions::default();
	let mut own = OwnPermissions::default();
	for change in [
		|it: &mut Permissions| it.searches = false,
		|it: &mut Permissions| it.ask_for(Delicate::Data, false),
	] {
		let mut to = all.clone();
		change(&mut to);
		own.change(&all, &to, &all);
	}
	let holds = own.over(&all);
	assert!(!holds.searches && !holds.asks_for(Delicate::Data));
}

#[test]
fn two_parts_changed_at_once_are_both_kept() {
	let with = |plan: &[Delicate]| Settings {
		permissions: Permissions {
			plan: plan.into(),
			..Permissions::default()
		},
		..Settings::default()
	};
	let was = with(&[Delicate::Library]);
	let now = was
		.changed(&was, with(&[Delicate::Data, Delicate::Library]))
		.changed(&was, with(&[Delicate::Payments, Delicate::Library]));
	let asked = [Delicate::Data, Delicate::Payments, Delicate::Library];
	assert_eq!(now.permissions.plan, asked);
	let none = now.changed(&now, with(&[]));
	assert_eq!(none.permissions.plan, []);
}

#[test]
fn a_library_is_new_when_the_list_has_another_name() {
	for (path, before, now, is_new) in [
		(
			"web/package.json",
			r#"{ "dependencies": { "a": "1" } }"#,
			r#"{ "dependencies": { "a": "2" }, "devDependencies": {} }"#,
			false,
		),
		(
			"package.json",
			r#"{ "dependencies": { "a": "1" } }"#,
			r#"{ "dependencies": { "a": "1" }, "devDependencies": { "b": "1" } }"#,
			true,
		),
		(
			"Cargo.toml",
			"[dependencies]\na = \"1\"\n",
			"[dependencies]\na = { version = \"2\" }\n[target.'cfg(unix)'.dependencies]\nb = \"1\"\n",
			true,
		),
		(
			"Cargo.toml",
			"[package]\nname = \"x\"\n",
			"[package]\nname = \"y\"\n[features]\nz = []\n",
			false,
		),
		(
			"pyproject.toml",
			"[project]\ndependencies = [\"a>=1\"]\n",
			"[project]\ndependencies = [\"a>=2\"]\n[dependency-groups]\ndev = [\"b\"]\n",
			true,
		),
		(
			"requirements-dev.txt",
			"a==1\n# b\n",
			"-r base.txt\nA==2\n",
			false,
		),
		(
			"requirements.txt",
			"a==1\n",
			"a==1\nb[x]>=2 ; python_version > '3.8'\n",
			true,
		),
		(
			"go.mod",
			"module x\nrequire (\n\ta/b v1\n)\n",
			"module x\nrequire (\n\ta/b v2\n\tc/d v1 // indirect\n)\n",
			false,
		),
		("go.mod", "module x\n", "module x\nrequire c/d v1\n", true),
		(
			"Gemfile",
			"gem \"a\", \"1\"\n",
			"gem \"a\", \"2\"\n# gem \"b\"\n",
			false,
		),
		("Gemfile", "gem \"a\"\n", "gem \"a\"\ngem 'b'\n", true),
		(
			"app/build.gradle.kts",
			"implementation(\"a:b:1\")",
			"implementation(\"a:b:2\")",
			false,
		),
		(
			"pubspec.yaml",
			"dependencies:\n  a: ^1\n",
			"name: x\ndependencies:\n  a: ^2\n  b:\n    path: ../b\n",
			true,
		),
		(
			"src/list.json",
			"{}",
			r#"{ "dependencies": { "a": "1" } }"#,
			false,
		),
	] {
		assert_eq!(
			library::is_new(path, Some(before), now),
			is_new,
			"{path}: {now}"
		);
	}
}

#[test]
fn knows_the_commands_that_start_a_web() {
	let computer = Computer::new();
	let place = computer.place();
	for line in [
		"npx next dev",
		"python3 manage.py runserver",
		"bin/rails server -p 3000",
		"php -S localhost:8000",
		"uv run uvicorn app:app",
	] {
		assert_eq!(web::starts(line, &place), Starts::Web, "{line}");
	}
	for line in [
		"npx next build",
		"npm run build",
		"npm test",
		"vite --help",
		"python3 manage.py migrate",
		"ls",
	] {
		assert_eq!(web::starts(line, &place), Starts::Nothing, "{line}");
	}
	assert_eq!(web::starts("rm a; npx next dev", &place), Starts::More);
}
