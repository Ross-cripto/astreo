//! Where an agent that only looks at a task works: a copy of its files as they are now and a wall
//! around it. Whatever is done in it stays in it, and all of it goes when the agent is done.

use std::{
	collections::HashSet,
	ffi::{OsStr, OsString},
	fs::{self, File},
	io::{self, ErrorKind},
	os::{
		fd::AsFd,
		unix::{
			ffi::OsStrExt,
			fs::{PermissionsExt, symlink},
		},
	},
	path::{Path, PathBuf},
	sync::{
		Mutex, PoisonError,
		atomic::{AtomicBool, Ordering},
	},
};

use rustix::fs::{AtFlags, CWD, Dir, FileType, Mode, OFlags, openat, readlinkat, statat};

use super::{Halt, apart::Walls, bring::private_folder};
use crate::{
	GitError, WorkCopy,
	git::alone,
	others::words,
	project::{
		self,
		cli::{git, git_told},
	},
	sandbox,
};

/// In the folder of Astreo, where they are, those of each time that it is opened in one of their own.
pub(super) const VISITS: &str = "visits";

/// Where the package managers keep what they brought, in the home of a task. Without the network, the
/// tests of many projects only run with it.
const CACHES: &[&str] = &[
	".bun/install",
	".cache",
	".cargo/git",
	".cargo/registry",
	".composer/cache",
	".gem",
	".gradle/caches",
	".gradle/wrapper",
	".local/share/gem",
	".local/share/pnpm",
	".m2/repository",
	".npm",
	".nuget/packages",
	".pub-cache",
	".yarn",
	"Library/Caches",
	"Library/pnpm",
	"go/pkg",
];

/// What an agent reads of the changes before it looks at the files.
const MOST_TOLD: usize = 1024 * 1024;
const LONGEST_NAME: usize = 300;

/// What is in them was downloaded, so nothing there is the person's.
const PACKAGES: &str = "node_modules";

/// Held by the task and by who makes it ready. None of it is for the engine's thread: it waits for the
/// disk and for processes.
pub(super) struct Nest {
	folder: PathBuf,
	over: AtomicBool,
	/// Held while it is being made, so that it is not taken away at the same time.
	walls: Mutex<Option<Walls>>,
}

/// What does not go into the copy.
pub(super) struct Without<F> {
	/// True for a file, from the root of the copy, that the agents of the task have to ask for.
	pub closed: F,
	/// Links can lead to what the agent has at its side, and who wrote these is not known.
	pub links: bool,
}

impl Nest {
	pub fn new(folder: PathBuf) -> Self {
		Self {
			folder,
			over: AtomicBool::new(false),
			walls: Mutex::new(None),
		}
	}

	pub fn folder(&self) -> &Path {
		&self.folder
	}

	pub fn walls(&self) -> Option<Walls> {
		self.lock().clone()
	}

	/// Leaves everything ready with `make`, unless it is taken away first.
	pub fn rise(&self, make: impl FnOnce() -> Result<Walls, Halt>) -> Result<(), Halt> {
		let mut walls = self.lock();
		// Nobody would take it away again.
		if self.is_over() {
			return Err(Halt::Wall(io::Error::from(ErrorKind::Interrupted).into()));
		}
		let made = make()?;
		// For who finds it if Astreo ends before.
		if let Some(mark) = made.code.mark() {
			fs::write(self.folder.join(MARK), mark).map_err(|error| Halt::Wall(error.into()))?;
		}
		*walls = Some(made);
		Ok(())
	}

	fn is_over(&self) -> bool {
		self.over.load(Ordering::Relaxed)
	}

	/// What is being made stops as soon as it can, and nothing else is.
	pub fn give_up(&self) {
		self.over.store(true, Ordering::Relaxed);
	}

	/// Ends what runs in it and deletes it.
	pub fn clear(&self) {
		self.give_up();
		let mut walls = self.lock();
		if let Some(walls) = walls.take() {
			walls.fall();
		}
		delete(&self.folder);
	}

