//! What a copy changed, kept ready: only the files that change are read again.

use std::{
	collections::{BTreeMap, HashMap, HashSet},
	ffi::OsStr,
	ops::Range,
	path::{Component, Path},
	sync::{Arc, Mutex, PoisonError},
	thread,
	time::{SystemTime, UNIX_EPOCH},
};

use sha2::{Digest, Sha256};

use super::{
	GitError, Repository, WorkCopy,
	compare::{Side, Text, compare},
	copies::Tree,
	files::{Content, LARGEST, Name, different, look, read},
	renames::{Print, renames},
	run::{Git, Object, Stamp},
};
use crate::{Changes, Fate, FileChange, Unshown, syntax::Syntax};

/// From this size on, a file is kept as it was read, to read again only what changes in it.
const WORTH_KEEPING: usize = 64 * 1024;
/// With more new files than this, they are libraries or data that the project forgot to ignore.
const MOST_NEW: usize = 2000;
/// A disk can give the same time to two changes as close as this, in nanoseconds.
const SAME_TIME: i128 = 20_000_000;
const MOST_THREADS: usize = 8;

/// Which version of each file the person ticked as read, by its path.
pub type Ticks = BTreeMap<String, u64>;

pub(super) struct Reader {
	tree: Tree,
	/// The commit the copy is at, and the one its changes are counted from.
	head: String,
	base: String,
	files: BTreeMap<Name, File>,
	/// What the files that are gone were, by their object, and what the new ones are, to know which one
	/// is which.
	gone: HashMap<String, Option<Print>>,
	new: HashMap<(Name, Stamp), Option<Print>>,
	ticks: Ticks,
}

/// A file that is not as it was.
#[derive(Default)]
struct File {
	old: Option<String>,
	now: Option<Stamp>,
	/// The lines the person opened, by their number in the old text.
	open: Vec<Range<usize>>,
	/// Git says it changed. When we only saw it being written, it can be as it was.
	is_sure: bool,
	/// It has to be read again, whatever its stamp says.
	is_stale: bool,
	made: Option<Made>,
}

/// What was said of a file, and of what.
struct Made {
	source: Source,
	change: Option<Arc<FileChange>>,
	kept: Option<Kept>,
}

#[derive(Clone, PartialEq, Eq)]
struct Source {
	old: Option<String>,
	/// The name it had.
	from: Option<Name>,
	now: Option<Stamp>,
	open: Vec<Range<usize>>,
	/// It is one of too many.
	only_name: bool,
}

/// Both sides of a large file, already read.
struct Kept {
	old: Side,
	new: Side,
}

/// A file to read again.
struct Job {
	name: Name,
	source: Source,
	before: Option<Arc<FileChange>>,
	kept: Option<Kept>,
	/// What it was. None when it is in `kept`, or when it was not there.
	old: Option<Content>,
}

#[derive(Default)]
struct Done {
	change: Option<FileChange>,
	kept: Option<Kept>,
	/// No line changed. It can be how they end or what kind of file it is, or nothing at all: what
	/// counts as a change there is for git to say.
	is_doubtful: bool,
}

impl Repository {
	/// What a copy changed since its task started, at this moment.
	pub fn changes(&self, copy: &WorkCopy, ticks: &Ticks) -> Result<Changes, GitError> {
		let mut reader = Reader::new(self.tree(copy)?, ticks.clone());
		reader.read_all()?;
		Ok(reader.changes())
	}

	/// A file as it was before the task. Nothing when it was not there, or is not text.
	pub(crate) fn before(&self, copy: &WorkCopy, path: &str) -> Result<Option<String>, GitError> {
		let mut reader = Reader::new(self.tree(copy)?, Ticks::new());
		reader.find_base()?;
		// Each line is the name of another object.
		if path.contains('\n') {
			return Ok(None);
		}
		let name = format!("{}:{path}", reader.base);
		Ok(match reader.git().objects(&[name], LARGEST)?.pop() {
			Some(Object::Bytes(bytes)) => String::from_utf8(bytes).ok(),
			_ => None,
		})
	}

	/// The commit that the changes of a copy are counted from.
	pub(crate) fn base(&self, copy: &WorkCopy) -> Result<String, GitError> {
		let mut reader = Reader::new(self.tree(copy)?, Ticks::new());
		reader.find_base()?;
		Ok(reader.base)
	}

