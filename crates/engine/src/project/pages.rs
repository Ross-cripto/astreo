//! Keeps the pages of the projects as they were last read, and reads them again behind.

use std::{
	collections::{HashMap, HashSet},
	path::{Path, PathBuf},
	sync::Arc,
	time::{Duration, Instant, SystemTime},
};

use super::{
	Closing, Lines, Model, Period, Summary, TasksPage, Use, day_of, line_changes,
	lines::{Fate, checked_out, fate_of, lines_since},
	summarize,
};
use crate::{
	Agent, Need, ProjectId, StoreError, Task, TaskId, TaskState, Update, agent,
	clients::Viewer,
	engine::State,
	forge::{self, GitHub, PullRequest},
	usage::Spender,
};

/// How often a pull request no one is looking at is asked about.
const SELDOM: Duration = Duration::from_secs(15 * 60);
const MINUTE: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Page {
	Summary(ProjectId, Period),
	Tasks(ProjectId),
}

/// What is being read. What was read is in [`Data`](crate::Data).
#[derive(Default)]
pub(crate) struct Pages {
	/// The one the person opened last in each window, which is read again when something of it changes.
	open: HashMap<Viewer, Page>,
	/// Asked for, to start as soon as what this message changed is saved.
	wanted: HashSet<Page>,
	/// Only one of each at a time: who asks meanwhile gets another one after it.
	reading: HashSet<Page>,
	/// When each pull request was asked about, and how long to leave it alone.
	looks: HashMap<TaskId, (Instant, Duration)>,
	/// None until someone asks: looking for the program reads the disk.
	github: Option<GitHub>,
}

impl Pages {
	pub(crate) fn leave(&mut self, viewer: Viewer) {
		self.open.remove(&viewer);
	}
}

#[cfg(test)]
impl Pages {
	pub(crate) fn use_github(&mut self, github: GitHub) {
		self.github = Some(github);
	}
}

/// What came of asking about a pull request. None when the branch has none.
type Look = Result<Option<PullRequest>, forge::Error>;

impl State {
	pub(crate) fn open_summary(&mut self, project: ProjectId, period: Period) {
		if let Some(kept) = self.data.summaries.get(&(project, period)) {
			self.tell(Update::Summary(project, kept.clone()));
		}
		// The bar of every page of a project says what the tasks are waiting for.
		self.tell_tasks_page(project);
		self.open_page(Page::Summary(project, period));
	}

	pub(crate) fn open_tasks(&mut self, project: ProjectId) {
		self.tell_tasks_page(project);
		self.open_page(Page::Tasks(project));
	}

	fn open_page(&mut self, page: Page) {
		self.pages.open.insert(self.clients.asker(), page);
		self.pages.wanted.insert(page);
	}

	/// Something the page being looked at shows may have changed.
	pub(crate) fn refresh_page(&mut self) {
		self.pages.wanted.extend(self.pages.open.values());
	}

	/// Starts what is wanted and is not being read already. The engine calls it after each message,
	/// once what it changed is saved.
	pub(crate) fn read_wanted_pages(&mut self) {
		let ready: Vec<Page> = self
			.pages
			.wanted
			.difference(&self.pages.reading)
			.copied()
			.collect();
		for page in ready {
			self.pages.wanted.remove(&page);
			let started = match page {
				Page::Summary(project, period) => self.read_summary(project, period),
				Page::Tasks(project) => self.read_tasks(project),
			};
			match started {
				Ok(true) => _ = self.pages.reading.insert(page),
				Ok(false) => {}
				Err(error) => self.tell(Update::Failed(error.into())),
			}
		}
	}

	/// False when there is nothing to read from.
	fn read_summary(&self, project: ProjectId, period: Period) -> Result<bool, StoreError> {
		let (Some(store), Some(known)) = (&self.store, self.data.world.project(project)) else {
			return Ok(false);
		};
		let uses = store.uses(project)?;
		let folder = known.path.clone();
		self.work_or(
			"summary of a project",
			move || {
				let today = day_of(SystemTime::now());
				let (commits, no_lines) = match line_changes(&folder, None, period.since(today)) {
					Ok(commits) => (commits, None),
					Err(error) => (Vec::new(), Some(error)),
				};
				Summary {
					no_lines,
					..summarize(&uses, &commits, period, today)
				}
			},
			move |state, summary| {
				state.pages.reading.remove(&Page::Summary(project, period));
				let kept = state.data.summaries.get(&(project, period));
				if kept.is_none_or(|kept| **kept != summary) {
					let summary = Arc::new(summary);
					state
						.data
						.summaries
						.insert((project, period), summary.clone());
					state.tell(Update::Summary(project, summary));
				}
			},
			move |state| {
				state.pages.reading.remove(&Page::Summary(project, period));
			},
		);
		Ok(true)
	}