	/// The files of the task as they are now, those that git leaves out too, because the libraries are
	/// among them. Gives also where the objects of its repository are, which its own needs to read.
	pub fn fill(
		&self,
		task: &WorkCopy,
		without: &Without<impl Fn(&Path) -> bool>,
	) -> Result<(WorkCopy, PathBuf), GitError> {
		let failed = |error: io::Error| GitError::Failed(error.to_string());
		let root = self.folder.join("copy");
		private_folder(&root).map_err(failed)?;
		let root = root.canonicalize().map_err(failed)?;
		let from = open(CWD, task.root.as_os_str()).map_err(failed)?;
		for name in names(&from).map_err(failed)? {
			// Its own leads to the one of the person.
			if name != ".git" {
				self.bring(&from, &name, &root.join(&name))
					.map_err(failed)?;
			}
		}
		let mut out = Vec::new();
		take_out(&root, &root, without, &mut out).map_err(failed)?;
		let (objects, commit) = alone(&task.root, &root)?;
		let told = || -> Result<(), project::Error> {
			git(&root, &["reset", "--mixed", "--quiet", &commit])?;
			hide(&root, &out)
		};
		told().map_err(|error| GitError::Failed(format!("{error:?}")))?;
		let inside = task
			.folder
			.strip_prefix(&task.root)
			.unwrap_or(Path::new(""));
		let copy = WorkCopy {
			folder: root.join(inside),
			root,
			..task.clone()
		};
		Ok((copy, objects))
	}

	/// What the task downloaded, out of its home and into this one, given the folder of each. Without it
	/// there is more that does not run, and it can be looked at anyway.
	pub fn bring_caches(&self, from: &Path, to: &Path) {
		for cache in CACHES {
			_ = self.bring_cache(&Path::new("home").join(cache), from, to);
		}
	}

	fn bring_cache(&self, cache: &Path, from: &Path, to: &Path) -> io::Result<()> {
		let (Some(folder), Some(name)) = (cache.parent(), cache.file_name()) else {
			return Ok(());
		};
		let mut from = open(CWD, from.as_os_str())?;
		for part in folder {
			from = open(&from, part)?;
		}
		fs::create_dir_all(to.join(folder))?;
		self.bring(&from, name, &to.join(cache))
	}

	fn bring(&self, folder: &File, name: &OsStr, to: &Path) -> io::Result<()> {
		if self.is_over() {
			return Err(ErrorKind::Interrupted.into());
		}
		let brought = self.bring_as_it_is(folder, name, to);
		match brought {
			// The task may be at work, and what was there a moment ago is not.
			Err(error)
				if matches!(
					error.kind(),
					ErrorKind::NotFound | ErrorKind::PermissionDenied | ErrorKind::NotADirectory
				) || error.raw_os_error() == Some(libc::ELOOP) =>
			{
				Ok(())
			}
			brought => brought,
		}
	}

	fn bring_as_it_is(&self, folder: &File, name: &OsStr, to: &Path) -> io::Result<()> {
		let about = statat(folder, name, AtFlags::SYMLINK_NOFOLLOW)?;
		match FileType::from_raw_mode(about.st_mode) {
			FileType::Symlink => {
				let leads = readlinkat(folder, name, Vec::new())?;
				return symlink(OsStr::from_bytes(leads.as_bytes()), to);
			}
			FileType::RegularFile | FileType::Directory => {}
			// A pipe or a socket is of the program that made it.
			_ => return Ok(()),
		}
		let from = open(folder, name)?;
		if is_made_again(&from) || bring_whole(&from, to) {
			return Ok(());
		}
		let about = from.metadata()?;
		if about.is_dir() {
			fs::create_dir(to)?;
			for name in names(&from)? {
				self.bring(&from, &name, &to.join(&name))?;
			}
		} else if about.is_file() {
			io::copy(&mut &from, &mut File::create_new(to)?)?;
		}
		// At the end: a folder that can't be written can't be filled either.
		fs::set_permissions(to, about.permissions())
	}

	fn lock(&self) -> std::sync::MutexGuard<'_, Option<Walls>> {
		self.walls.lock().unwrap_or_else(PoisonError::into_inner)
	}
}

/// The file with what finds the processes of a wall.
const MARK: &str = "wall";

/// Opens what has that name in a folder, and never through a link. The task can change any folder of its
/// own for one while it is looked at, and what comes in here is at hand of its code.
fn open(folder: impl AsFd, name: &OsStr) -> io::Result<File> {
	let flags = OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
	Ok(openat(folder, name, flags, Mode::empty())?.into())
}

