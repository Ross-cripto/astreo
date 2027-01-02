//! How the agent of a task starts: when it has a place, and with what its session is opened.

use std::{
	path::{Path, PathBuf},
	process::Command,
	sync::Arc,
	time::SystemTime,
};

use super::{
	Barrier, Halt, Place, Stage,
	apart::{self, Runner},
	bring::{Folders, Job},
	guard::{Guard, Scene},
	hosts::{self, Gate},
};
use crate::{
	Agent, Conversation, Entry, ProjectId, QuestionId, Repository, TaskId, TaskState, WorkCopy,
	Written,
	agent::{Account, Attachment, Now, Session, Spent, Start, Told, Unsent},
	audit::What,
	board::places,
	engine::State,
	sandbox::HostRule,
	tools::{Call, Server},
};

/// What the person said, and the files they attached.
type Message = (Written, Vec<PathBuf>);

type Answer = (QuestionId, String);

impl State {
	/// Starts the agent of a task for a message that is already in its conversation.
	pub(crate) fn start_agent(&mut self, task: TaskId, said: Written) {
		if self.places.tools.is_none() {
			return;
		}
		if let Some(place) = self.place(task) {
			place.kept.unsent.push(Unsent::Said(said));
			self.start(task);
		}
	}

	/// Starts the agent of a new task for its first message, in a copy made from `base`.
	pub(crate) fn start_agent_from(
		&mut self,
		task: TaskId,
		base: crate::Start,
		model: Option<Arc<str>>,
	) {
		let Some(place) = self.place(task) else {
			return;
		};
		place.kept.base = Some(base);
		place.kept.model.clone_from(&model);
		self.show_desk(task, |desk| desk.model = model);
		let first = self.data.conversations.get(&task);
		let first = first.and_then(|it| match &**it.entries.last()? {
			Entry::Person { text } => Some(text.clone()),
			_ => None,
		});
		let Some(first) = first else {
			return;
		};
		if self.call(task, &first) {
			self.next_visit(task);
		} else {
			self.start_agent(task, first);
		}
	}

	/// Starts the agent of a task for an answer that is already in its conversation.
	pub(crate) fn start_agent_with(&mut self, task: TaskId, question: QuestionId, text: String) {
		if self.places.tools.is_none() {
			return;
		}
		if let Some(place) = self.place(task) {
			place.kept.unsent.push(Unsent::Answer(question, text));
			self.start(task);
		}
	}

	pub(super) fn start(&mut self, task: TaskId) {
		if self.places.tools.is_none() {
			return;
		}
		let turn = self.places.turns + 1;
		let Some(place) = self.place(task) else {
			return;
		};
		if !matches!(place.stage, Stage::Off | Stage::Waiting) {
			return;
		}
		if let Some(cap) = self.account_cap(task) {
			return self.keep_from_starting(task, cap);
		}
		self.lift_cap(task);
		// From here on it wants a place, and the first that wanted one has it.
		let doing = String::new();
		self.set_state(task, TaskState::Working { doing });
		self.expect_hand_ins(task);
		let fits = self.running().contains(&task);
		let Some(place) = self.places.of.get_mut(&task) else {
			return;
		};
		if fits {
			place.stage = Stage::Starting;
			place.turn = turn;
			self.places.turns = turn;
		} else {
			place.stage = Stage::Waiting;
		}
		self.show_desk(task, |desk| {
			desk.now = if fits {
				Now::Starting
			} else {
				Now::Gone { trouble: None }
			};
			desk.ask = None;
			desk.halt = None;
			desk.waits = !fits;
			desk.is_half_seen = false;
		});
		if !fits {
			return;
		}
		self.raise_wall(task);
		self.bring_agent(task);
	}

	fn running(&self) -> Vec<TaskId> {
		places(&self.data.world, self.settings.tasks_at_once).running
	}

	/// Starts the tasks that waited for a place and have one now.
	pub(crate) fn start_waiting(&mut self) {
		let waits = |place: &Place| matches!(place.stage, Stage::Waiting);
		if !self.places.of.values().any(waits) {
			return;
		}
		for task in self.running() {
			if self.places.of.get(&task).is_some_and(waits) {
				self.start(task);
			}
		}
	}

