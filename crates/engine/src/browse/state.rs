//! What is asked about the code of each place, and the turn of each answer.

use std::{collections::HashMap, mem, sync::Arc, thread};

use super::{
	CodeCommand, CodeFile, CodeFiles, CodeOf, CodeUpdate, CommitList, Signed,
	commits::{Authors, Worker, signed, written},
	files,
	kept::Kept,
	place::{Place, Source},
};
use crate::{
	Update,
	engine::{Back, State},
	project::{Cursor, Error, History, history},
};

/// How many commits are told at a time.
const PAGE: usize = 60;

/// The code that someone is looking at.
#[derive(Default)]
pub(crate) struct Browsing {
	open: HashMap<CodeOf, Open>,
	/// How many times something was opened: an answer for a time before is for nobody.
	times: u64,
}

struct Open {
	time: u64,
	source: Source,
	workers: Vec<Worker>,
	/// What was known of the commits of the tasks of the project when this was opened.
	kept: Vec<Kept>,
	/// None until it is found. All but finding it waits for it.
	place: Option<Arc<Place>>,
	authors: Option<Arc<Authors>>,
	files: Option<Arc<CodeFiles>>,
	/// The last one that was told.
	file: Option<Arc<CodeFile>>,
	list: Option<Arc<CommitList>>,
	next: Option<Cursor>,
	/// The next page was on its way when the list had to be read again: it comes with it.
	owes_page: bool,
	lanes: HashMap<Kind, Lane>,
}

/// Each kind of thing is read apart from the others, one at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Kind {
	Files,
	File,
	Blame,
	History,
	Commit,
	CommitFile,
}

#[derive(Default)]
struct Lane {
	running: Option<CodeCommand>,
	/// What was asked last. Those asked between it and the one running are forgotten.
	waiting: Option<CodeCommand>,
	/// The one running has said all it had to say: what is asked from then on comes after it.
	told: bool,
}

impl Kind {
	const ALL: [Self; 6] = [
		Self::Files,
		Self::File,
		Self::Blame,
		Self::History,
		Self::Commit,
		Self::CommitFile,
	];

	fn of(command: &CodeCommand) -> Option<Self> {
		Some(match command {
			CodeCommand::Open { .. } => Self::Files,
			CodeCommand::File { .. } => Self::File,
			CodeCommand::Blame { .. } => Self::Blame,
			CodeCommand::History | CodeCommand::MoreHistory => Self::History,
			CodeCommand::Commit { .. } => Self::Commit,
			CodeCommand::CommitFile { .. } => Self::CommitFile,
			CodeCommand::Close => return None,
		})
	}
}

/// Takes to the engine's thread what was found for one request.
#[derive(Clone)]
struct Teller {
	back: Back,
	of: CodeOf,
	time: u64,
	kind: Kind,
}

impl Teller {
	/// Tells what `change` makes of it, unless it is not what the person wants to see any more.
	fn tell(&self, change: impl FnOnce(&mut Open) -> Option<CodeUpdate> + Send + 'static) {
		let Self { of, time, kind, .. } = *self;
		self.back.apply(move |state| {
			let Some(open) = state.browsing.open.get_mut(&of) else {
				return;
			};
			let lane = open.lanes.entry(kind).or_default();
			let is_old = lane.waiting.is_some() && lane.waiting != lane.running;
			if open.time == time
				&& !is_old
				&& let Some(update) = change(open)
			{
				state.tell(Update::Code(of, update));
			}
		});
	}
}

/// The turn ends with this, also if the work fails in the middle.
struct Turn(Teller);

impl Drop for Turn {
	fn drop(&mut self) {
		let Teller { of, time, kind, .. } = self.0;
		self.0.back.apply(move |state| {
			if let Some(open) = state.browsing.open.get_mut(&of)
				&& open.time == time
			{
				open.lanes.entry(kind).or_default().running = None;
				state.take_turn(of, kind);
			}
		});
	}
}