	/// A file of a copy with all its lines, also when it did not change.
	pub fn file(&self, copy: &WorkCopy, path: &str) -> Result<FileChange, GitError> {
		let mut reader = Reader::new(self.tree(copy)?, Ticks::new());
		reader.find_base()?;
		let name = Name::from(path);
		// Git refuses a path out of the copy, and it is the same answer as for one that is not there.
		if !is_inside(&name) {
			return Err(GitError::Gone);
		}
		if different(&reader.tree.git, &reader.base, std::slice::from_ref(&name))?.is_empty() {
			return reader.same(name).ok_or(GitError::Gone);
		}
		reader.read_all()?;
		reader.open(path, 0..usize::MAX)?;
		let mut files = reader.changes().files.into_iter();
		let change = files.find(|change| change.path == path);
		change.map(Arc::unwrap_or_clone).ok_or(GitError::Gone)
	}
}

fn is_inside(name: &OsStr) -> bool {
	let mut parts = Path::new(name).components();
	parts.all(|part| matches!(part, Component::Normal(_)))
}

impl File {
	fn update(mut self, old: Option<String>, root: &Path, name: &OsStr) -> Self {
		if self.old != old {
			self.open.clear();
			self.old = old;
		}
		self.now = look(root, name);
		self.is_sure = true;
		self
	}
}

impl Reader {
	pub(super) fn new(tree: Tree, ticks: Ticks) -> Self {
		Self {
			tree,
			head: String::new(),
			base: String::new(),
			files: BTreeMap::new(),
			gone: HashMap::new(),
			new: HashMap::new(),
			ticks,
		}
	}

	pub(super) fn tree(&self) -> &Tree {
		&self.tree
	}

	pub(super) fn git(&self) -> &Git {
		&self.tree.git
	}

	pub(super) fn changes(&self) -> Changes {
		let made = self.files.values().filter_map(|file| file.made.as_ref());
		Changes {
			files: made.filter_map(|made| made.change.clone()).collect(),
		}
	}

	/// Looks at the whole copy.
	pub(super) fn read_all(&mut self) -> Result<(), GitError> {
		if !self.tree.root.is_dir() || !self.tree.own.is_dir() {
			return Err(GitError::Gone);
		}
		self.find_base()?;
		let found = different(&self.tree.git, &self.base, &[])?;
		let mut before = std::mem::take(&mut self.files);
		for (name, old) in found {
			let file = before.remove(&name).unwrap_or_default();
			let file = file.update(old, &self.tree.root, &name);
			self.files.insert(name, file);
		}
		self.make()
	}

	/// Looks at some files, and at all that is in some folders.
	pub(super) fn read_some(&mut self, names: Vec<Name>) -> Result<(), GitError> {
		let mut unknown = Vec::new();
		for name in names {
			let now = look(&self.tree.root, &name);
			match self.files.get_mut(&name) {
				Some(file) if !now.is_some_and(|now| now.is_folder()) => {
					file.now = now;
					file.is_sure = false;
					file.is_stale = true;
				}
				_ => unknown.push(name),
			}
		}
		if !unknown.is_empty() {
			let found = different(&self.tree.git, &self.base, &unknown)?;
			let mut before = BTreeMap::new();
			for folder in &unknown {
				let start = folder.as_encoded_bytes();
				let inside: Vec<_> = self
					.files
					.range::<Name, _>(folder..)
					.map(|(name, _)| name)
					.take_while(|name| name.as_encoded_bytes().starts_with(start))
					.filter(|name| Path::new(name).starts_with(folder))
					.cloned()
					.collect();
				for name in inside {
					before.extend(self.files.remove_entry(&name));
				}
			}
			for (name, old) in found {
				let file = before.remove(&name).or_else(|| self.files.remove(&name));
				let file = file.unwrap_or_default();
				let mut file = file.update(old, &self.tree.root, &name);
				file.is_stale = true;
				self.files.insert(name, file);
			}
		}
		self.make()
	}

	/// Shows some lines of the old text that are far from any change, from now on.
	pub(super) fn open(&mut self, path: &str, lines: Range<usize>) -> Result<(), GitError> {
		if let Some(file) = self.file(path) {
			file.open.push(lines);
			return self.make();
		}
		Ok(())
	}

