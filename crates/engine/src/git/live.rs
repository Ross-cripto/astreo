//! Tells what a copy changed each time something in it changes.

use std::{
	collections::{BTreeSet, HashMap, HashSet},
	ffi::OsStr,
	fs,
	ops::Range,
	os::unix::ffi::OsStrExt,
	path::{Path, PathBuf},
	sync::{
		Arc,
		atomic::{AtomicBool, Ordering},
		mpsc::{self, Receiver, RecvTimeoutError, Sender},
	},
	thread,
	time::{Duration, Instant},
};

use notify::{
	Config, Event, EventKindMask, PathOp, RecommendedWatcher, RecursiveMode, WatchPathConfig,
	Watcher,
};

use super::{
	GitError, Repository, WorkCopy,
	compare::folded,
	files::{Name, look},
	reader::{Reader, Ticks},
	run::Git,
};
use crate::{Changes, FileChange};

/// An editor writes a file in several steps: this long without news is the end of them.
const QUIET: Duration = Duration::from_millis(20);
/// An agent that never stops writing is told this often.
const LONGEST_WAIT: Duration = Duration::from_millis(250);
/// How often to look when the system cannot tell.
const BLIND: Duration = Duration::from_secs(2);
/// With more files than this at once, it is faster to look at all of them.
const MANY: usize = 200;
/// In macOS one watch is for all that is inside of a folder. In Linux each folder needs its own, and
/// they are counted, so those of libraries would leave none for the rest.
const ONE_BY_ONE: bool = cfg!(not(target_os = "macos"));

/// A copy that is being watched, until this is dropped.
pub struct Watching {
	signals: Sender<Signal>,
	is_over: Arc<AtomicBool>,
}

enum Signal {
	Seen(notify::Result<Event>),
	Open { path: String, lines: Range<usize> },
	Tick { path: String, version: Option<u64> },
	Read(Box<dyn FnOnce(bool) + Send>),
	Stop,
}

impl Repository {
	/// Tells what a copy changed, now and each time it is not the same, until `tell` says no or what
	/// this gives is dropped. `tell` runs in a thread of its own. After an error it tries again with the
	/// next change, unless the copy is gone: that is the last thing it tells.
	pub fn watch(
		&self,
		copy: &WorkCopy,
		ticks: Ticks,
		tell: impl FnMut(Result<Arc<Changes>, GitError>) -> bool + Send + 'static,
	) -> Result<Watching, GitError> {
		self.watch_with(copy, ticks, ONE_BY_ONE, tell)
	}

	pub(super) fn watch_with(
		&self,
		copy: &WorkCopy,
		ticks: Ticks,
		one_by_one: bool,
		mut tell: impl FnMut(Result<Arc<Changes>, GitError>) -> bool + Send + 'static,
	) -> Result<Watching, GitError> {
		let reader = Reader::new(self.tree(copy)?, ticks);
		let (signals, received) = mpsc::channel();
		let is_over = Arc::new(AtomicBool::new(false));
		let watching = Watching {
			signals: signals.clone(),
			is_over: is_over.clone(),
		};
		let tell = move |told| !is_over.load(Ordering::Relaxed) && tell(told);
		thread::Builder::new()
			.name("changes".to_owned())
			.spawn(move || {
				let folders = Folders::new(&reader, one_by_one, signals);
				Live {
					reader,
					folders,
					tell,
					last: None,
				}
				.run(&received);
			})
			.map_err(|error| GitError::Failed(error.to_string()))?;
		Ok(watching)
	}
}

impl Watching {
	/// Shows the lines behind a fold of a file, which come in the next changes that are told.
	pub fn open(&self, file: &FileChange, fold: usize) {
		if let Some(lines) = folded(&file.rows, fold) {
			self.send(Signal::Open {
				path: file.path.clone(),
				lines,
			});
		}
	}

	pub fn open_all(&self, file: &FileChange) {
		self.send(Signal::Open {
			path: file.path.clone(),
			lines: 0..usize::MAX,
		});
	}

	/// The person read a file as it is in `file`, or takes it back.
	pub fn tick(&self, file: &FileChange, is_read: bool) {
		self.send(Signal::Tick {
			path: file.path.clone(),
			version: is_read.then_some(file.version),
		});
	}