impl State {
	pub(crate) fn browse(&mut self, of: CodeOf, command: CodeCommand) {
		#[cfg(feature = "sample")]
		if let Some(code) = self.data.code.get(&of) {
			if let Some(update) = code.answer(&command) {
				self.tell(Update::Code(of, update));
			}
			return;
		}
		let Some(kind) = Kind::of(&command) else {
			self.browsing.open.remove(&of);
			return;
		};
		if kind == Kind::Files {
			self.open_code(of);
		}
		let Some(open) = self.browsing.open.get_mut(&of) else {
			return;
		};
		let lane = open.lanes.entry(kind).or_default();
		let is_busy = (lane.running.is_some() && !lane.told) || lane.waiting.is_some();
		// What comes after the last one told is not known while others are on their way.
		if command == CodeCommand::MoreHistory && (is_busy || open.next.is_none()) {
			return;
		}
		let pending = lane
			.waiting
			.as_ref()
			.or(lane.running.as_ref().filter(|_| !lane.told));
		if command == CodeCommand::History && pending == Some(&CodeCommand::MoreHistory) {
			open.owes_page = true;
		}
		lane.waiting = Some(command);
		self.take_turn(of, kind);
	}

	/// Starts again with a place, keeping what was told of it and what is still to be answered.
	fn open_code(&mut self, of: CodeOf) {
		let Some((source, workers, kept)) = self.source(of) else {
			self.browsing.open.remove(&of);
			self.tell(Update::Code(of, CodeUpdate::Files(Err(Error::NotFound))));
			return;
		};
		self.browsing.times += 1;
		let time = self.browsing.times;
		let before = self.browsing.open.remove(&of);
		let mut open = Open {
			time,
			source,
			workers,
			kept,
			place: None,
			authors: None,
			files: None,
			file: None,
			list: None,
			next: None,
			owes_page: false,
			lanes: HashMap::new(),
		};
		if let Some(before) = before {
			open.files = before.files;
			open.file = before.file;
			open.list = before.list;
			open.next = before.next;
			open.owes_page = before.owes_page;
			for (kind, lane) in before.lanes {
				let running = lane.running.filter(|_| !lane.told);
				let mut waiting = lane.waiting.or(running);
				if waiting == Some(CodeCommand::MoreHistory) {
					waiting = Some(CodeCommand::History);
					open.owes_page = true;
				}
				let lane = Lane {
					waiting,
					..Lane::default()
				};
				open.lanes.insert(kind, lane);
			}
		}
		self.browsing.open.insert(of, open);
	}

	fn source(&self, of: CodeOf) -> Option<(Source, Vec<Worker>, Vec<Kept>)> {
		let projects = &self.data.world.projects;
		let (project, branch) = match of {
			CodeOf::Project(id) => (projects.iter().find(|project| project.id == id)?, None),
			CodeOf::Task(id) => projects.iter().find_map(|project| {
				let task = project.tasks.iter().find(|task| task.id == id)?;
				Some((project, task.branch.clone()))
			})?,
		};
		let workers = project.tasks.iter().filter_map(|task| {
			Some(Worker {
				task: task.id,
				title: task.title.clone(),
				agent: task.agent,
				branch: task.branch.clone()?,
				base: self.copy_of(task.id).ok().flatten().map(|copy| copy.base),
			})
		});
		let folder = project.path.clone();
		let kept = self
			.store
			.as_ref()
			.map(|store| store.kept_commits(project.id));
		// History is worth seeing even if what was kept can't be read.
		let kept = kept.and_then(Result::ok).unwrap_or_default();
		Some((Source { folder, branch }, workers.collect(), kept))
	}

	/// Starts what waits in a lane, if it can already.
	fn take_turn(&mut self, of: CodeOf, kind: Kind) {
		let back = self.back();
		let Some(open) = self.browsing.open.get_mut(&of) else {
			return;
		};
		let lane = open.lanes.entry(kind).or_default();
		if lane.running.is_some() || (kind != Kind::Files && open.place.is_none()) {
			return;
		}
		let Some(command) = lane.waiting.take() else {
			return;
		};
		lane.running = Some(command.clone());
		lane.told = false;
		let teller = Teller {
			back,
			of,
			time: open.time,
			kind,
		};
		let work = open.work(command, teller.clone());
		thread::Builder::new()
			.name("browse".into())
			.spawn(move || {
				let _turn = Turn(teller);
				work();
			})
			.expect("the system can start a thread");
	}
}