fn names(folder: &File) -> io::Result<Vec<OsString>> {
	let mut names = Vec::new();
	for entry in Dir::read_from(folder)? {
		let entry = entry?;
		let name = OsStr::from_bytes(entry.file_name().to_bytes());
		if name != "." && name != ".." {
			names.push(name.to_owned());
		}
	}
	Ok(names)
}

/// A file, or a folder with everything in it at once, which takes a tenth of the time. The disk keeps once
/// what neither has changed.
#[cfg(target_os = "macos")]
fn bring_whole(from: &File, to: &Path) -> bool {
	use rustix::fs::{CloneFlags, fclonefileat};

	let brought = fclonefileat(from, CWD, to, CloneFlags::NOFOLLOW).is_ok();
	if !brought {
		delete(to);
	}
	brought
}

#[cfg(not(target_os = "macos"))]
fn bring_whole(_: &File, _: &Path) -> bool {
	false
}

/// True for what a compiler makes again by itself, where a copy can take as much disk as the original.
fn is_made_again(folder: &File) -> bool {
	cfg!(not(target_os = "macos"))
		&& statat(folder, "CACHEDIR.TAG", AtFlags::SYMLINK_NOFOLLOW).is_ok()
}

/// Notes in `out` what it takes out.
fn take_out(
	root: &Path,
	folder: &Path,
	without: &Without<impl Fn(&Path) -> bool>,
	out: &mut Vec<PathBuf>,
) -> io::Result<()> {
	for entry in fs::read_dir(folder)? {
		let entry = entry?;
		let (path, kind) = (entry.path(), entry.file_type()?);
		if kind.is_dir() {
			if without.links || entry.file_name() != PACKAGES {
				take_out(root, &path, without, out)?;
			}
			continue;
		}
		let is_closed = || (without.closed)(path.strip_prefix(root).unwrap_or(&path));
		if !(kind.is_symlink() && without.links || is_closed()) {
			continue;
		}
		if fs::remove_file(&path).is_err() {
			fs::set_permissions(folder, fs::Permissions::from_mode(0o700))?;
			fs::remove_file(&path)?;
		}
		out.push(path);
	}
	Ok(())
}

/// Writes in `file` all that the task changed since `base`, and gives the names of the files that did,
/// from the folder of the project. Nothing of what is closed is in there.
pub(super) fn note_changes(
	copy: &WorkCopy,
	base: &str,
	without: &Without<impl Fn(&Path) -> bool>,
	file: &Path,
) -> Result<Vec<String>, GitError> {
	let note = || -> Result<Vec<String>, project::Error> {
		let folder = &copy.folder;
		let new = git(
			folder,
			&["ls-files", "--others", "--exclude-standard", "-z"],
		)?;
		if !new.is_empty() {
			let arguments = [
				"--literal-pathspecs",
				"add",
				"--intent-to-add",
				"--pathspec-from-file=-",
				"--pathspec-file-nul",
			];
			git_told(folder, &arguments, Some(new))?;
		}
		let inside = folder.strip_prefix(&copy.root).unwrap_or(Path::new(""));
		// The names are taken as they are in every other call, and then none can be left out.
		let diff = [
			"--no-literal-pathspecs",
			"diff",
			"--no-ext-diff",
			"--no-textconv",
			"--relative",
		];
		let names = git(folder, &[&diff[..], &["--name-only", "-z", base]].concat())?;
		let mut arguments: Vec<OsString> = diff.map(OsString::from).into();
		arguments.extend([base, "--", "."].map(OsString::from));
		let mut changed = Vec::new();
		for name in names.split(|byte| *byte == 0).filter(|it| !it.is_empty()) {
			let name = OsStr::from_bytes(name);
			if (without.closed)(&inside.join(name)) {
				let mut closed = OsString::from(":(exclude,literal)");
				closed.push(name);
				arguments.push(closed);
			} else {
				changed.push(words::line(&name.to_string_lossy(), LONGEST_NAME));
			}
		}
		let mut told = git(folder, &arguments)?;
		if told.len() > MOST_TOLD {
			let end = told[..MOST_TOLD].iter().rposition(|byte| *byte == b'\n');
			told.truncate(end.map_or(0, |end| end + 1));
			told.extend_from_slice(
				b"[It is too long, and the rest is not here: read the files.]\n",
			);
		}
		fs::write(file, told).map_err(|error| project::Error::Failed(error.to_string()))?;
		Ok(changed)
	};
	note().map_err(|error| GitError::Failed(format!("{error:?}")))
}