	/// Notes which version of a file the person has read, if any.
	pub(super) fn tick(&mut self, path: &str, version: Option<u64>) {
		match version {
			Some(version) => _ = self.ticks.insert(path.to_owned(), version),
			None => _ = self.ticks.remove(path),
		}
		let made = self.file(path).and_then(|file| file.made.as_mut());
		if let Some(change) = made.and_then(|made| made.change.as_mut()) {
			let is_read = version == Some(change.version);
			if change.read != is_read {
				Arc::make_mut(change).read = is_read;
			}
		}
	}

	fn file(&mut self, path: &str) -> Option<&mut File> {
		let mut name = Name::from(path);
		if !self.files.contains_key(&name) {
			// A name that is not text was told with other letters in it.
			let mut names = self.files.keys();
			name = names.find(|name| name.to_string_lossy() == path)?.clone();
		}
		self.files.get_mut(&name)
	}

	/// The commit to count the changes from. It is the one the task started at, until the agent brings
	/// what is new in the branch it came from: that is not its work.
	fn find_base(&mut self) -> Result<(), GitError> {
		let git = &self.tree.git;
		let head = git.ask(["rev-parse", "-q", "--verify", "HEAD^{commit}"])?;
		let head = head.ok_or(GitError::Gone)?;
		if head == self.head {
			return Ok(());
		}
		let origin = &mut self.tree.origin;
		let first = || (origin.base.clone(), origin.base.clone());
		let (mut base, seen) = origin.moved.clone().unwrap_or_else(first);
		// Only when the copy moves: if it is the other branch that gets what the task did, the person
		// still wants to see it here.
		if seen != head {
			base = origin.base.clone();
			for place in ["refs/heads", "refs/remotes/origin"] {
				let Some(onto) = &origin.onto else {
					break;
				};
				let met = git.ask(["merge-base", &head, &format!("{place}/{onto}")])?;
				if let Some(met) = met
					&& met != base
					&& git.is_ancestor(&base, &met)?
				{
					base = met;
				}
			}
			origin.moved = Some((base.clone(), head.clone()));
			origin.write(&self.tree.notes)?;
		}
		self.base = base;
		self.head = head;
		Ok(())
	}

	/// Reads the files that are not as they were the last time.
	fn make(&mut self) -> Result<(), GitError> {
		let new = self.files.values().filter(|file| file.old.is_none());
		let too_many = new.count() > MOST_NEW;
		let pairs = if too_many {
			HashMap::new()
		} else {
			self.pairs()?
		};
		let moved: HashMap<_, _> = pairs
			.values()
			.map(|from| (from, self.files[from].old.clone()))
			.collect();
		let mut jobs = Vec::new();
		for (name, file) in &mut self.files {
			if moved.contains_key(name) {
				file.made = None;
				continue;
			}
			let from = pairs.get(name);
			let source = Source {
				old: from.map_or_else(|| file.old.clone(), |from| moved[from].clone()),
				from: from.cloned(),
				now: file.now,
				open: file.open.clone(),
				only_name: too_many && file.old.is_none(),
			};
			if !file.is_stale && file.made.as_ref().is_some_and(|made| made.source == source) {
				continue;
			}
			let made = file.made.take().filter(|made| {
				(&made.source.old, &made.source.from) == (&source.old, &source.from)
			});
			let (before, kept) = made.map_or((None, None), |made| (made.change, made.kept));
			jobs.push(Job {
				name: name.clone(),
				source,
				before,
				kept,
				old: None,
			});
		}
		self.fetch(&mut jobs)?;
		let start = SystemTime::now().duration_since(UNIX_EPOCH);
		let start = start.map_or(0, |time| time.as_nanos() as i128);
		let mut doubtful = Vec::new();
		for (job, done) in run(&self.tree.root, jobs) {
			let Some(file) = self.files.get_mut(&job.name) else {
				continue;
			};
			if done.is_doubtful && !file.is_sure {
				doubtful.push(job.name);
			}
			let change = done.change.map(|mut change| {
				change.read = self.ticks.get(&change.path) == Some(&change.version);
				let before = job.before.filter(|before| **before == change);
				before.unwrap_or_else(|| Arc::new(change))
			});
			file.is_stale = job.source.now.is_some_and(|now| {
				let (seconds, rest) = now.last_change();
				i128::from(seconds) * 1_000_000_000 + i128::from(rest) + SAME_TIME > start
			});
			file.made = Some(Made {
				source: job.source,
				change,
				kept: done.kept,
			});
		}
		if !doubtful.is_empty() {
			let changed = different(&self.tree.git, &self.base, &doubtful)?;
			for name in doubtful {
				if changed.contains_key(&name) {
					self.files.entry(name).or_default().is_sure = true;
				} else {
					self.files.remove(&name);
				}
			}
		}
		let moved: HashSet<_> = moved.into_keys().collect();
		self.files.retain(|name, file| {
			moved.contains(name) || file.made.as_ref().is_some_and(|made| made.change.is_some())
		});
		Ok(())
	}