type Job = Box<dyn FnOnce() + Send>;

impl Open {
	fn work(&self, command: CodeCommand, teller: Teller) -> Job {
		let Some(place) = self.place.clone() else {
			let source = self.source.clone();
			return Box::new(move || match command {
				CodeCommand::Open { branch } => find_files(&source, branch.as_deref(), &teller),
				_ => unreachable!("the rest waits for the place"),
			});
		};
		match command {
			CodeCommand::Open { .. } | CodeCommand::Close => Box::new(|| {}),
			CodeCommand::File { path } => {
				let is_known = self.file.as_ref().is_some_and(|file| file.path == path);
				Box::new(move || {
					let file = files::read(&place, &path, |plain| {
						// What is seen already has its colours, and losing them would blink.
						if !is_known {
							teller.tell(|open| Some(open.keep_file(plain)));
						}
					});
					teller.tell(|open| Some(open.keep_file(file)));
				})
			}
			CodeCommand::Blame { path } => {
				let authors = self.authors(&place, &teller);
				Box::new(move || {
					let blame = written(&place, &path, &authors()).map(Arc::new);
					teller.tell(|_| Some(CodeUpdate::Blame { path, blame }));
				})
			}
			CodeCommand::History => {
				let authors = self.authors(&place, &teller);
				let shown = self.list.as_ref().map_or(0, |list| list.commits.len());
				let owed = if self.owes_page { PAGE } else { 0 };
				let most = (shown + owed).max(PAGE);
				Box::new(move || read_history(&place, None, most, authors, &teller))
			}
			CodeCommand::MoreHistory => {
				let authors = self.authors(&place, &teller);
				let after = self.next.clone();
				Box::new(move || read_history(&place, after.as_ref(), PAGE, authors, &teller))
			}
			CodeCommand::Commit { commit } => {
				let authors = self.authors(&place, &teller);
				let known = self.known(&commit);
				Box::new(move || {
					let found = known.map_or_else(
						|| {
							let found = one_commit(&place, &commit)?;
							Ok(Arc::new(signed(&found, &authors())))
						},
						Ok,
					);
					teller.tell(|_| Some(CodeUpdate::Commit { commit, found }));
				})
			}
			CodeCommand::CommitFile { commit, path } => {
				let known = self.known(&commit).map(|signed| signed.commit.clone());
				Box::new(move || {
					let found = known.map_or_else(|| one_commit(&place, &commit), Ok);
					let told = |file: CodeFile| {
						let (commit, file) = (commit.clone(), Arc::new(file));
						teller.tell(|_| Some(CodeUpdate::CommitFile { commit, file }));
					};
					told(match found {
						Ok(found) => files::of_commit(&place, &found, &path, told),
						Err(error) => CodeFile::failed(&path, error),
					});
				})
			}
		}
	}

	fn known(&self, commit: &str) -> Option<Arc<Signed>> {
		let commits = &self.list.as_ref()?.commits;
		commits
			.iter()
			.find(|signed| signed.commit.id == commit)
			.cloned()
	}

	/// The same picture again when nothing changed, so that nobody has to look at it twice.
	fn keep_file(&mut self, file: CodeFile) -> CodeUpdate {
		let known = self.file.take().filter(|known| **known == file);
		let file = known.unwrap_or_else(|| Arc::new(file));
		self.file = Some(file.clone());
		CodeUpdate::File(file)
	}

	fn keep_files(&mut self, files: CodeFiles) -> CodeUpdate {
		let known = self.files.take().filter(|known| **known == files);
		let files = known.unwrap_or_else(|| Arc::new(files));
		self.files = Some(files.clone());
		CodeUpdate::Files(Ok(files))
	}

