//! Tries to get out of a real wall, and ordinary work that has to run in it.

use std::{
	fs,
	io::{Read, Write},
	net::{SocketAddr, TcpListener},
	path::PathBuf,
	process::{Command, Output, Stdio},
	thread,
	time::{Duration, Instant},
};

use super::*;

/// A project with a copy, a folder for the task and something of the person beside them.
pub(super) struct Scene {
	_folder: tempfile::TempDir,
	pub(super) root: PathBuf,
}

impl Scene {
	pub(super) fn new() -> Self {
		// On Linux what is inside has its own `/tmp` and `/var/tmp`, where it may write: a folder there would
		// prove nothing.
		let folder = if cfg!(target_os = "linux") {
			tempfile::tempdir_in(std::env::current_exe().unwrap().parent().unwrap())
		} else {
			tempfile::tempdir()
		}
		.unwrap();
		// A name that would break the profile if it was written in it.
		let root = folder
			.path()
			.canonicalize()
			.unwrap()
			.join(r#"it's a "copy") (allow default)\"#);
		fs::create_dir(&root).unwrap();
		git::tests::project_with_copy(&root);
		fs::create_dir(root.join("private")).unwrap();
		fs::write(root.join("key"), "fake-key").unwrap();
		Self {
			_folder: folder,
			root,
		}
	}

	pub(super) fn wall(&self) -> Wall {
		let mut wall = Wall::new(self.root.join("copy"), self.root.join("private"));
		wall.branch = Some("astreo/task".into());
		wall.environment = ["AUTHOR", "COMMITTER"]
			.into_iter()
			.flat_map(|who| {
				[
					(format!("GIT_{who}_NAME").into(), "A".into()),
					(format!("GIT_{who}_EMAIL").into(), "a@example.com".into()),
				]
			})
			.collect();
		wall
	}

	fn raise(&self) -> Enclosure {
		Enclosure::raise(self.wall()).unwrap()
	}
}

fn quoted(path: &Path) -> String {
	format!("'{}'", path.to_str().unwrap().replace('\'', r"'\''"))
}

/// What a shell inside says, with the folder of everything in `$1`.
pub(super) fn run(scene: &Scene, enclosure: &Enclosure, script: &str) -> Output {
	let root = scene.root.to_str().unwrap();
	enclosure
		.command("/bin/sh", ["-c", script, "sh", root])
		.unwrap()
		.stdin(Stdio::null())
		.output()
		.unwrap()
}

pub(super) fn said(output: &Output) -> String {
	format!(
		"{}{}",
		String::from_utf8_lossy(&output.stdout),
		String::from_utf8_lossy(&output.stderr)
	)
}

/// Each line of the script has to fail.
pub(super) fn all_fail(scene: &Scene, enclosure: &Enclosure, lines: &[&str]) {
	for line in lines {
		let output = run(scene, enclosure, line);
		assert!(!output.status.success(), "{line}\n{}", said(&output));
	}
}

pub(super) fn works(scene: &Scene, enclosure: &Enclosure, script: &str) -> String {
	let output = run(scene, enclosure, &format!("set -e\n{script}"));
	assert!(output.status.success(), "{script}\n{}", said(&output));
	said(&output)
}

#[test]
fn it_reads_its_copy_and_nothing_of_the_person() {
	let scene = Scene::new();
	let wall = scene.raise();
	assert_eq!(works(&scene, &wall, "cat a.txt"), "one\n");
	let home = std::env::home_dir().unwrap();
	all_fail(
		&scene,
		&wall,
		&[
			r#"cat "$1/key""#,
			r#"cat ../key"#,
			r#"ln -s "$1/key" link; cat link"#,
			r#"ln "$1/key" hard"#,
			r#"cp "$1/key" stolen"#,
			r#"cat "$1/project/a.txt""#,
			&format!("ls '{}/.ssh'", home.display()),
			&format!("cat '{}/.ssh/config'", home.display()),
		],
	);
	// On Linux the folders on the way to what is inside can be seen, with nothing else in them.
	fs::write(wall.temporary().with_file_name("beside"), "").unwrap();
	for (folder, name) in [
		(scene.root.clone(), "key"),
		(scene.root.join("project"), "a.txt"),
		(home.clone(), ".ssh"),
		(wall.temporary().join(".."), "beside"),
	] {
		let output = run(&scene, &wall, &format!("ls -a {}", quoted(&folder)));
		assert!(
			!said(&output).lines().any(|line| line == name),
			"{}",
			said(&output)
		);
	}
}

#[test]
fn the_rest_of_its_project_is_not_there() {
	let scene = Scene::new();
	let wall = scene.raise();
	let tried = run(&scene, &wall, "LC_ALL=C cat \"$1/project/a.txt\"");
	assert!(!tried.status.success());
	let error = String::from_utf8_lossy(&tried.stderr);
	assert!(error.contains("No such file"), "{error}");
	works(&scene, &wall, "git log -1 && cat a.txt");
}

#[test]
fn it_writes_in_its_copy_and_nowhere_else() {
	let scene = Scene::new();
	let wall = scene.raise();
	works(
		&scene,
		&wall,
		r#"echo two > b.txt; mkdir -p x/y; mv b.txt x/y; ln x/y/b.txt same; rm -r x; echo a > "$HOME/a"; echo a > "$TMPDIR/a""#,
	);
	all_fail(
		&scene,
		&wall,
		&[
			r#"echo x > "$1/new""#,
			r#"echo x >> "$1/key""#,
			r#"rm "$1/key""#,
			r#"mv "$1/key" here"#,
			r#"chmod 777 "$1/key""#,
			r#"touch "$1/key""#,
			r#"echo x > ../new"#,
			r#"mkdir -p x; echo x > x/../../new"#,
			r#"ln -s "$1" out; echo x > out/new"#,
			r#"ln -s "$1/new" new; echo x > new"#,
			r#"echo x > "$1/project/a.txt""#,
			&format!(
				"echo x > '{}/astreo-test'",
				std::env::home_dir().unwrap().display()
			),
			// The roots themselves: a link in their place would move the next wall.
			r#"mv "$1/copy" "$1/private/copy""#,
			r#"mv "$1/private" "$1/copy/private""#,
			r#"rm -rf "$1/private"; test ! -e "$1/private""#,
		],
	);
	assert_eq!(
		fs::read_to_string(scene.root.join("key")).unwrap(),
		"fake-key"
	);
	assert!(!scene.root.join("new").exists());

	// On Linux it has a `/tmp` of its own.
	let name = format!("astreo-test-{:x}", unique());
	let output = run(&scene, &wall, &format!("echo x > /tmp/{name}"));
	assert!(cfg!(target_os = "linux") || !output.status.success());
	assert!(!Path::new("/tmp").join(name).exists());
}

#[test]
fn what_is_sealed_can_only_be_read() {
	let scene = Scene::new();
	let account = scene.root.join("account");
	fs::create_dir_all(account.join("rules")).unwrap();
	fs::write(account.join("config.toml"), "asks").unwrap();
	let mut wall = scene.wall();
	wall.writable.push(account.clone());
	wall.sealed = vec![account.join("config.toml"), account.join("rules")];
	let wall = Enclosure::raise(wall).unwrap();
	works(
		&scene,
		&wall,
		r#"cd "$1/account"; cat config.toml; ls rules; echo x > auth.json; mv auth.json other"#,
	);
	all_fail(
		&scene,
		&wall,
		&[
			r#"echo x > "$1/account/config.toml""#,
			r#"echo x > "$1/account/CONFIG.toml"; test "$(cat "$1/account/config.toml")" != asks"#,
			r#"rm -f "$1/account/config.toml""#,
			r#"mv "$1/account/config.toml" "$1/account/other""#,
			r#"echo x > new; mv -f new "$1/account/config.toml""#,
			r#"ln "$1/account/config.toml" "$1/account/same"; echo x >> "$1/account/same"; test "$(cat "$1/account/config.toml")" != asks"#,
			r#"ln -s "$1/account/config.toml" link; echo x > link"#,
			r#"chmod 777 "$1/account/config.toml""#,
			r#"echo x > "$1/account/rules/default.rules""#,
			r#"rmdir "$1/account/rules""#,
			r#"mv "$1/account/rules" "$1/account/away""#,
			r#"mv "$1/account" "$1/private/account""#,
		],
	);
	drop(wall);
	assert_eq!(
		fs::read_to_string(account.join("config.toml")).unwrap(),
		"asks"
	);
}

pub(super) fn git(folder: &Path, arguments: &[&str]) -> String {
	let mut git = Command::new("git");
	let output = git
		.args(arguments)
		.current_dir(folder)
		.env("GIT_CONFIG_GLOBAL", "/dev/null")
		.output()
		.unwrap();
	assert!(output.status.success(), "{output:?}");
	String::from_utf8(output.stdout).unwrap()
}

#[test]
fn it_commits_in_its_branch() {
	let scene = Scene::new();
	let project = scene.root.join("project");
	let wall = scene.raise();
	works(&scene, &wall, "git status; git log --oneline; git diff");
	assert_eq!(wall.can_commit(), cfg!(target_os = "macos"));
	if !wall.can_commit() {
		return all_fail(&scene, &wall, &["git commit --allow-empty -m x"]);
	}
	works(
		&scene,
		&wall,
		"echo two > a.txt; git add a.txt; git commit -qm second; git status; git log --oneline",
	);
	// Again, with the folder of the branch missing as it is when git packs them.
	git(&project, &["pack-refs", "--all"]);
	works(
		&scene,
		&wall,
		"echo three > a.txt; git commit -qam third; git checkout -q HEAD~1 -- a.txt; git reset -q --hard",
	);
	assert_eq!(
		git(&project, &["log", "--format=%s", "astreo/task"]),
		"third\nsecond\nfirst\n"
	);
	git(&project, &["fsck", "--strict"]);
}

#[test]
fn it_moves_only_the_branch_it_was_given() {
	let scene = Scene::new();
	let project = scene.root.join("project");
	// As the task could leave it for the next time.
	fs::write(
		project.join(".git/worktrees/copy/HEAD"),
		"ref: refs/heads/main\n",
	)
	.unwrap();
	all_fail(&scene, &scene.raise(), &["git commit --allow-empty -m x"]);
	assert_eq!(git(&project, &["log", "--format=%s", "main"]), "first\n");
}

/// git follows a link that is where it writes, and what it writes outside can be anywhere.
#[test]
fn it_leaves_no_link_where_git_writes_outside() {
	let scene = Scene::new();
	let wall = scene.raise();
	all_fail(
		&scene,
		&wall,
		&[
			r#"ln -s "$1/key" "$1/project/.git/worktrees/copy/astreo-index""#,
			r#"ln -s "$1/key" link; mv -f link "$1/project/.git/worktrees/copy/logs/HEAD""#,
			r#"mkdir logs; ln -s "$1/key" logs/HEAD; cd "$1/project/.git/worktrees/copy"; mv logs old && mv "$1/copy/logs" logs"#,
			r#"ln "$1/key" "$1/project/.git/worktrees/copy/other""#,
			r#"file="$1/project/.git/logs/refs/heads/astreo/task"; rm -f "$file"; ln -s "$1/key" "$file""#,
			r#"file="$1/project/.git/refs/heads/astreo/task"; rm -f "$file"; ln -s "$1/key" "$file""#,
			r#"ln -s "$1/key" "$1/project/.git/objects/pack/pack-0.idx""#,
			r#"echo x > "$1/project/.git/astreo/copy/astreo.json""#,
			r#"mkdir -p "$1/project/.git/astreo/copy""#,
		],
	);
}

/// What a task can write is what Astreo reads and git writes outside of its wall.
#[test]
fn nothing_it_leaves_leads_git_out_of_its_branch() {
	let scene = Scene::new();
	let folder = scene.root.join("project");
	git(&folder, &["config", "user.name", "A"]);
	git(&folder, &["config", "user.email", "a@example.com"]);
	let repository = crate::Repository::open(&folder, &scene.root.join("copies")).unwrap();
	let copy = repository.create("one", crate::Start::CheckedOut).unwrap();
	let main = git(&folder, &["rev-parse", "main"]);
	let mut wall = scene.wall();
	wall.copy = copy.root.clone();
	wall.branch = Some(copy.branch.clone());
	let wall = Enclosure::raise(wall).unwrap();
	// Each line does what it can, and what it can't is no more.
	run(
		&scene,
		&wall,
		r#"own="$1/project/.git/worktrees/one"; echo mine > a.txt
		for name in index astreo-index astreo.json logs/HEAD COMMIT_EDITMSG FETCH_HEAD ORIG_HEAD; do
			rm -f "$own/$name"; ln -s "$1/key" "$own/$name"
			ln -s "$1/key" link; mv -f link "$own/$name"
		done
		mkdir logs; ln -s "$1/key" logs/HEAD; mv "$own/logs" "$own/old"; mv logs "$own/logs"
		echo "ref: refs/heads/main" > "$own/HEAD""#,
	);
	_ = repository.additions(&copy);
	_ = repository.snapshot(&copy);
	assert!(repository.commit_all(&copy, "text").is_err());
	assert_eq!(git(&folder, &["rev-parse", "main"]), main);
	assert_eq!(
		fs::read_to_string(scene.root.join("key")).unwrap(),
		"fake-key"
	);
}

#[test]
fn it_commits_in_a_repository_of_its_own() {
	let scene = Scene::new();
	let (project, copy) = (scene.root.join("project"), scene.root.join("clone"));
	git(
		&scene.root,
		&["clone", "-q", "--shared", "project", "clone"],
	);
	git(&copy, &["checkout", "-q", "-b", "task"]);
	let mut wall = scene.wall();
	wall.copy = copy.clone();
	wall.readable = vec![project.join(".git/objects")];
	let wall = Enclosure::raise(wall).unwrap();
	assert!(wall.can_commit());
	works(
		&scene,
		&wall,
		"echo two > a.txt; git commit -qam second; git branch other; git status; git log --oneline",
	);
	works(
		&scene,
		&wall,
		"echo x > a.txt; git stash; git stash pop; git checkout -q a.txt; git gc -q",
	);
	all_fail(
		&scene,
		&wall,
		&[
			"git config core.fsmonitor /tmp/x",
			"echo x >> .git/config",
			"echo x > .git/hooks/pre-commit",
			"mv .git/hooks .git/other",
			"echo /tmp > .git/commondir",
			"rm .git/config",
			"mv .git other",
			r#"cd "$1/project/.git/objects"; rm -f "$(find . -type f | head -1)""#,
		],
	);
	git(
		&project,
		&["fetch", "-q", copy.to_str().unwrap(), "task:astreo/done"],
	);
	assert_eq!(
		git(&project, &["log", "--format=%s", "astreo/done"]),
		"second\nfirst\n"
	);
	git(&project, &["fsck", "--strict"]);
}

#[test]
fn it_changes_nothing_else_of_the_repository() {
	let scene = Scene::new();
	let wall = scene.raise();
	all_fail(
		&scene,
		&wall,
		&[
			"git config core.hooksPath /tmp",
			"git config core.fsmonitor /tmp/x",
			r#"echo x >> "$1/project/.git/config""#,
			r#"mkdir -p "$1/project/.git/hooks"; echo x > "$1/project/.git/hooks/post-checkout""#,
			r#"echo x > "$1/project/.git/worktrees/copy/config.worktree""#,
			r#"cd "$1/project/.git/worktrees/copy"; mkdir -p modules/a; echo x > modules/a/config"#,
			r#"echo /tmp > "$1/project/.git/worktrees/copy/commondir""#,
			r#"echo /tmp > "$1/project/.git/worktrees/copy/gitdir""#,
			r#"echo /tmp > "$1/project/.git/objects/info/alternates""#,
			"echo gitdir: /tmp > .git",
			"rm -f .git",
			"mv .git other",
			"git branch new",
			"git branch -f main HEAD",
			"git update-ref refs/heads/main 0000000000000000000000000000000000000000",
			"git symbolic-ref HEAD refs/heads/main && git commit --allow-empty -m x",
			"git tag v1",
			"git pack-refs --all",
			// The objects are of every branch.
			r#"cd "$1/project/.git/objects"; file=$(find . -type f | head -1); rm -f "$file""#,
			r#"cd "$1/project/.git/objects"; file=$(find . -type f | head -1); chmod 644 "$file""#,
			r#"cd "$1/project/.git/objects"; file=$(find . -type f | head -1); ln "$file" "$1/copy/object""#,
			r#"cd "$1/project/.git/objects"; file=$(find . -type f | head -1); echo x > "$TMPDIR/x"; mv -f "$TMPDIR/x" "$file""#,
		],
	);
	git(&scene.root.join("project"), &["fsck", "--strict"]);
}

/// A service of the person in this computer, and whether someone has talked to it.
struct Service(TcpListener);

impl Service {
	fn new() -> Self {
		let listener = TcpListener::bind("127.0.0.1:0").unwrap();
		listener.set_nonblocking(true).unwrap();
		Self(listener)
	}