	/// Which file that is gone is each of the new ones.
	fn pairs(&mut self) -> Result<HashMap<Name, Name>, GitError> {
		let (mut gone, mut new) = (Vec::new(), Vec::new());
		for (name, file) in &self.files {
			match (&file.old, file.now) {
				(Some(old), None) => gone.push((name, old)),
				(None, Some(now)) => new.push((name, now)),
				_ => {}
			}
		}
		if gone.is_empty() || new.is_empty() {
			self.gone.clear();
			self.new.clear();
			return Ok(HashMap::new());
		}
		let mut before = std::mem::take(&mut self.gone);
		let mut missing = Vec::new();
		for (_, object) in &gone {
			match before.remove_entry(*object) {
				Some((object, print)) => _ = self.gone.insert(object, print),
				None => missing.push((*object).clone()),
			}
		}
		let objects = self.tree.git.objects(&missing, LARGEST)?;
		for (name, object) in missing.into_iter().zip(objects) {
			self.gone.insert(name, Print::of(&object.into()));
		}
		let mut before = std::mem::take(&mut self.new);
		for (name, now) in &new {
			let key = ((*name).clone(), *now);
			let print = before.remove(&key).unwrap_or_else(|| {
				let content = read(&self.tree.root, name)?;
				Print::of(&content)
			});
			self.new.insert(key, print);
		}
		let gone = gone
			.into_iter()
			.filter_map(|(name, object)| Some((name, self.gone.get(object)?.as_ref()?)));
		let new = new
			.into_iter()
			.filter_map(|(name, now)| Some((name, self.new.get(&(name.clone(), now))?.as_ref()?)));
		Ok(renames(gone.collect(), new.collect()))
	}

	/// Asks git at once for what all the files were.
	fn fetch(&self, jobs: &mut [Job]) -> Result<(), GitError> {
		let (names, olds): (Vec<_>, Vec<_>) = jobs
			.iter_mut()
			.filter(|job| job.kept.is_none())
			.filter_map(|job| Some((job.source.old.clone()?, &mut job.old)))
			.unzip();
		let objects = self.tree.git.objects(&names, LARGEST)?;
		for (old, object) in olds.into_iter().zip(objects) {
			*old = Some(object.into());
		}
		Ok(())
	}

	/// All the lines of a file that did not change.
	fn same(&self, name: Name) -> Option<FileChange> {
		let mut job = Job {
			source: Source {
				old: Some(String::new()),
				from: None,
				now: look(&self.tree.root, &name),
				open: std::iter::once(0..usize::MAX).collect(),
				only_name: false,
			},
			before: None,
			kept: None,
			old: Some(read(&self.tree.root, &name)?),
			name,
		};
		work(&self.tree.root, &mut job).change
	}
}