	/// First what is in this computer, and then what GitHub says, which takes longer and may not come.
	fn read_tasks(&self, project: ProjectId) -> Result<bool, StoreError> {
		let (Some(store), Some(known)) = (&self.store, self.data.world.project(project)) else {
			return Ok(false);
		};
		let closed = store.closed_tasks(project)?;
		let has_begun = !(known.tasks.is_empty() && closed.is_empty());
		let first_steps = store.first_steps(project, has_begun)?;
		let mut models = store.last_models()?;
		if models.is_empty()
			&& let Some(kept) = self.data.tasks_pages.get(&project)
		{
			models.clone_from(&kept.models);
		}
		let folder = known.path.clone();
		let mut changed = Vec::new();
		let mut copies = Vec::new();
		for task in &known.tasks {
			if let Some(changes) = self.data.changes.get(&task.id) {
				let lines = changes
					.files
					.iter()
					.fold(Lines::default(), |lines, file| Lines {
						added: lines.added + file.added as u64,
						removed: lines.removed + file.removed as u64,
					});
				changed.push((task.id, lines));
			} else if let Some(copy) = self.copy_of(task.id)? {
				copies.push((task.id, copy));
			}
		}
		self.work_or(
			"tasks of a project",
			move || {
				changed.extend(copies.into_iter().filter_map(|(task, copy)| {
					Some((task, lines_since(&copy.folder, &copy.base).ok()?))
				}));
				let models = with_installed(models, agent::is_there);
				(changed, models, checked_out(&folder))
			},
			move |state, (changed, models, branch)| {
				if let Some(store) = &state.store {
					for (task, lines) in &changed {
						// Kept for when it closes and its copy is gone. What matters is in the page.
						store.note_lines(*task, *lines).ok();
					}
				}
				state.change_tasks_page(project, |page| {
					page.changed = changed;
					page.closed = closed;
					page.models = models;
					page.copies = branch;
					page.first_steps = first_steps;
				});
				state.look_at_pull_requests(project);
			},
			move |state| {
				state.pages.reading.remove(&Page::Tasks(project));
			},
		);
		Ok(true)
	}

	/// Asks GitHub about the tasks that have sent something, and ends the reading of the page.
	fn look_at_pull_requests(&mut self, project: ProjectId) {
		let sent = self.sent_branches(project);
		let ask: Vec<(TaskId, String)> = sent
			.iter()
			.filter(|(task, _)| self.is_time_to_look(*task, Duration::ZERO))
			.cloned()
			.collect();
		let folder = self.folder(project);
		self.change_tasks_page(project, |page| {
			page.pull_requests
				.retain(|(task, _)| sent.iter().any(|(sent, _)| sent == task));
			if sent.is_empty() {
				page.no_forge = None;
			}
		});
		let Some(folder) = folder.filter(|_| !ask.is_empty()) else {
			self.pages.reading.remove(&Page::Tasks(project));
			self.close_due(project);
			return;
		};
		let github = self.pages.github.clone();
		self.work_or(
			"pull requests of a project",
			move || {
				let github = github.unwrap_or_default();
				let looks: Vec<(TaskId, Look)> = ask
					.into_iter()
					.map(|(task, branch)| (task, look(&github, &folder, &branch)))
					.collect();
				(github, looks)
			},
			move |state, (github, looks)| {
				state.pages.github = Some(github).filter(|github| github.is_there());
				state.pages.reading.remove(&Page::Tasks(project));
				state.learn(project, looks);
				state.close_due(project);
			},
			move |state| {
				state.pages.reading.remove(&Page::Tasks(project));
			},
		);
	}