/// Git does not tell as deleted what was taken out, which the task still has.
fn hide(root: &Path, out: &[PathBuf]) -> Result<(), project::Error> {
	if out.is_empty() {
		return Ok(());
	}
	let known = git(root, &["ls-files", "-z"])?;
	let known: HashSet<&[u8]> = known.split(|byte| *byte == 0).collect();
	let mut hidden = Vec::new();
	for path in out.iter().filter_map(|path| path.strip_prefix(root).ok()) {
		let path = path.as_os_str().as_bytes();
		if known.contains(path) {
			hidden.extend_from_slice(path);
			hidden.push(0);
		}
	}
	let arguments = ["update-index", "--skip-worktree", "-z", "--stdin"];
	git_told(root, &arguments, Some(hidden)).map(drop)
}

/// Deletes a folder. Some package managers leave theirs so that nobody can write in them, and then
/// nothing in them can be deleted either.
fn delete(folder: &Path) {
	match fs::remove_dir_all(folder) {
		Err(error) if error.kind() != ErrorKind::NotFound => {
			let_write(folder);
			_ = fs::remove_dir_all(folder);
		}
		_ => {}
	}
}

fn let_write(folder: &Path) {
	_ = fs::set_permissions(folder, fs::Permissions::from_mode(0o700));
	for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
		if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
			let_write(&entry.path());
		}
	}
}

/// Ends and deletes what was left by an Astreo that did not close. `now` is the folder of this one.
pub(super) fn sweep(visits: &Path, now: &OsStr) {
	for old in fs::read_dir(visits).into_iter().flatten().flatten() {
		if old.file_name() == now {
			continue;
		}
		for nest in fs::read_dir(old.path()).into_iter().flatten().flatten() {
			if let Ok(mark) = fs::read_to_string(nest.path().join(MARK)) {
				sandbox::end_left(&mark);
			}
		}
		delete(&old.path());
	}
}

#[cfg(test)]
mod tests {
	use std::{
		process::{Command as Program, Stdio},
		thread,
		time::Duration,
	};

	use super::*;
	use crate::{
		Agent, Repository, Start, TaskId,
		desk::bring::{Folders, Job, wall},
		project::testing::Folder,
		sandbox::Enclosure,
	};

	struct Scene {
		folder: Folder,
		task: WorkCopy,
		nest: Nest,
	}

	/// A task that changed a file, wrote another one, and has a library and a file with keys that git
	/// does not know.
	fn scene() -> Scene {
		let folder = Folder::new();
		let project = Folder(folder.path().join("project"));
		fs::create_dir_all(project.path()).unwrap();
		project.git(&["init", "-q", "-b", "main"]);
		project.write("read.txt", "one\ntwo\n");
		project.write("known.key", "old\n");
		project.write(".gitignore", "node_modules\n.env\n");
		project.commit("first");
		let copies = folder.path().join("copies");
		let repository = Repository::open(project.path(), &copies).unwrap();
		let task = repository.create("Look", Start::CheckedOut).unwrap();
		for (path, text) in [
			("read.txt", "one\n2\n"),
			("new.txt", "new\n"),
			(".env", "KEY=1\n"),
			("node_modules/lib/index.js", "lib\n"),
		] {
			let path = task.root.join(path);
			fs::create_dir_all(path.parent().unwrap()).unwrap();
			fs::write(path, text).unwrap();
		}
		// It goes with `folder`.
		std::mem::forget(project);
		let nest = Nest::new(folder.path().join("data/visits/now/1"));
		Scene { folder, task, nest }
	}

	fn all(nest: &Nest, task: &WorkCopy) -> (WorkCopy, PathBuf) {
		let without = Without {
			closed: |_: &Path| false,
			links: false,
		};
		nest.fill(task, &without).unwrap()
	}

	fn says(folder: &Path, arguments: &[&str]) -> String {
		String::from_utf8(git(folder, arguments).unwrap()).unwrap()
	}

