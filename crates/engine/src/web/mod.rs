//! The web of a task: the server of its project as the task leaves it, and the browser that shows it.
//!
//! The server runs behind the wall of the task, and the browser goes out only through that wall. The
//! window takes the [`Page`] from [`Web::page`] and speaks to it without the engine's thread.

mod ground;
mod run;
mod serve;
#[cfg(test)]
mod tests;

use std::{
	collections::HashMap,
	fs, io,
	path::{Path, PathBuf},
	sync::{
		Arc,
		mpsc::{self, Sender},
	},
	thread::{self, JoinHandle},
};

use serde::{Deserialize, Serialize};

use crate::{
	Halt, Part, ProjectId, StoreError, TaskId, Update, Written,
	browser::{self, Hands, OpenError, Options, Page, Pointed, Viewport},
	engine::State,
	reach::{Dropped, keep},
};

use ground::Ground;
pub use run::Run;
use serve::{Job, Note};

/// What there is of the web of a task.
#[derive(Clone, Debug, Default)]
pub struct Web {
	/// What can start it. The first is what was chosen for the project, or the best guess.
	pub runs: Vec<Run>,
	pub stage: WebStage,
	/// What the browser shows, while the server is on.
	pub page: Option<Arc<Page>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum WebStage {
	#[default]
	Off,
	Starting {
		/// What runs now: the server, or what installs what it needs.
		run: Run,
		/// The last line it said.
		said: String,
	},
	On(Served),
	Failed(WebTrouble),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Served {
	/// For the browser of the task: `http://localhost:5173`.
	pub address: String,
	/// For a browser of the person, which doesn't go through the wall.
	pub outside: Option<String>,
	/// Where its code is.
	pub folder: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum WebTrouble {
	/// The place where the task works is not there.
	Ground(Halt),
	/// There is none of those that can show it in this computer.
	NoBrowser,
	Browser(OpenError),
	/// Nothing was chosen, and nothing of the project says how it starts.
	NothingToRun,
	NoProgram(String),
	Start(#[serde(with = "crate::link::kind")] io::ErrorKind),
	/// The server, or what installs what it needs, ended. These are its last lines.
	Ended {
		said: Vec<String>,
	},
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum WebCommand {
	/// Look for what can start the web of the task, and tell it.
	Look,
	/// Turn it on, or start it again. What is given is remembered for the project.
	Start {
		run: Option<Run>,
		/// Of the screen where it is going to be seen.
		scale: f32,
		view: Viewport,
	},
	Stop,
	/// Say something in the conversation about what was pointed at in the page of `address`.
	Say {
		pointed: Arc<Pointed>,
		address: String,
		text: String,
	},
}

/// The webs of the tasks that were looked at.
#[derive(Default)]
pub(crate) struct Webs {
	/// The folder of Astreo. Without it nothing starts.
	data: Option<PathBuf>,
	of: HashMap<TaskId, Place>,
	turns: u64,
	/// Of the tasks that are no longer there, and goes before the engine does.
	ending: Vec<JoinHandle<()>>,
}

#[derive(Default)]
struct Place {
	web: Web,
	/// Which start this is: what an older one tells is for nobody.
	turn: u64,
	running: Option<Running>,
	/// The last that was told to stop, which has the folder of the browser until it ends.
	before: Option<JoinHandle<()>>,
}

impl Place {
	fn stop(&mut self) {
		if let Some(running) = self.running.take() {
			self.before = Some(running.stop());
		}
	}
}

struct Running {
	tell: Sender<Note>,
	thread: JoinHandle<()>,
}

impl Running {
	fn stop(self) -> JoinHandle<()> {
		// If it isn't heard, it has already ended.
		let _ = self.tell.send(Note::Stop);
		self.thread
	}
}

impl Webs {
	pub(crate) fn new(data: &Path) -> Self {
		Self {
			data: Some(data.to_owned()),
			..Self::default()
		}
	}

	pub(crate) fn are_on(&self) -> bool {
		let on =
			|place: &Place| matches!(place.web.stage, WebStage::Starting { .. } | WebStage::On(_));
		self.of.values().any(on)
	}
}

impl State {
	pub(crate) fn web_command(&mut self, task: TaskId, command: WebCommand) {
		if self.data.world.task(task).is_none() {
			return;
		}
		#[cfg(feature = "sample")]
		if let Some(web) = self.data.webs.get(&task) {
			let web = Arc::new(web.clone());
			return self.tell(Update::Web(task, web));
		}
		match command {
			WebCommand::Look => self.look_for_runs(task),
			WebCommand::Start { run, scale, view } => self.start_web(task, run, scale, view),
			WebCommand::Stop => self.leave_web(task),
			WebCommand::Say {
				pointed,
				address,
				text,
			} => self.say_pointed(task, pointed, address, text),
		}
	}

	fn project_of(&self, task: TaskId) -> Option<ProjectId> {
		self.data.world.task(task).map(|task| task.project)
	}

	/// What the files of the project say, before the task has a place of its own.
	fn look_for_runs(&mut self, task: TaskId) {
		self.tell_web(task);
		let Some(project) = self.project_of(task) else {
			return;
		};
		let Some(folder) = self
			.data
			.world
			.project(project)
			.map(|known| known.path.clone())
		else {
			return;
		};
		self.work(
			"web",
			move || run::find(&folder),
			move |state, runs| {
				state.set_runs(task, runs);
				state.tell_web(task);
			},
		);
	}

	fn set_runs(&mut self, task: TaskId, mut runs: Vec<Run>) {
		if let Some(chosen) = self
			.project_of(task)
			.and_then(|project| self.chosen(project))
		{
			runs.retain(|run| *run != chosen);
			runs.insert(0, chosen);
		}
		self.webs.of.entry(task).or_default().web.runs = runs;
	}

	/// What the person chose for the project another day.
	fn chosen(&self, project: ProjectId) -> Option<Run> {
		let db = self.store.as_ref()?.db();
		let chosen = db.query_row(
			"SELECT run FROM webs WHERE project = ?1",
			[project.0],
			|row| row.get::<_, String>(0),
		);
		serde_json::from_str(&chosen.ok()?).ok()
	}

	fn choose(&self, project: ProjectId, run: &Run) {
		let Some(store) = &self.store else {
			return;
		};
		let run = serde_json::to_string(run).expect("plain data");
		let written = store.db().execute(
			"INSERT OR REPLACE INTO webs (project, run) VALUES (?1, ?2)",
			rusqlite::params![project.0, run],
		);
		if let Err(error) = written {
			self.tell(Update::Failed(StoreError::from(error).into()));
		}
	}

	fn start_web(&mut self, task: TaskId, run: Option<Run>, scale: f32, view: Viewport) {
		let Some(data) = self.webs.data.clone() else {
			return;
		};
		if let (Some(run), Some(project)) = (&run, self.project_of(task)) {
			self.choose(project, run);
		}
		let Some(browser) = browser::installed().into_iter().next() else {
			return self.fail_web(task, WebTrouble::NoBrowser);
		};
		self.webs.turns += 1;
		let turn = self.webs.turns;
		let place = self.webs.of.entry(task).or_default();
		place.turn = turn;
		place.web.page = None;
		place.web.stage = WebStage::Starting {
			run: run
				.clone()
				.or_else(|| place.web.runs.first().cloned())
				.unwrap_or_default(),
			said: String::new(),
		};
		place.stop();
		self.tell_web(task);
		// What its files say can have changed since it was looked at, and now there is a copy.
		self.ground(task, move |state, ground| {
			let runs = ground.as_ref().map(|ground| run::find(&ground.folder));
			if let Ok(runs) = runs {
				state.set_runs(task, runs);
			}
			let current = state
				.webs
				.of
				.get(&task)
				.map(|place| (place.turn, place.web.runs.first()));
			let Some((_, first)) = current.filter(|(now, _)| *now == turn) else {
				return;
			};
			let run = run.or_else(|| first.cloned());
			let trouble = match (ground, run) {
				(Ok(ground), Some(run)) => {
					let browser = Options {
						program: browser.program,
						profile: data.join("browsers").join(task.0.to_string()),
						way_out: match ground.wall.way_out() {
							Ok(way_out) => way_out,
							Err(error) => {
								let error = Halt::Wall(error.into());
								return state.fail_web(task, WebTrouble::Ground(error));
							}
						},
						scale,
						view,
						hands: Hands::Person,
					};
					return state.run_web(task, turn, ground, run, browser);
				}
				(Err(error), _) => WebTrouble::Ground(error),
				(_, None) => WebTrouble::NothingToRun,
			};
			state.fail_web(task, trouble);
		});
	}

	fn run_web(&mut self, task: TaskId, turn: u64, ground: Ground, run: Run, browser: Options) {
		let (tell, notes) = mpsc::channel();
		let before = self.webs.of.entry(task).or_default().before.take();
		let job = Job {
			ground,
			run,
			browser,
			notes,
			tell: tell.clone(),
			before,
		};
		let back = self.back();
		let show = move |stage, browser: Option<&browser::Browser>| {
			let page = browser.map(|browser| browser.page().clone());
			back.apply(move |state| {
				let place = state.webs.of.get_mut(&task);
				if let Some(place) = place.filter(|place| place.turn == turn) {
					place.web.page = page.filter(|_| matches!(stage, WebStage::On(_)));
					place.web.stage = stage;
					state.tell_web(task);
				}
			})
		};
		let thread = thread::Builder::new()
			.name("web".into())
			.spawn(move || serve::serve(job, show))
			.expect("the system can start a thread");
		let place = self.webs.of.entry(task).or_default();
		place.running = Some(Running { tell, thread });
	}

	fn fail_web(&mut self, task: TaskId, trouble: WebTrouble) {
		self.webs.of.entry(task).or_default().web.stage = WebStage::Failed(trouble);
		self.tell_web(task);
	}

	pub(crate) fn tell_webs(&self) {
		for (task, place) in &self.webs.of {
			self.tell(Update::Web(*task, Arc::new(place.web.clone())));
		}
	}

	fn tell_web(&mut self, task: TaskId) {
		let web = self.webs.of.entry(task).or_default().web.clone();
		self.tell(Update::Web(task, Arc::new(web)));
	}

	/// Turns off the web of a task. It has to be before its wall falls.
	pub(crate) fn leave_web(&mut self, task: TaskId) {
		let Some(place) = self.webs.of.get_mut(&task) else {
			return;
		};
		place.turn = 0;
		place.web.stage = WebStage::Off;
		place.web.page = None;
		place.stop();
		self.tell_web(task);
	}

	/// What the pages of a task saved goes with it.
	pub(crate) fn forget_web(&mut self, task: TaskId) {
		self.leave_web(task);
		let last = self.webs.of.remove(&task).and_then(|place| place.before);
		let Some(data) = &self.webs.data else {
			return;
		};
		let folder = data.join("browsers").join(task.0.to_string());
		self.webs.ending.retain(|thread| !thread.is_finished());
		self.webs.ending.push(thread::spawn(move || {
			if let Some(last) = last {
				let _ = last.join();
			}
			// It is not there when the web was never on.
			let _ = fs::remove_dir_all(folder);
		}));
	}

	/// Waits until no server nor browser of any task runs.
	pub(crate) fn leave_webs(&mut self) {
		let places = self.webs.of.drain();
		let stopped: Vec<_> = places
			.filter_map(|(_, mut place)| {
				place.stop();
				place.before
			})
			.collect();
		for thread in self.webs.ending.drain(..).chain(stopped) {
			// One that failed has ended too.
			let _ = thread.join();
		}
	}

	/// What the browser of a task shows, while it is on.
	pub(crate) fn page_of(&self, task: TaskId) -> Option<Arc<Page>> {
		self.webs.of.get(&task)?.web.page.clone()
	}

	fn say_pointed(&mut self, task: TaskId, pointed: Arc<Pointed>, address: String, text: String) {
		let copies = self.copies();
		self.work(
			"web",
			move || about(&pointed, &address, &text, &copies),
			move |state, text| state.say(task, text),
		);
	}
}

/// What the person said of something of a page, with what it is and its picture.
fn about(pointed: &Pointed, address: &str, text: &str, copies: &Path) -> Written {
	let told = pointed.for_agent(address);
	let mut parts = vec![Part::Text(format!("{text}\n\n{told}"))];
	let picture = pointed.picture.as_deref().map(|bytes| Dropped::Picture {
		name: "pointed.png".into(),
		bytes: bytes.into(),
	});
	// Without its picture it still says what it is.
	if let Some(Ok(picture)) = picture.map(|picture| keep(&picture, None, copies)) {
		parts.push(Part::Text("\nPicture: ".into()));
		parts.push(Part::Brought(picture));
	}
	Written::new(parts)
}