	/// Reads all of it again without waiting for news, tells what changed if something did, and then
	/// calls `then` with whether it could be read.
	pub(crate) fn read_again(&self, then: impl FnOnce(bool) + Send + 'static) {
		self.send(Signal::Read(Box::new(then)));
	}

	fn send(&self, signal: Signal) {
		// Nobody listens when the copy is gone, and that was told.
		_ = self.signals.send(signal);
	}
}

impl Drop for Watching {
	fn drop(&mut self) {
		self.is_over.store(true, Ordering::Relaxed);
		self.send(Signal::Stop);
	}
}

struct Live<T> {
	reader: Reader,
	folders: Folders,
	tell: T,
	last: Option<Result<Arc<Changes>, GitError>>,
}

/// What there is to look at.
#[derive(Default)]
struct Pending {
	names: BTreeSet<Name>,
	everything: bool,
	/// What the project ignores can be other than it was.
	rules: bool,
}

impl Pending {
	fn is_empty(&self) -> bool {
		self.names.is_empty() && !self.everything
	}
}

impl<T: FnMut(Result<Arc<Changes>, GitError>) -> bool> Live<T> {
	fn run(mut self, signals: &Receiver<Signal>) {
		let first = self.reader.read_all();
		if !self.tell(first) {
			return;
		}
		// The watch starts late, so that the first picture comes soon. Then what changed in between is
		// looked for.
		self.folders.start(self.reader.git());
		let mut pending = Pending {
			everything: true,
			..Pending::default()
		};
		// A long look leaves as long for the computer to rest.
		let mut rest_until = Instant::now();
		loop {
			if pending.is_empty() {
				let signal = if self.folders.is_blind {
					signals.recv_timeout(BLIND)
				} else {
					signals.recv().map_err(|_| RecvTimeoutError::Disconnected)
				};
				match signal {
					Ok(signal) => {
						if !self.take(signal, &mut pending) {
							return;
						}
					}
					Err(RecvTimeoutError::Timeout) => pending.everything = true,
					Err(RecvTimeoutError::Disconnected) => return,
				}
				if pending.is_empty() {
					continue;
				}
			}
			let latest = Instant::now() + LONGEST_WAIT;
			loop {
				let now = Instant::now();
				let quiet = now + QUIET;
				let until = quiet.min(latest).max(rest_until);
				match signals.recv_timeout(until.saturating_duration_since(now)) {
					Ok(signal) => {
						if !self.take(signal, &mut pending) {
							return;
						}
						if Instant::now() > latest.max(rest_until) {
							break;
						}
					}
					Err(RecvTimeoutError::Timeout) => break,
					Err(RecvTimeoutError::Disconnected) => return,
				}
			}
			let start = Instant::now();
			let looked = self.look(std::mem::take(&mut pending));
			rest_until = Instant::now() + start.elapsed();
			if !self.tell(looked) {
				return;
			}
		}
	}

	/// Notes what a signal says. What the person asks is done at once. False when it is over.
	fn take(&mut self, signal: Signal, pending: &mut Pending) -> bool {
		let done = match signal {
			Signal::Stop => return false,
			Signal::Seen(seen) => {
				self.folders.note(seen, pending);
				return true;
			}
			Signal::Open { path, lines } => self.reader.open(&path, lines),
			Signal::Tick { path, version } => {
				self.reader.tick(&path, version);
				Ok(())
			}
			Signal::Read(then) => {
				let read = self.reader.read_all();
				let is_read = read.is_ok();
				let goes_on = self.tell(read);
				then(is_read);
				return goes_on;
			}
		};
		self.tell(done)
	}

	fn look(&mut self, mut pending: Pending) -> Result<(), GitError> {
		let git = self.reader.git().clone();
		if pending.rules {
			self.folders.forget_rules(&git);
		}
		if !pending.everything {
			self.folders.leave_ignored(&git, &mut pending.names);
			self.folders.follow(&git, &pending.names);
			if pending.names.is_empty() {
				return Ok(());
			}
		}
		if pending.everything || pending.names.len() > MANY {
			return self.reader.read_all();
		}
		let names = pending.names.into_iter().collect();
		self.reader
			.read_some(names)
			.or_else(|_| self.reader.read_all())
	}