	#[test]
	fn the_copy_has_what_the_task_has_now() {
		let scene = scene();
		let (task, nest) = (&scene.task, &scene.nest);
		let (copy, _) = all(nest, task);
		for path in ["read.txt", "new.txt", ".env", "node_modules/lib/index.js"] {
			assert_eq!(
				fs::read(copy.root.join(path)).unwrap(),
				fs::read(task.root.join(path)).unwrap(),
				"{path}"
			);
		}
		for asked in [&["status", "--porcelain"][..], &["diff", "HEAD"]] {
			assert_eq!(says(&copy.root, asked), says(&task.root, asked));
		}
		assert!(copy.root.join(".git").is_dir(), "its repository is its own");
	}

	#[test]
	fn what_is_closed_is_not_in_the_copy_and_is_not_told_as_deleted() {
		let scene = scene();
		let (task, nest) = (&scene.task, &scene.nest);
		symlink("read.txt", task.root.join("link")).unwrap();
		let without = Without {
			closed: |path: &Path| {
				path.ends_with(".env") || path.extension() == Some(OsStr::new("key"))
			},
			links: true,
		};
		let (copy, _) = nest.fill(task, &without).unwrap();
		for path in [".env", "known.key", "link"] {
			assert!(copy.root.join(path).symlink_metadata().is_err(), "{path}");
			assert!(task.root.join(path).symlink_metadata().is_ok(), "{path}");
		}
		assert_eq!(
			says(&copy.root, &["status", "--porcelain"]),
			" M read.txt\n?? new.txt\n"
		);
	}

	#[test]
	fn what_changed_is_told_without_what_is_closed() {
		let scene = scene();
		let (task, nest) = (&scene.task, &scene.nest);
		fs::write(task.root.join("known.key"), "secret\n").unwrap();
		git(&task.root, &["add", "known.key"]).unwrap();
		let commit = [
			"-c",
			"user.name=a",
			"-c",
			"user.email=a",
			"commit",
			"-qm",
			"b",
		];
		git(&task.root, &commit).unwrap();
		let without = Without {
			closed: |path: &Path| path == Path::new("known.key"),
			links: false,
		};
		let (copy, _) = nest.fill(task, &without).unwrap();
		let file = nest.folder().join("changes.diff");
		let names = note_changes(&copy, &task.base, &without, &file).unwrap();
		assert_eq!(names, ["new.txt", "read.txt"]);
		let told = fs::read_to_string(file).unwrap();
		assert!(
			told.contains("-two\n+2\n") && told.contains("+new\n"),
			"{told}"
		);
		assert!(!told.contains("secret"), "{told}");
	}

	#[test]
	fn nothing_is_left_of_it_even_if_it_can_not_be_written() {
		let scene = scene();
		let (task, nest) = (&scene.task, &scene.nest);
		let closed = task.root.join("node_modules/lib");
		fs::set_permissions(&closed, fs::Permissions::from_mode(0o500)).unwrap();
		let (copy, _) = all(nest, task);
		assert!(copy.root.join("node_modules/lib/index.js").is_file());
		nest.clear();
		assert!(!nest.folder().exists());
		fs::set_permissions(&closed, fs::Permissions::from_mode(0o700)).unwrap();
	}

	#[test]
	fn what_is_taken_away_is_not_made_after() {
		let scene = scene();
		let (task, nest) = (&scene.task, &scene.nest);
		nest.clear();
		let without = Without {
			closed: |_: &Path| false,
			links: false,
		};
		assert!(nest.fill(task, &without).is_err());
		assert!(nest.rise(|| panic!("nobody would end it")).is_err());
	}