	/// Starts the agent that waits for the wall. Does nothing while it is not up.
	pub(super) fn bring_agent(&mut self, task: TaskId) {
		let (Some(tools), Some(place)) = (&self.places.tools, self.places.of.get(&task)) else {
			return;
		};
		let (Stage::Starting, Barrier::Up(walls)) = (&place.stage, &place.wall) else {
			return;
		};
		let (Some(copy), Some(known)) = (&place.kept.copy, self.data.world.task(task)) else {
			return;
		};
		let job = Job {
			agent: known.agent,
			copy: copy.clone(),
			folders: Folders::new(tools.data.clone(), task),
			keys: None,
			others: self.is_of_others(task),
			packages: Vec::new(),
			objects: None,
		};
		let (bring, turn, agent) = (tools.bring, place.turn, known.agent);
		let wall = Arc::downgrade(&walls.agent);
		let gate = self.gate(task);
		let runner = job.others.then(|| {
			let back = self.back();
			Arc::new(Runner {
				wall: Arc::downgrade(&walls.code),
				folder: copy.folder.clone(),
				guard: place.guard.clone(),
				scene: self.scene(task, known.project, known.agent, copy, &tools.data),
				ran: Box::new(move |ran| {
					back.apply(move |state| state.note_runs(task, vec![ran]));
				}),
			})
		});
		self.work(
			"agent",
			move || {
				let brought = bring(&job)?;
				// It is gone when the task was closed meanwhile.
				let Some(wall) = wall.upgrade() else {
					return Ok(None);
				};
				let command = brought(&wall).map_err(Halt::Wall)?;
				let mut tools = vec![hosts::tool(runner.is_some())];
				tools.extend(runner.is_some().then(apart::tool));
				let take = move |call: Call| match (&runner, &gate) {
					(Some(runner), _) if call.tool == apart::TOOL => runner.take(call),
					(_, Some(gate)) => gate.take(call),
					// Nobody answers it, and the agent is told that it was not done.
					_ => {}
				};
				let server = Server::open(wall.temporary(), tools, take);
				Ok(Some((
					command,
					server.map_err(|error| Halt::Wall(error.into()))?,
				)))
			},
			move |state, command| match command {
				Ok(Some((command, server))) => state.brought(task, turn, agent, command, server),
				Ok(None) => {}
				Err(halt) => {
					if state.at_turn(task, turn).is_some() {
						state.halt(task, halt);
					}
				}
			},
		);
	}

	/// Where more hosts open for the agent that is at work in a task. Nothing while it has no wall.
	fn gate(&self, task: TaskId) -> Option<Gate> {
		let place = self.places.of.get(&task)?;
		let (Barrier::Up(walls), Some(copy)) = (&place.wall, &place.kept.copy) else {
			return None;
		};
		let project = self.data.world.task(task)?.project;
		let others = self.is_of_others(task);
		// What is its company is all that one with what others wrote gets into.
		let wall = if others { &walls.code } else { &walls.agent };
		Some(Gate {
			wall: Arc::downgrade(wall),
			guard: place.guard.clone(),
			place: Scene::new(project, copy, &copy.root).place,
			back: self.back_for_all(),
			task,
			turn: place.turn,
			others,
		})
	}

	/// Where the agent of a task is, for who judges what it does.
	fn scene(
		&self,
		task: TaskId,
		project: ProjectId,
		agent: Agent,
		copy: &WorkCopy,
		data: &Path,
	) -> Scene {
		let folders = Folders::new(data.to_owned(), task);
		let plans = Account::of(agent, data).plans();
		Scene::new(project, copy, &folders.private)
			.plans_in(plans)
			.apart_in(self.is_of_others(task).then_some(folders.apart))
	}