	/// Tells what there is now, if it is not what was told. False when nobody wants to know more.
	fn tell(&mut self, looked: Result<(), GitError>) -> bool {
		let now = looked.map(|()| Arc::new(self.reader.changes()));
		let is_same = match (&self.last, &now) {
			(Some(Ok(last)), Ok(now)) => {
				let (last, now) = (&last.files, &now.files);
				last.len() == now.len() && last.iter().zip(now).all(|(a, b)| Arc::ptr_eq(a, b))
			}
			(Some(Err(last)), Err(now)) => last == now,
			_ => false,
		};
		if is_same {
			return true;
		}
		self.last = Some(now.clone());
		let is_gone = matches!(now, Err(GitError::Gone));
		(self.tell)(now) && !is_gone
	}
}

/// The folders of a copy that are watched, and those that are not because the project ignores them.
struct Folders {
	watcher: Option<RecommendedWatcher>,
	root: PathBuf,
	/// Where git keeps what is only of this copy.
	own: PathBuf,
	one_by_one: bool,
	watched: HashSet<PathBuf>,
	/// What is known of each folder: whether the project ignores it.
	ignored: HashMap<Name, bool>,
	/// Some of them could not be watched.
	is_blind: bool,
}

impl Folders {
	fn new(reader: &Reader, one_by_one: bool, signals: Sender<Signal>) -> Self {
		let config = Config::default()
			.with_follow_symlinks(false)
			.with_event_kinds(EventKindMask::CORE);
		let tell = move |seen| _ = signals.send(Signal::Seen(seen));
		Self {
			watcher: RecommendedWatcher::new(tell, config).ok(),
			root: reader.tree().root.clone(),
			own: reader.tree().own.clone(),
			one_by_one,
			watched: HashSet::new(),
			ignored: HashMap::new(),
			is_blind: false,
		}
	}

	fn start(&mut self, git: &Git) {
		if self.one_by_one {
			let own = vec![self.own.clone(), self.own.join("logs")];
			self.watch(own, RecursiveMode::NonRecursive);
			self.walk(git, vec![Name::new()]);
		} else {
			let all = vec![self.own.clone(), self.root.clone()];
			self.watch(all, RecursiveMode::Recursive);
		}
	}

	fn watch(&mut self, folders: Vec<PathBuf>, mode: RecursiveMode) {
		let Some(watcher) = &mut self.watcher else {
			self.is_blind = true;
			return;
		};
		let mut left: Vec<_> = folders
			.iter()
			.map(|folder| PathOp::Watch(folder.clone(), WatchPathConfig::new(mode)))
			.collect();
		self.watched.extend(folders);
		while !left.is_empty() {
			let Err(error) = watcher.update_paths(left) else {
				return;
			};
			// A folder can go away before its turn. Any other thing leaves us without news of it.
			let is_there = match &error.origin {
				Some(PathOp::Watch(path, _)) => path.is_dir(),
				_ => true,
			};
			self.is_blind |= is_there;
			left = error.remaining;
		}
	}

	/// Watches some folders and all that are inside of them, but those the project ignores.
	fn walk(&mut self, git: &Git, mut folders: Vec<Name>) {
		while !folders.is_empty() {
			self.decide(git, folders.iter().filter(|name| !name.is_empty()).cloned());
			folders.retain(|name| !self.is_ignored(name));
			let places = folders.iter().map(|name| self.root.join(name)).collect();
			self.watch(places, RecursiveMode::NonRecursive);
			let mut inside = Vec::new();
			for folder in &folders {
				let entries = fs::read_dir(self.root.join(folder));
				for entry in entries.into_iter().flatten().flatten() {
					let is_folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
					if is_folder && entry.file_name() != ".git" {
						inside.push(Path::new(folder).join(entry.file_name()).into_os_string());
					}
				}
			}
			folders = inside;
		}
	}

	/// Keeps the watches as the folders are, after something happened to some names.
	fn follow(&mut self, git: &Git, names: &BTreeSet<Name>) {
		if !self.one_by_one {
			return;
		}
		let (mut new, mut gone) = (Vec::new(), Vec::new());
		for name in names {
			let place = self.root.join(name);
			if look(&self.root, name).is_some_and(|now| now.is_folder()) {
				new.push(name.clone());
			} else if self.watched.contains(&place) {
				gone.push(place);
			}
		}
		// The old ones first: a folder that moved is the same one for the system, with its old name.
		if !gone.is_empty()
			&& let Some(watcher) = &mut self.watcher
		{
			self.watched.retain(|watched| {
				let is_gone = gone.iter().any(|gone| watched.starts_with(gone));
				if is_gone {
					_ = watcher.unwatch(watched);
				}
				!is_gone
			});
		}
		self.walk(git, new);
	}