	/// The code of the task runs beside what is brought, and could read there what its wall doesn't let.
	#[test]
	fn what_a_link_leads_to_is_not_brought() {
		let folder = Folder::new();
		folder.write("person/registry/credentials", "the-sign-in");
		folder.write("good/home/.npm/lib", "lib");
		for task in ["cache", "above", "home"] {
			folder.write(&format!("{task}/kept"), "");
		}
		fs::create_dir_all(folder.path().join("cache/home/.cargo")).unwrap();
		fs::create_dir(folder.path().join("above/home")).unwrap();
		fs::create_dir_all(folder.path().join("person/.cargo")).unwrap();
		for (link, leads) in [
			("good/home/.npm/link", "person/registry"),
			("cache/home/.cargo/registry", "person/registry"),
			("above/home/.cargo", "person"),
			("person/.cargo/registry", "person/registry"),
			("home/home", "person"),
		] {
			symlink(folder.path().join(leads), folder.path().join(link)).unwrap();
		}
		let nest = Nest::new(folder.path().join("nest"));
		for task in ["good", "cache", "above", "home"] {
			let to = nest.folder().join(task);
			nest.bring_caches(&folder.path().join(task), &to);
			// What is a link there is a link here, and the wall of who is here decides where it leads.
			let found = Program::new("grep")
				.args(["-r", "the-sign-in"])
				.arg(&to)
				.output();
			assert!(found.unwrap().stdout.is_empty(), "{task}");
		}
		let brought = |path: &str| fs::read_to_string(nest.folder().join(path));
		assert_eq!(brought("good/home/.npm/lib").unwrap(), "lib");
	}

	/// What the wall gives to an agent that looks, with nobody in it.
	fn raised(scene: &Scene) -> (WorkCopy, Walls) {
		let data = scene.folder.path().join("data");
		let (copy, objects) = all(&scene.nest, &scene.task);
		let job = Job {
			agent: Agent::Claude,
			copy: copy.clone(),
			folders: Folders::new(data.clone(), TaskId(1)).of_visit(scene.nest.folder()),
			keys: None,
			others: false,
			packages: Vec::new(),
			objects: Some(objects),
		};
		let wall = wall(&job, &data.join("account")).unwrap();
		let wall = Enclosure::raise(wall).unwrap();
		(copy, Walls::one(wall))
	}

	fn runs(walls: &Walls, line: &str, about: &Path) -> bool {
		let mut command = walls
			.code
			.command("/bin/sh", ["-c", line, "sh", about.to_str().unwrap()])
			.unwrap();
		let quiet = command.stdout(Stdio::null()).stderr(Stdio::null());
		quiet.status().unwrap().success()
	}

	#[test]
	fn from_inside_only_its_copy_changes() {
		let scene = scene();
		let (copy, walls) = raised(&scene);
		let task = &scene.task.root;
		assert!(runs(
			&walls,
			"echo mine > read.txt && git diff --quiet HEAD -- .gitignore",
			task
		));
		assert!(runs(
			&walls,
			"git add --all && git -c user.name=a -c user.email=a commit -qm a",
			task
		));
		for line in [
			r#"echo mine > "$1/read.txt""#,
			r#"rm "$1/new.txt""#,
			r#"cat "$1/read.txt""#,
			r#"git -C "$1" log"#,
		] {
			assert!(!runs(&walls, line, task), "{line}");
		}
		assert_eq!(
			fs::read_to_string(task.join("read.txt")).unwrap(),
			"one\n2\n"
		);
		assert_eq!(
			fs::read_to_string(copy.root.join("read.txt")).unwrap(),
			"mine\n"
		);
		assert_eq!(says(task, &["log", "--format=%s", "--all"]), "first\n");
		walls.fall();
	}

	/// What another Astreo left behind when it died in the middle.
	#[test]
	fn what_was_left_ends_and_goes() {
		let scene = scene();
		let (_, walls) = raised(&scene);
		let alive = scene.folder.path().join("data/account/alive");
		scene.nest.rise(|| Ok(walls)).unwrap();
		let walls = scene.nest.walls().unwrap();
		let mut left = walls
			.code
			.command(
				"/bin/sh",
				["-c", r#"while :; do date > "$1"; sleep 0.05; done"#, "sh"],
			)
			.unwrap();
		let mut left = left.arg(&alive).spawn().unwrap();
		while !alive.exists() {
			thread::sleep(Duration::from_millis(5));
		}
		let visits = scene.folder.path().join("data/visits");
		sweep(&visits, OsStr::new("now"));
		assert!(
			left.try_wait().unwrap().is_none(),
			"it is of who is open now"
		);
		sweep(&visits, OsStr::new("later"));
		// Where the system ends it by itself, there is nobody gone yet.
		if cfg!(target_os = "macos") {
			assert!(!left.wait().unwrap().success());
		}
		assert!(!scene.nest.folder().exists());
		drop(walls);
		scene.nest.clear();
		_ = left.wait();
	}
}