	/// Who can have made the commits here, found the first time it is needed.
	fn authors(
		&self,
		place: &Arc<Place>,
		teller: &Teller,
	) -> impl FnOnce() -> Arc<Authors> + Send + use<> {
		let (known, place) = (self.authors.clone(), place.clone());
		let (workers, teller) = (self.workers.clone(), teller.clone());
		let kept_before = self.kept.clone();
		move || {
			known.unwrap_or_else(|| {
				let (authors, new) = Authors::find(&place, workers, kept_before);
				if !new.is_empty() {
					teller.back.apply(move |state| {
						if let Some(store) = &state.store
							&& let Err(error) = store.keep_commits(new.iter())
						{
							state.tell(Update::Failed(error.into()));
						}
					});
				}
				let found = Arc::new(authors);
				let kept = found.clone();
				teller.tell(|open| {
					open.authors = Some(kept);
					None
				});
				found
			})
		}
	}
}

fn find_files(source: &Source, branch: Option<&str>, teller: &Teller) {
	let found = Place::find(source, branch).and_then(|place| {
		let place = Arc::new(place);
		let kept = place.clone();
		let of = teller.of;
		let time = teller.time;
		teller.back.apply(move |state| {
			if let Some(open) = state.browsing.open.get_mut(&of)
				&& open.time == time
			{
				open.place = Some(kept);
				for kind in Kind::ALL {
					state.take_turn(of, kind);
				}
			}
		});
		let (files, new) = files::list(&place)?;
		let plain = files.clone();
		teller.tell(|open| {
			// What is seen already has its marks, and losing them would blink.
			let known = open.files.as_ref();
			let is_known = known.is_some_and(|known| known.branch == plain.branch);
			(!is_known).then(|| open.keep_files(plain))
		});
		// The files are worth seeing even if git cannot say which of them changed.
		let marks = files::marks(&place, new).unwrap_or_default();
		Ok(CodeFiles { marks, ..files })
	});
	teller.tell(|open| {
		Some(match found {
			Ok(files) => open.keep_files(files),
			Err(error) => CodeUpdate::Files(Err(error)),
		})
	});
}

fn one_commit(place: &Place, commit: &str) -> Result<Arc<crate::project::Commit>, Error> {
	let what = History {
		revision: Some(commit),
		path: None,
	};
	let page = history(&place.folder, what, None, 1)?;
	page.commits.into_iter().next().ok_or(Error::NotFound)
}

fn read_history(
	place: &Place,
	after: Option<&Cursor>,
	most: usize,
	authors: impl FnOnce() -> Arc<Authors>,
	teller: &Teller,
) {
	let is_more = after.is_some();
	let page = match &place.tip {
		Some(tip) => {
			let what = History {
				revision: Some(tip),
				path: None,
			};
			history(&place.folder, what, after, most)
		}
		None if place.top.is_none() => Err(Error::NotARepository),
		None => Ok(Default::default()),
	};
	let found = page.map(|page| {
		let authors = authors();
		let commits = page.commits.iter();
		let commits = commits.map(|commit| Arc::new(signed(commit, &authors)));
		(commits.collect::<Vec<_>>(), page.next)
	});
	let branch = place.branch.clone();
	teller.tell(move |open| {
		open.lanes.entry(Kind::History).or_default().told = true;
		open.owes_page = false;
		let (new, next) = match found {
			Ok(found) => found,
			Err(error) => return Some(CodeUpdate::History(Err(error))),
		};
		let mut list = CommitList {
			branch,
			commits: Vec::new(),
			more: next.is_some(),
		};
		if is_more && let Some(before) = &open.list {
			list.commits.clone_from(&before.commits);
		}
		list.commits.extend(new);
		open.next = next;
		let known = mem::take(&mut open.list).filter(|known| **known == list);
		let list = known.unwrap_or_else(|| Arc::new(list));
		open.list = Some(list.clone());
		Some(CodeUpdate::History(Ok(list)))
	});
}