	/// Notes what changed, from what the system says.
	fn note(&self, seen: notify::Result<Event>, pending: &mut Pending) {
		let Ok(event) = seen else {
			pending.everything = true;
			return;
		};
		if event.need_rescan() || event.paths.is_empty() {
			pending.everything = true;
			pending.rules = true;
		}
		for path in event.paths {
			if let Ok(inside) = path.strip_prefix(&self.own) {
				// The rest is what git and we write there while we look.
				if ["index", "HEAD", "logs/HEAD"]
					.map(Path::new)
					.contains(&inside)
				{
					pending.everything = true;
					pending.rules = true;
				}
				continue;
			}
			let Ok(name) = path.strip_prefix(&self.root) else {
				continue;
			};
			if name.components().any(|part| part.as_os_str() == ".git")
				|| self.is_inside_ignored(name)
			{
				continue;
			}
			if name.file_name() == Some(OsStr::new(".gitignore")) {
				pending.rules = true;
				pending.everything = true;
			}
			// In macOS the letters with marks can come in another way than git has them.
			if name.as_os_str().is_empty() || !name.as_os_str().is_ascii() {
				pending.everything = true;
			} else {
				pending.names.insert(name.as_os_str().to_owned());
			}
		}
	}

	fn is_ignored(&self, name: &OsStr) -> bool {
		self.ignored.get(name) == Some(&true)
	}

	fn is_inside_ignored(&self, name: &Path) -> bool {
		name.ancestors()
			.skip(1)
			.any(|folder| self.is_ignored(folder.as_os_str()))
	}

	/// Takes away what is inside of folders the project ignores.
	fn leave_ignored(&mut self, git: &Git, names: &mut BTreeSet<Name>) {
		let folders: BTreeSet<_> = names
			.iter()
			.flat_map(|name| Path::new(name).ancestors().skip(1))
			.filter(|folder| !folder.as_os_str().is_empty())
			.map(|folder| folder.as_os_str().to_owned())
			.collect();
		self.decide(git, folders);
		names.retain(|name| !self.is_inside_ignored(Path::new(name)));
	}

	/// Asks git which of some folders the project ignores, if it is not known.
	fn decide(&mut self, git: &Git, folders: impl IntoIterator<Item = Name>) {
		let mut folders: Vec<_> = folders
			.into_iter()
			.filter(|folder| !self.ignored.contains_key(folder))
			.filter(|folder| !self.is_inside_ignored(Path::new(folder)))
			.collect();
		folders.sort();
		if folders.is_empty() {
			return;
		}
		let ignored = ignored(git, &folders).unwrap_or_default();
		for folder in folders {
			let is_ignored = ignored.contains(&folder);
			self.ignored.insert(folder, is_ignored);
		}
	}

	fn forget_rules(&mut self, git: &Git) {
		self.ignored.clear();
		if self.one_by_one {
			self.walk(git, vec![Name::new()]);
		}
	}
}

/// Which of some folders the project ignores. One with something in the repository is not.
fn ignored(git: &Git, folders: &[Name]) -> Result<HashSet<Name>, GitError> {
	let mut names = Vec::new();
	for folder in folders {
		names.extend(folder.as_bytes());
		names.push(0);
	}
	let command = git.command(["check-ignore", "-z", "--stdin"])?;
	// It fails when there is none.
	let said = git.output(command, &names)?.stdout;
	let mut ignored = HashSet::new();
	for name in said
		.split(|byte| *byte == 0)
		.filter(|name| !name.is_empty())
	{
		let name = OsStr::from_bytes(name);
		let known = [
			OsStr::new("ls-files"),
			OsStr::new("-z"),
			OsStr::new("--"),
			name,
		];
		if git.run(known)?.is_empty() {
			ignored.insert(name.to_owned());
		}
	}
	Ok(ignored)
}