/// Does all the jobs, many at once.
fn run(root: &Path, jobs: Vec<Job>) -> Vec<(Job, Done)> {
	let threads = thread::available_parallelism().map_or(1, usize::from);
	let threads = threads.min(MOST_THREADS).min(jobs.len());
	let jobs = Mutex::new(jobs.into_iter());
	let next = || jobs.lock().unwrap_or_else(PoisonError::into_inner).next();
	let some = || -> Vec<_> {
		std::iter::from_fn(next)
			.map(|mut job| {
				let done = work(root, &mut job);
				(job, done)
			})
			.collect()
	};
	if threads < 2 {
		return some();
	}
	thread::scope(|scope| {
		let threads: Vec<_> = (0..threads).map(|_| scope.spawn(some)).collect();
		let done = threads.into_iter().map(|thread| thread.join());
		done.flat_map(|done| done.unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
			.collect()
	})
}

fn work(root: &Path, job: &mut Job) -> Done {
	let source = &job.source;
	let mut change = nothing_of(&job.name);
	if source.only_name {
		change.unshown = Some(Unshown::TooMany);
		return Done {
			change: Some(change),
			..Done::default()
		};
	}
	let now = source.now.and_then(|_| read(root, &job.name));
	describe(job, change, now)
}

/// What changed between two versions of a file that are objects of git. It is not read from a folder,
/// where it could be another thing a moment later.
pub(super) fn between(name: Name, old: Option<Content>, now: Option<Content>) -> FileChange {
	let mut job = Job {
		source: Source {
			old: old.as_ref().map(|_| String::new()),
			from: None,
			now: None,
			open: Vec::new(),
			only_name: false,
		},
		before: None,
		kept: None,
		old,
		name,
	};
	let change = nothing_of(&job.name);
	let told = describe(&mut job, change.clone(), now).change;
	told.unwrap_or(change)
}

fn nothing_of(name: &OsStr) -> FileChange {
	FileChange {
		path: name.to_string_lossy().into_owned(),
		added: 0,
		removed: 0,
		read: false,
		rows: Vec::new(),
		fate: Fate::Added,
		unshown: None,
		version: 0,
	}
}

fn describe(job: &mut Job, mut change: FileChange, now: Option<Content>) -> Done {
	let source = &job.source;
	change.fate = match (&source.from, &source.old, &now) {
		(_, None, None) => return Done::default(),
		(Some(from), _, Some(_)) => Fate::Renamed {
			from: from.to_string_lossy().into_owned(),
		},
		(_, None, _) => Fate::Added,
		(_, _, None) => Fate::Removed,
		_ => Fate::Modified,
	};
	change.version = version(now.as_ref(), source.now);

	let (kept, old) = (job.kept.take(), job.old.take());
	let unshown = [&now, &old]
		.into_iter()
		.flatten()
		.find_map(Content::unshown);
	if unshown.is_some() {
		let is_same = match (&old, &now) {
			(Some(Content::Binary(old)), Some(Content::Binary(now))) => old == now,
			(Some(Content::Other(old)), Some(Content::Other(now))) => old == now,
			_ => false,
		};
		change.unshown = unshown;
		return Done {
			is_doubtful: is_same && change.fate == Fate::Modified,
			change: Some(change),
			kept: None,
		};
	}
	let text = |content| match content {
		Some(Content::Text(text)) => text,
		_ => String::new(),
	};
	let (old, earlier) = match kept {
		Some(kept) => (kept.old, Some(kept.new)),
		None => {
			let name = source.from.as_ref().unwrap_or(&job.name);
			(side(&name.to_string_lossy(), text(old), None), None)
		}
	};
	let like = earlier.as_ref().unwrap_or(&old);
	let new = side(&change.path, text(now), Some(like));
	let comparison = compare(&old, &new, &source.open);
	change.rows = comparison.rows;
	change.added = comparison.added;
	change.removed = comparison.removed;
	let is_large = old.text.text.len().max(new.text.text.len()) >= WORTH_KEEPING;
	Done {
		is_doubtful: change.added + change.removed == 0 && change.fate == Fate::Modified,
		change: Some(change),
		kept: is_large.then_some(Kept { old, new }),
	}
}

/// A text with its colours, which come sooner from those of one that is much like it.
fn side(path: &str, text: String, like: Option<&Side>) -> Side {
	let like = like
		.filter(|like| text.len().min(like.text.text.len()) >= WORTH_KEEPING)
		.and_then(|like| Some((like.syntax.as_ref()?, &*like.text.text)));
	Side {
		syntax: Syntax::of_file(path, &text, like),
		text: Text::new(text),
	}
}

/// It is saved with what the person has read, so it has to be the same another day. It fits in a
/// number with sign, which is what a database has.
fn version(content: Option<&Content>, stamp: Option<Stamp>) -> u64 {
	let hash = match (content, stamp) {
		(Some(Content::Text(text)), _) => Sha256::digest(text),
		(Some(Content::Binary(bytes)), _) => Sha256::digest(bytes),
		(Some(Content::Other(_)), Some(stamp)) => {
			let (seconds, rest) = stamp.modified;
			Sha256::digest(format!("{} {seconds} {rest}", stamp.size))
		}
		_ => return 0,
	};
	let mut first = [0; 8];
	first.copy_from_slice(&hash[..8]);
	u64::from_be_bytes(first) >> 1
}