	fn brought(&mut self, task: TaskId, turn: u64, agent: Agent, command: Command, server: Server) {
		let back = self.back();
		let project = self.data.world.task(task).map(|task| task.project);
		let at = self.copy_at(task);
		let instructions = at.as_ref().map(|at| {
			let private = Folders::new(at.data.clone(), task).private;
			self.instructions(task, &private)
		});
		let conversation = self
			.data
			.conversations
			.get(&task)
			.cloned()
			.unwrap_or_default();
		let unsent = (self.places.of.get(&task)).map(|place| place.kept.unsent.clone());
		let (conversation, said, answered) = take_unsent(&conversation, unsent.unwrap_or_default());
		let duty = self.duty_for(task);
		let doer = self.who(task, duty);
		let mut said: Vec<_> = said
			.into_iter()
			.map(|(written, files)| {
				let told = Told {
					source: self.source_of(task, &written),
					voice: self.voice_of(task, &written),
					written,
					..Told::default()
				};
				(told, files)
			})
			.collect();
		if let Some(place) = self.places.of.get_mut(&task) {
			// Another session has nothing of it.
			place
				.kept
				.overheard
				.iter_mut()
				.for_each(|it| it.is_told = false);
		}
		if let Some((last, _)) = said.last_mut() {
			last.aside = self.tell_overheard(task);
		}
		let Some((at, project)) = at.zip(project) else {
			return;
		};
		let mut scene = self.scene(task, project, agent, &at.copy, &at.data);
		let strange = self.is_of_others(task);
		self.give_rules(task);
		let gate = self.gate(task);
		let Some(place) = self.at_turn(task, turn) else {
			return;
		};
		if place.kept.rounds.was_cut() {
			place.finish.go_on();
		}
		let Barrier::Up(walls) = &place.wall else {
			return;
		};
		let temporary = walls.agent.temporary().to_owned();
		scene.place.writable.push(temporary);
		// In a project of others it reads no pages, whatever is open.
		scene.wall = (!strange).then(|| Arc::downgrade(&walls.agent));
		scene.before = {
			let (project, copies, copy) =
				(at.project.clone(), at.data.join("copies"), at.copy.clone());
			Box::new(move |path| {
				let repository = Repository::open(&project, &copies).ok()?;
				repository.before(&copy, path).ok()?
			})
		};
		let adds = move || {
			let repository = Repository::open(&at.project, &at.data.join("copies"))?;
			let files = repository.additions(&at.copy)?;
			Ok(files.into_iter().map(|(_, text)| text).collect())
		};
		let told = back.clone();
		let judge = place.guard.judge(scene, adds, move |hit| {
			let now = SystemTime::now();
			told.apply(move |state| {
				state.add_fact(task, now, What::Limit { hit, allowed: None });
			});
		});
		let folder = place
			.kept
			.copy
			.as_ref()
			.map(|copy| copy.folder.clone())
			.unwrap_or_default();
		let attached = |files: Vec<PathBuf>| {
			// One that is gone is not in the conversation that comes back, so it is seen.
			files
				.iter()
				.filter_map(|file| Attachment::read(file, &folder).ok())
				.collect()
		};
		let said = said
			.into_iter()
			.map(|(told, files)| Told {
				attachments: attached(files),
				..told
			})
			.collect();
		let session = Session::open(
			command,
			Start {
				agent,
				folder: folder.clone(),
				boxed: true,
				judge: Some(judge),
				instructions,
				tools: Some(server.door()),
				hosts: gate.map(|gate| Arc::new(gate) as _),
				bare: false,
				strange,
				mode: place.kept.mode,
				duty,
				model: doer.model,
				effort: doer.effort,
				session: place.kept.session.clone(),
				conversation,
				answered,
				said,
				unfinished: place.kept.unfinished,
			},
			move |live| back.apply(move |state| state.heard(task, turn, live)),
		);
		place.noted = Spent::default();
		(place.quota, place.cap) = (None, None);
		place.tools = Some(server);
		place.stage = Stage::On(session);
		place.duty = duty;
	}

	/// What holds in a task, for who judges what its agents do. Gives who does.
	pub(super) fn give_rules(&mut self, task: TaskId) -> Option<Guard> {
		let project = self.data.world.task(task)?.project;
		let harness = self.harness(project).ok();
		let permissions = self.permissions(project);
		let plan = self.plan(task);
		let place = self.places.of.get(&task)?;
		let refused = place.kept.refused_hosts.iter();
		let refused = refused.filter_map(|host| HostRule::asked(host).ok());
		let guard = &place.guard;
		guard.change(|rules| {
			(rules.harness, rules.plan) = (harness, plan);
			(rules.searches, rules.starts_web) = (permissions.searches, permissions.starts_web);
			rules.refused = refused.collect();
		});
		Some(guard.clone())
	}
}

/// Takes from a conversation the messages that are going to be said again, with what was attached to
/// them. Gives the answers apart: what they answer stays where it is.
fn take_unsent(
	conversation: &Arc<Conversation>,
	unsent: Vec<Unsent>,
) -> (Arc<Conversation>, Vec<Message>, Vec<Answer>) {
	let mut rest = conversation.clone();
	let (mut messages, mut answers) = (Vec::new(), Vec::new());
	for it in unsent.into_iter().rev() {
		let said = match it {
			Unsent::Answer(question, said) => {
				answers.push((question, said));
				continue;
			}
			Unsent::Said(said) => said,
		};
		let mut files = Vec::new();
		let is_it =
			|entry: &Arc<Entry>| matches!(&**entry, Entry::Person { text } if *text == said);
		if let Some(at) = rest.entries.iter().rposition(is_it) {
			let entries = &mut Arc::make_mut(&mut rest).entries;
			if let Some(Entry::Files { paths }) = entries.get(at + 1).map(|entry| &**entry) {
				files.clone_from(paths);
				entries.remove(at + 1);
			}
			entries.remove(at);
		}
		messages.push((said, files));
	}
	messages.reverse();
	answers.reverse();
	(rest, messages, answers)
}