	fn learn(&mut self, project: ProjectId, looks: Vec<(TaskId, Look)>) {
		let now = Instant::now();
		let mut error = None;
		for (task, look) in &looks {
			let wait = match look {
				Ok(None) => MINUTE,
				Ok(Some(pr)) => match pr.state {
					forge::State::Merged { .. } => Duration::MAX,
					_ => forge::next_wait(Ok(pr), 0).unwrap_or(MINUTE),
				},
				Err(error) => forge::next_wait(Err(error), 0).unwrap_or_default(),
			};
			self.pages.looks.insert(*task, (now, wait));
			if let Err(found) = look {
				error = Some(found.clone());
			}
		}
		let merged: Vec<TaskId> = looks
			.iter()
			.filter(
				|(_, look)| matches!(look, Ok(Some(pr)) if matches!(pr.state, forge::State::Merged { .. })),
			)
			.map(|(task, _)| *task)
			.collect();
		self.change_tasks_page(project, |page| {
			page.no_forge = error;
			for (task, look) in looks {
				let Ok(found) = look else { continue };
				page.pull_requests.retain(|(known, _)| *known != task);
				page.pull_requests.extend(found.map(|found| (task, found)));
			}
		});
		for task in merged {
			if matches!(self.data.world.task(task), Some(task) if task.state == TaskState::Sent) {
				self.change_task(task, |task| {
					task.state = TaskState::Done;
					task.changed_at = SystemTime::now();
				});
			}
		}
	}

	/// The tasks of any project that may have been merged, or whose days are over, since the last
	/// time the person was here.
	pub(crate) fn look_for_merged(&mut self) {
		let projects: Vec<ProjectId> = self.data.world.projects.iter().map(|p| p.id).collect();
		for project in projects {
			self.close_due(project);
			if self
				.sent_branches(project)
				.iter()
				.any(|(task, _)| self.is_time_to_look(*task, SELDOM))
			{
				self.pages.wanted.insert(Page::Tasks(project));
			}
		}
	}

	pub(crate) fn close_all_due(&mut self) {
		let projects: Vec<ProjectId> = self.data.world.projects.iter().map(|p| p.id).collect();
		for project in projects {
			self.close_due(project);
		}
	}

	/// Closes the tasks whose pull request was merged days ago, but those the person brought back.
	fn close_due(&mut self, project: ProjectId) {
		let (Some(page), Some(store)) = (self.data.tasks_pages.get(&project), &self.store) else {
			return;
		};
		let (keep, now) = (self.settings.close_after_days, SystemTime::now());
		let due: Vec<TaskId> = page
			.pull_requests
			.iter()
			.filter(|(task, pr)| {
				matches!(pr.state, forge::State::Merged { at } if forge::is_due(at, keep, now))
					&& matches!(self.data.world.task(*task), Some(task) if task.state == TaskState::Done)
					// When that can't be read, the task stays.
					&& matches!(store.was_brought_back(*task), Ok(false))
			})
			.map(|(task, _)| *task)
			.collect();
		for task in due {
			self.close(task, Closing::ByItself);
		}
	}

	fn sent_branches(&self, project: ProjectId) -> Vec<(TaskId, String)> {
		let tasks = self.data.world.project(project).map(|known| &known.tasks);
		tasks
			.into_iter()
			.flatten()
			.filter(|task| matches!(task.state, TaskState::Sent | TaskState::Done))
			.filter_map(|task| Some((task.id, task.branch.clone()?)))
			.collect()
	}

	fn is_time_to_look(&self, task: TaskId, at_least: Duration) -> bool {
		self.pages
			.looks
			.get(&task)
			.is_none_or(|(at, wait)| at.elapsed() >= (*wait).max(at_least))
	}

	fn folder(&self, project: ProjectId) -> Option<PathBuf> {
		self.data
			.world
			.project(project)
			.map(|known| known.path.clone())
	}

	pub(crate) fn change_tasks_page(
		&mut self,
		project: ProjectId,
		change: impl FnOnce(&mut TasksPage),
	) {
		if self.data.world.project(project).is_none() {
			return;
		}
		let kept = self.data.tasks_pages.get(&project);
		let mut page = kept.map_or_else(TasksPage::default, |kept| TasksPage::clone(kept));
		change(&mut page);
		if kept.is_none_or(|kept| **kept != page) {
			self.data.tasks_pages.insert(project, Arc::new(page));
			self.tell_tasks_page(project);
		}
	}

	fn tell_tasks_page(&self, project: ProjectId) {
		if let Some(page) = self.data.tasks_pages.get(&project) {
			self.tell(Update::TasksPage(project, page.clone()));
		}
	}