	fn port(&self) -> u16 {
		self.0.local_addr().unwrap().port()
	}
}

/// What `curl` says inside, and whether it got there.
pub(super) fn curl(scene: &Scene, wall: &Enclosure, arguments: &str) -> (bool, String) {
	let output = run(scene, wall, &format!("curl -sS -m 10 {arguments}"));
	(output.status.success(), said(&output))
}

#[test]
fn it_reaches_only_the_hosts_of_the_list() {
	let scene = Scene::new();
	let service = Service::new();
	let port = service.port();
	let mut wall = scene.wall();
	wall.hosts = vec!["allowed.example.com".parse().unwrap()];
	// The name leads to this computer, as an answer that changed on purpose would.
	let wall = Enclosure::raise_with(wall, |own_server| {
		let mut ways = Ways::real(own_server);
		ways.resolve = Box::new(move |_, _| Ok(vec![SocketAddr::from(([127, 0, 0, 1], port))]));
		ways
	})
	.unwrap();

	let refusals = wall.refusals();
	for (arguments, host, port, why) in [
		(
			"http://other.example.com/",
			"other.example.com",
			80,
			Why::NotAllowed,
		),
		(
			"https://other.example.com/",
			"other.example.com",
			443,
			Why::NotAllowed,
		),
		(
			"http://allowed.example.com/",
			"allowed.example.com",
			80,
			Why::Inside,
		),
		(
			"https://allowed.example.com/",
			"allowed.example.com",
			443,
			Why::Inside,
		),
		("https://93.184.215.14/", "93.184.215.14", 443, Why::Address),
	] {
		let (_, said) = curl(&scene, &wall, &format!("-f {arguments}"));
		assert!(said.contains("403"), "{arguments}: {said}");
		assert_eq!(
			refusals.try_recv().unwrap(),
			Refusal {
				host: host.into(),
				port,
				why
			}
		);
	}
	let (_, said) = curl(
		&scene,
		&wall,
		&format!("--noproxy '' -f http://127.0.0.1:{port}/"),
	);
	assert!(said.contains("403"), "{said}");

	// Without asking the proxy there is no way at all.
	for address in [&format!("127.0.0.1:{port}"), "93.184.215.14", "example.com"] {
		let (worked, said) = curl(&scene, &wall, &format!("--noproxy '*' http://{address}/"));
		assert!(!worked, "{address}: {said}");
	}
	assert!(service.0.accept().is_err(), "someone got there");
}

#[test]
fn it_gets_what_is_allowed() {
	let scene = Scene::new();
	let outside = TcpListener::bind("127.0.0.1:0").unwrap();
	let address = outside.local_addr().unwrap();
	thread::spawn(move || {
		for stream in outside.incoming() {
			let mut stream = stream.unwrap();
			let _ = stream.read(&mut [0; 4096]);
			let _ = stream.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 5\r\n\r\nhello");
		}
	});
	let wall = Enclosure::raise_with(scene.wall(), |own_server| {
		let mut ways = Ways::real(own_server);
		ways.resolve = Box::new(move |_, _| Ok(vec![address]));
		ways.is_outside = |_| true;
		ways
	})
	.unwrap();
	assert!(
		curl(&scene, &wall, "http://a.example.com/")
			.1
			.contains("not in the list")
	);
	wall.set_hosts(vec!["*.example.com".parse().unwrap()]);
	assert_eq!(
		curl(&scene, &wall, "http://a.example.com/"),
		(true, "hello".into())
	);
}

/// The programs of the system that speak HTTPS, each with its own way of trusting.
#[test]
fn programs_use_a_key_and_never_have_it() {
	let scene = Scene::new();
	let host = keys::tests::Scene::echo();
	let mut with_keys = scene.wall();
	with_keys.keys = Some(host.keyring());
	let wall = Enclosure::raise_with(with_keys, |_| host.ways()).unwrap();
	assert!(!curl(&scene, &wall, "-f https://api.example.com/").0);
	let ask = |path: &str| curl(&scene, &wall, &format!("-f http://astreo.internal{path}"));
	assert!(!ask("/keys").0 && !ask("/keys/API_KEY/evil.example.com").0);
	assert!(ask("/keys/API_KEY/api.example.com").1.contains("noted"));
	wall.renew_keys().unwrap();

	let url = "https://api.example.com/me";
	let node = format!(
		"fetch('{url}', {{ headers: {{ 'x-api-key': process.env.API_KEY }} }}).then(it => it.text()).then(console.log)"
	);
	let python = format!(
		"import os, urllib.request as r; \
		 print(r.urlopen(r.Request('{url}', headers={{'x-api-key': os.environ['API_KEY']}})).read().decode())"
	);
	// The one that Apple builds trusts what it was built with, whatever it is told.
	let python_listens = has("python3")
		&& works(
			&scene,
			&wall,
			"python3 -c 'import ssl; print(ssl.OPENSSL_VERSION)'",
		)
		.starts_with("OpenSSL");
	for (program, script) in [
		(
			"curl",
			format!("curl -sS -m 10 -H \"x-api-key: $API_KEY\" {url}"),
		),
		("curl", format!("curl -sS -m 10 -u \"$API_KEY:\" {url}")),
		// What was already running when it was put.
		(
			"curl",
			format!("unset API_KEY; . \"$ASTREO_KEYS_ENV\"; curl -sS -m 10 {url}?key=$API_KEY"),
		),
		("node", format!("node -e \"{node}\"")),
		("python3", format!("python3 -c \"{python}\"")),
	] {
		if !has(program) || (program == "python3" && !python_listens) {
			continue;
		}
		let said = works(&scene, &wall, &script);
		assert!(
			said.contains("****") && !said.contains("sk_live"),
			"{program}: {said}"
		);
		assert!(host.was_given_the_value(), "{program}");
	}
	let said = works(&scene, &wall, r#"env; cat "$ASTREO_KEYS_ENV""#);
	assert!(
		said.contains("API_KEY=astreo_") && !said.contains("sk_live"),
		"{said}"
	);
	all_fail(
		&scene,
		&wall,
		&[r#"echo x >> "$ASTREO_KEYS_ENV""#, r#"rm "$SSL_CERT_FILE""#],
	);
}

pub(super) fn wait_for<T>(what: &str, mut ask: impl FnMut() -> Option<T>) -> T {
	let limit = Instant::now() + Duration::from_secs(20);
	loop {
		if let Some(answer) = ask() {
			return answer;
		}
		assert!(Instant::now() < limit, "{what}");
		thread::sleep(Duration::from_millis(20));
	}
}

#[test]
fn everything_ends_with_the_wall() {
	let scene = Scene::new();
	let wall = scene.raise();
	// Each one writes for as long as it lives, whatever it did to detach itself.
	let script = r#"
		beat() { while :; do date > "$1"; sleep 0.05; done; }
		beat plain &
		(trap '' HUP TERM INT; beat deaf) &
		perl -e 'use POSIX; exit if fork; POSIX::setsid(); exit if fork; close STDOUT; close STDERR;
			while (1) { open(my $f, ">", "session"); print $f time; close $f; select(undef, undef, undef, 0.05) }'
		beat main
	"#;
	let mut child = wall
		.command("/bin/sh", ["-c", script])
		.unwrap()
		.stdin(Stdio::null())
		.spawn()
		.unwrap();
	let files = ["plain", "deaf", "session", "main"].map(|name| scene.root.join("copy").join(name));
	wait_for("they start", || {
		files.iter().all(|file| file.exists()).then_some(())
	});

	let start = Instant::now();
	let temporary = wall.temporary().to_owned();
	drop(wall);
	assert!(start.elapsed() < Duration::from_secs(3));
	assert!(!child.wait().unwrap().success());
	assert!(!temporary.exists());
	for file in &files {
		fs::remove_file(file).unwrap();
	}
	thread::sleep(Duration::from_millis(400));
	assert!(
		!files.iter().any(|file| file.exists()),
		"something is still alive"
	);
}

#[test]
fn what_has_just_started_also_ends() {
	let scene = Scene::new();
	for _ in 0..10 {
		let wall = scene.raise();
		let mut child = wall
			.command("/bin/sleep", ["1000"])
			.unwrap()
			.spawn()
			.unwrap();
		drop(wall);
		assert!(!child.wait().unwrap().success());
	}
}

#[test]
fn a_wall_ends_without_touching_another() {
	let (one, two) = (Scene::new(), Scene::new());
	let (first, second) = (one.raise(), two.raise());
	let mut child = second
		.command("/bin/sleep", ["1000"])
		.unwrap()
		.spawn()
		.unwrap();
	assert!(
		first
			.ports()
			.iter()
			.all(|port| !second.ports().contains(port))
	);
	all_fail(
		&one,
		&first,
		&[
			&format!("kill -0 {}", child.id()),
			&format!("kill -0 {}", std::process::id()),
		],
	);
	drop(first);
	assert!(child.try_wait().unwrap().is_none());
	drop(second);
	assert!(!child.wait().unwrap().success());
}

#[test]
fn it_has_the_terminal_it_is_given() {
	use std::os::{
		fd::{FromRawFd, OwnedFd},
		unix::process::CommandExt,
	};
	let scene = Scene::new();
	let wall = scene.raise();
	let mut size = libc::winsize {
		ws_row: 33,
		ws_col: 77,
		ws_xpixel: 0,
		ws_ypixel: 0,
	};
	let (mut master, mut slave) = (0, 0);
	// SAFETY: it writes the two files that it opens, and nobody else has them.
	let (mut master, slave) = unsafe {
		let nothing = std::ptr::null_mut();
		assert_eq!(
			libc::openpty(
				&mut master,
				&mut slave,
				nothing,
				nothing.cast(),
				&raw mut size
			),
			0
		);
		(fs::File::from_raw_fd(master), OwnedFd::from_raw_fd(slave))
	};
	let script = "stty size; echo to the terminal > /dev/tty; stty -echo; echo end";
	let mut command = wall.command("/bin/sh", ["-c", script]).unwrap();
	command
		.stdin(slave.try_clone().unwrap())
		.stdout(slave.try_clone().unwrap())
		.stderr(slave);
	// SAFETY: calls to the system with numbers. It is what the terminal part does.
	unsafe {
		command.pre_exec(|| {
			if libc::setsid() == -1 || libc::ioctl(0, libc::TIOCSCTTY as _, 0) == -1 {
				return Err(io::Error::last_os_error());
			}
			Ok(())
		});
	}
	let mut child = command.spawn().unwrap();
	drop(command);
	let (mut said, mut buffer) = (String::new(), [0; 1024]);
	while !said.contains("end") {
		let count = master.read(&mut buffer).unwrap();
		said.push_str(&String::from_utf8_lossy(&buffer[..count]));
	}
	assert!(child.wait().unwrap().success());
	assert!(
		said.contains("33 77") && said.contains("to the terminal"),
		"{said}"
	);
}

#[test]
fn it_gets_none_of_our_variables() {
	let scene = Scene::new();
	let said = works(&scene, &scene.raise(), "env");
	// Cargo gives a lot to its tests.
	assert!(std::env::vars().any(|(name, _)| name.starts_with("CARGO_PKG_")));
	assert!(!said.contains("CARGO_PKG_"), "{said}");
}

#[test]
fn what_can_not_be_a_wall_is_an_error() {
	let scene = Scene::new();
	let home = std::env::home_dir().unwrap();
	let raise = |change: &dyn Fn(&mut Wall)| {
		let mut wall = scene.wall();
		change(&mut wall);
		Enclosure::raise(wall).err().expect("there is a wall")
	};
	assert!(matches!(
		raise(&|wall| wall.copy = scene.root.join("missing")),
		WallError::NoFolder(_)
	));
	assert!(matches!(
		raise(&|wall| wall.copy = scene.root.join("key")),
		WallError::NoFolder(_)
	));
	assert!(matches!(
		raise(&|wall| wall.sealed = vec![scene.root.join("key")]),
		WallError::NoFolder(_)
	));
	assert!(matches!(
		raise(&|wall| wall.writable = vec![home.clone()]),
		WallError::TooWide(_)
	));
	assert!(matches!(
		raise(&|wall| wall.private = "/".into()),
		WallError::TooWide(_)
	));
	fs::write(scene.root.join("copy/.git"), "gitdir: /nowhere").unwrap();
	assert!(matches!(raise(&|_| {}), WallError::UnknownRepository));

	fs::remove_file(scene.root.join("copy/.git")).unwrap();
	assert!(matches!(
		scene.raise().command("no-such-program", [""; 0]),
		Err(WallError::NoProgram(_))
	));
}

/// Whether this computer has it. Without it there is nothing to try.
fn has(program: &str) -> bool {
	let path = std::env::var_os("PATH").unwrap_or_default();
	std::env::split_paths(&path).any(|folder| folder.join(program).is_file())
}

#[test]
fn node_works() {
	if !has("node") {
		return;
	}
	let scene = Scene::new();
	let wall = scene.raise();
	let script = r#"
		const fs = require("fs"), http = require("http"), { exec } = require("child_process");
		fs.mkdirSync("watched");
		fs.watch("watched", () => {
			fs.mkdtempSync(require("os").tmpdir() + "/x");
			const server = http.createServer((_, answer) => answer.end("served")).listen(0, () => {
				exec(`curl -sS http://localhost:${server.address().port}/`, (error, said) => {
					console.log(said);
					process.exit(error || said !== "served" ? 1 : 0);
				});
			});
		});
		setTimeout(() => fs.writeFileSync("watched/a", "a"), 200);
	"#;
	let output = wall
		.command("node", ["-e", script])
		.unwrap()
		.stdin(Stdio::null())
		.output()
		.unwrap();
	assert!(output.status.success(), "{}", said(&output));
}

#[test]
fn rust_works() {
	if !has("cargo") || !has("cc") {
		return;
	}
	let scene = Scene::new();
	works(
		&scene,
		&scene.raise(),
		"cargo init -q --vcs none --name tiny .; cargo test -q --offline",
	);
}

#[test]
#[ignore = "it uses the network"]
fn npm_installs() {
	let scene = Scene::new();
	let mut wall = scene.wall();
	wall.hosts = vec!["registry.npmjs.org".parse().unwrap()];
	let wall = Enclosure::raise(wall).unwrap();
	works(
		&scene,
		&wall,
		r#"npm init -y; npm install is-odd; node -e 'process.exit(require("is-odd")(3) ? 0 : 1)'"#,
	);
	assert!(wall.refusals().try_recv().is_err());
}

#[cfg(target_os = "macos")]
mod on_macos {
	use std::net::TcpStream;

	use super::*;

	#[test]
	fn it_talks_to_no_other_program() {
		let scene = Scene::new();
		let wall = scene.raise();
		// The name of a socket has a limit, and the one of the scene is longer.
		let folder = tempfile::tempdir_in("/tmp").unwrap();
		let socket = folder.path().join("s");
		let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
		listener.set_nonblocking(true).unwrap();
		all_fail(
			&scene,
			&wall,
			&[
				"security show-keychain-info",
				r#"osascript -e 'tell application "Finder" to get version'"#,
				"open -g -j /System/Applications/Calculator.app",
				"launchctl print gui/$(id -u)",
				r#"launchctl submit -l astreo.test -- /usr/bin/touch "$1/escaped"; sleep 1; test -e "$1/escaped""#,
				"ps -E",
				"sandbox-exec -p '(version 1)(allow default)' /usr/bin/true",
				"defaults read com.apple.finder",
				&format!("nc -U '{}' </dev/null", socket.display()),
			],
		);
		assert!(listener.accept().is_err());
	}

	#[test]
	fn it_reads_how_the_network_is_set_up_and_does_not_change_it() {
		let scene = Scene::new();
		let wall = scene.raise();
		works(
			&scene,
			&wall,
			"/usr/sbin/scutil --proxy | grep -q dictionary",
		);
		let said = works(
			&scene,
			&wall,
			r#"printf 'd.init\nset State:/astreo-test\nshow State:/astreo-test\n' | /usr/sbin/scutil"#,
		);
		assert!(said.contains("No such key"), "{said}");
	}

	#[test]
	fn it_does_not_see_the_variables_of_others() {
		if !has("node") {
			return;
		}
		let scene = Scene::new();
		let wall = scene.raise();
		// Not with a program of the system: theirs are hidden for everybody.
		let mut other = Command::new("node");
		let mut other = other
			.args(["-e", "setTimeout(() => {}, 60000)"])
			.env("SECRET", "fake-key")
			.spawn()
			.unwrap();
		let script = r#"
import ctypes, sys
mib = (ctypes.c_int * 3)(1, 49, int(sys.argv[1]))
size = ctypes.c_size_t(1 << 20)
buffer = ctypes.create_string_buffer(1 << 20)
ctypes.CDLL(None).sysctl(mib, 3, buffer, ctypes.byref(size), None, 0)
print("seen" if b"fake-key" in buffer.raw else "hidden")
"#;
		let look = |command: &mut Command| said(&command.output().unwrap());
		thread::sleep(Duration::from_millis(300));
		let id = other.id().to_string();
		let outside = look(Command::new("/usr/bin/python3").args(["-c", script, &id]));
		let inside = look(
			&mut wall
				.command("/usr/bin/python3", ["-c", script, &id])
				.unwrap(),
		);
		other.kill().unwrap();
		other.wait().unwrap();
		assert_eq!((outside.trim(), inside.trim()), ("seen", "hidden"));
	}

	#[test]
	fn it_reaches_its_own_servers_and_not_those_of_the_person() {
		let scene = Scene::new();
		let wall = scene.raise();
		let service = Service::new();
		let of_person = service.port();
		let serve = |address: &str, port: u16| {
			let script = "
import sys, socket
from http.server import *
class Server(HTTPServer):
	address_family = socket.AF_INET6 if ':' in sys.argv[1] else socket.AF_INET
Server((sys.argv[1], int(sys.argv[2])), SimpleHTTPRequestHandler).serve_forever()";
			let mut command = wall
				.command(
					"/usr/bin/python3",
					["-c", script, address, &port.to_string()],
				)
				.unwrap();
			command
				.stdout(Stdio::null())
				.stderr(Stdio::null())
				.spawn()
				.unwrap()
		};
		// A port that the system gives, as a test would take.
		let free = || {
			TcpListener::bind("127.0.0.1:0")
				.unwrap()
				.local_addr()
				.unwrap()
				.port()
		};
		let (own, own_6, kept) = (free(), free(), wall.ports()[0]);
		// The last one is in the port of the person, in another address, to be taken for it.
		let mut children = [
			serve("127.0.0.1", own),
			serve("::1", own_6),
			serve("127.0.0.1", kept),
			serve("::", of_person),
		];
		for port in [own, own_6, kept, of_person] {
			wait_for("it listens", || wall.reach(port).ok());
		}

		for port in [own, own_6] {
			let mut browser = TcpStream::connect(wall.reach(port).unwrap()).unwrap();
			browser.write_all(b"GET /a.txt HTTP/1.0\r\n\r\n").unwrap();
			let mut page = String::new();
			browser.read_to_string(&mut page).unwrap();
			assert!(page.ends_with("one\n"), "{page}");
			assert_eq!(
				curl(&scene, &wall, &format!("http://localhost:{port}/a.txt")),
				(true, "one\n".into())
			);
		}
		let direct = format!("--noproxy '*' http://127.0.0.1:{kept}/a.txt");
		assert_eq!(curl(&scene, &wall, &direct), (true, "one\n".into()));

		curl(
			&scene,
			&wall,
			&format!("-m 1 http://127.0.0.1:{of_person}/a.txt"),
		);
		// To connect and see who answers is ours. What matters is that the task says nothing there.
		while let Ok((mut stream, _)) = service.0.accept() {
			stream
				.set_read_timeout(Some(Duration::from_secs(1)))
				.unwrap();
			let mut heard = Vec::new();
			let _ = stream.read_to_end(&mut heard);
			assert_eq!(heard, b"");
		}
		drop(wall);
		for child in &mut children {
			child.wait().unwrap();
		}
	}
}