	/// Adds to what a task has spent today, with the account of `agent`.
	pub(crate) fn record_use(&self, task: TaskId, agent: Agent, tokens: u64, worked: Duration) {
		let Some(store) = &self.store else {
			return;
		};
		let used = Use {
			day: day_of(SystemTime::now()),
			tokens,
			worked,
		};
		if let Err(error) = store.add_use(task, used) {
			self.tell(Update::Failed(error.into()));
		}
		if let Some(known) = self.data.world.task(task) {
			self.spend(Spender::Project(known.project), agent, tokens);
		}
	}

	/// What the person says to a task that was ready to read is a change they ask for.
	pub(crate) fn note_changes_asked(&self, task: TaskId) {
		let ready = self.data.world.task(task).is_some_and(|task| {
			matches!(
				task.state,
				TaskState::Waiting(Need::Review { .. }) | TaskState::Sent | TaskState::Done
			)
		});
		if let Some(store) = self.store.as_ref().filter(|_| ready)
			&& let Err(error) = store.note_changes_asked(task)
		{
			self.tell(Update::Failed(error.into()));
		}
	}

	/// Keeps how a task that was just closed ended, and what it changed.
	pub(crate) fn note_closing(&mut self, closed: &Task, how: Closing) {
		let task = closed.id;
		let Some(store) = &self.store else {
			return;
		};
		// What others have, or had and took, is for them to say.
		let asks = how == Closing::ByPerson && !self.is_out(task);
		let ready = matches!(
			closed.state,
			TaskState::Done | TaskState::Waiting(Need::Review { .. })
		);
		let noted = store
			.note_closing(task, how)
			.and_then(|()| self.copy_of(task));
		match noted {
			Ok(Some(copy)) => self.work(
				"what a closed task left",
				move || {
					let lines = lines_since(&copy.folder, &copy.base);
					let fate = asks.then(|| fate_of(&copy.folder, &copy.base));
					(lines, fate)
				},
				move |state, (lines, fate)| {
					let discarded = match fate {
						Some(Ok(Fate::Apart)) => true,
						// A question that was answered changes nothing, and it isn't one left halfway.
						Some(Ok(Fate::Nothing)) => !ready,
						// Without knowing, nothing is said of it.
						Some(Ok(Fate::InMain) | Err(_)) | None => false,
					};
					let Some(store) = &state.store else {
						return;
					};
					// Without its copy, what was counted while it was open stays.
					let noted = lines
						.map_or(Ok(()), |lines| store.note_lines(task, lines))
						.and_then(|()| match discarded {
							true => store.note_discarded(task),
							false => Ok(()),
						});
					if let Err(error) = noted {
						state.tell(Update::Failed(error.into()));
					}
					state.refresh_page();
				},
			),
			Ok(None) if asks => {
				let noted = store.has_worked(task).and_then(|began| match began {
					true => Ok(()),
					false => store.note_discarded(task),
				});
				if let Err(error) = noted {
					self.tell(Update::Failed(error.into()));
				}
			}
			Ok(None) => {}
			Err(error) => self.tell(Update::Failed(error.into())),
		}
		self.refresh_page();
	}
}

fn look(github: &GitHub, folder: &Path, branch: &str) -> Look {
	let repository = github.repository(folder, Some(branch))?;
	github
		.find(&repository, branch)?
		.map(|found| github.pull_request(&repository.base, found.number))
		.transpose()
}

/// The agents that have worked, the last one first, and then the others there are.
fn with_installed(mut models: Vec<Model>, is_there: impl Fn(Agent) -> bool) -> Vec<Model> {
	for agent in [Agent::Claude, Agent::Codex] {
		if models.iter().all(|known| known.agent != agent) && is_there(agent) {
			models.push(Model {
				agent,
				name: String::new(),
			});
		}
	}
	models
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn who_has_not_worked_yet_can_be_chosen() {
		let worked = Model {
			agent: Agent::Codex,
			name: "6.2 Sol".into(),
		};
		let agents = |is_there: fn(Agent) -> bool| {
			let models = with_installed(vec![worked.clone()], is_there);
			models.iter().map(|model| model.agent).collect::<Vec<_>>()
		};
		assert_eq!(agents(|_| true), [Agent::Codex, Agent::Claude]);
		assert_eq!(agents(|agent| agent == Agent::Codex), [Agent::Codex]);
	}
}
