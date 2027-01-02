//! What is heard from the agent of a task and from its copy, and the state that leaves the task in.

use std::{mem, sync::Arc};

use super::{Stage, Watch, bring::Folders, facts::Planner};
use crate::{
	Changes, Conversation, Duty, Failure, GitError, Need, Ready, Repository, TaskId, TaskState,
	Update,
	agent::{AskKind, Doing, Live, Mode, Now, Spent},
	engine::State,
};

impl State {
	pub(super) fn heard(&mut self, task: TaskId, turn: u64, live: Live) {
		let Some(place) = self.at_turn(task, turn) else {
			return;
		};
		// A short turn can begin and end without being heard.
		if matches!(live.now, Now::Working { .. }) || live.spent.worked > place.noted.worked {
			place.finish.begin();
			if place.handed.planner == Planner::Asked {
				place.handed.planner = Planner::Plans;
			}
		}
		place.kept.session = live.session;
		let (ran, opened, began) = (live.ran, live.opened, live.began);
		place.results.began(began);
		place.handed.rested = live.rested;
		let has_models = !live.models.is_empty() && place.desk.models != live.models;
		place.kept.unfinished = live.unfinished;
		let has_planned = place.kept.mode == Mode::Plan && live.mode != Mode::Plan;
		place.kept.mode = live.mode;
		// The others have theirs only for what they do.
		if live.duty == Duty::Writes {
			place.kept.model.clone_from(&live.model);
		}
		if live.unsent.is_empty() {
			place.kept.overheard.retain(|it| !it.is_told);
		}
		place.kept.unsent = live.unsent;
		self.leave_round(task);
		let old = self.data.conversations.get(&task);
		let is_new = old.is_none_or(|old| !same(old, &live.conversation));
		if is_new {
			let mut conversation = live.conversation;
			if let Some(ready) = old.and_then(|old| old.ready) {
				Arc::make_mut(&mut conversation).ready = Some(ready);
			}
			self.data.conversations.insert(task, conversation);
		}
		if has_models && let Some(known) = self.data.world.task(task) {
			self.keep_models(known.agent, &live.models);
		}
		self.show_desk(task, |desk| {
			desk.now = live.now;
			desk.ask = live.ask;
			desk.mode = live.mode;
			desk.model = live.model;
			desk.models = live.models;
		});
		self.note_runs(task, ran);
		self.note_opened(task, opened);
		// It goes on with what it planned in the same turn.
		if has_planned {
			let duty = self.duty_for(task);
			self.serve(task, duty);
		}
		let goes_on = self.goes_on(task);
		self.leave_voice(task);
		if !goes_on {
			self.end_results(task);
		}
		self.show_cap(task);
		if self.set_ready(task) || is_new {
			self.tell_conversation(task);
		}
		if !goes_on {
			self.follow_agent(task);
			self.open_alone(task);
		}
		self.note_spent(task, live.spent);
		self.keep_to_caps(task, live.quota, live.failing);
	}

	/// Notes what was spent since the last time: the tokens as they come, and the time with them or
	/// once the agent rests.
	fn note_spent(&mut self, task: TaskId, spent: Spent) {
		let Some(place) = self.places.of.get_mut(&task) else {
			return;
		};
		let rests = !matches!(place.desk.now, Now::Working { .. } | Now::Stopping);
		if !matches!(place.stage, Stage::On(_)) {
			return;
		}
		let tokens = spent.tokens.saturating_sub(place.noted.tokens);
		let worked = spent.worked.saturating_sub(place.noted.worked);
		if tokens > 0 || (rests && !worked.is_zero()) {
			place.noted = spent;
			place.spent = place.spent.saturating_add(tokens);
			if let Some(agent) = self.data.world.task(task).map(|task| task.agent) {
				self.record_use(task, agent, tokens, worked);
			}
			if rests {
				self.refresh_page();
			}
		}
		if matches!(
			self.places.of.get(&task).map(|place| &place.desk.now),
			Some(Now::Idle { .. } | Now::Gone { .. })
		) {
			self.look_for_unsent(task);
		}
	}

	/// Looks at what the task changes, from now until it is closed.
	pub(super) fn watch(&mut self, task: TaskId) {
		let Some(copies) = self
			.places
			.tools
			.as_ref()
			.map(|tools| Folders::new(tools.data.clone(), task).copies)
		else {
			return;
		};
		let Some(project) = self
			.data
			.world
			.task(task)
			.and_then(|task| self.data.world.project(task.project))
			.map(|project| project.path.clone())
		else {
			return;
		};
		let back = self.back();
		let ticks = self.ticks(task);
		let Some(place) = self.places.of.get_mut(&task) else {
			return;
		};
		let (Watch::Off, Some(copy)) = (&place.watch, place.kept.copy.clone()) else {
			return;
		};
		place.watch = Watch::Starting;
		self.work_or(
			"watch",
			move || {
				let tell = move |told| back.apply(move |state| state.changed(task, told));
				Repository::open(&project, &copies)?.watch(&copy, ticks, tell)
			},
			move |state, watching| {
				if let Some(place) = state.places.of.get_mut(&task)
					// It may have been closed meanwhile.
					&& matches!(place.watch, Watch::Starting)
				{
					let (watch, failed) = match watching {
						Ok(watching) => (Watch::On(watching), None),
						Err(error) => (Watch::Off, Some(error)),
					};
					place.watch = watch;
					if let Some(error) = failed.filter(|error| *error != GitError::Gone) {
						state.tell(Update::Failed(Failure::Changes(error)));
					}
					state.tell_review(task);
					state.carry_on(task);
				}
			},
			move |state| {
				if let Some(place) = state.places.of.get_mut(&task)
					&& matches!(place.watch, Watch::Starting)
				{
					place.watch = Watch::Off;
					state.tell_review(task);
					state.carry_on(task);
				}
			},
		);
	}

	fn changed(&mut self, task: TaskId, told: Result<Arc<Changes>, GitError>) {
		let Some(place) = self.places.of.get_mut(&task) else {
			return;
		};
		match told {
			_ if matches!(place.watch, Watch::Off) => {}
			Ok(changes) => {
				place.is_blind = false;
				self.note_edits(task, &changes);
				self.set_changes(task, changes);
				let goes_on = self.goes_on(task);
				if self.set_ready(task) {
					self.tell_conversation(task);
				}
				self.look_for_unsent(task);
				self.show_results(task);
				if !goes_on
					&& let Some(Stage::On(_)) = self.places.of.get(&task).map(|place| &place.stage)
				{
					self.follow_agent(task);
					self.open_alone(task);
				}
			}
			// There is nothing to look at. The next start brings the copy back.
			Err(GitError::Gone) => {
				place.watch = Watch::Off;
				self.tell_review(task);
				self.copy_read(task, None, false);
			}
			// It is tried again with the next change, and who keeps git busy makes one when it ends.
			Err(GitError::Busy) => {}
			Err(error) => {
				if !mem::replace(&mut place.is_blind, true) {
					self.tell(Update::Failed(Failure::Changes(error)));
				}
			}
		}
	}

	/// Does what comes after the agent of a task, if it has come to rest. False when it is for the
	/// person.
	pub(super) fn goes_on(&mut self, task: TaskId) -> bool {
		// What it left is not known yet.
		let is_reading = (self.places.of.get(&task)).is_some_and(|it| it.finish.is_reading());
		is_reading || self.read_hand_ins(task) || self.bring_called(task) || self.finish(task)
	}

	/// What there is to review, once the agent rests. Says whether it is not the same.
	pub(super) fn set_ready(&mut self, task: TaskId) -> bool {
		let Some(place) = self.places.of.get(&task) else {
			return false;
		};
		let rests = matches!(place.desk.now, Now::Idle { .. } | Now::Gone { .. });
		let is_busy = place.finish.is_busy();
		let unchecked = self.unchecked(task);
		place.guard.change(|rules| {
			if let (Some(changes), Some(copy)) = (self.data.changes.get(&task), &place.kept.copy) {
				rules.see(changes, copy);
			}
			if rests {
				rules.rest();
			}
		});
		let ready = self
			.data
			.changes
			.get(&task)
			.filter(|changes| rests && !is_busy && !changes.files.is_empty())
			.map(|changes| Ready {
				files: changes.files.len(),
				added: changes.files.iter().map(|file| file.added).sum(),
				removed: changes.files.iter().map(|file| file.removed).sum(),
				unchecked,
			});
		match self.data.conversations.get_mut(&task) {
			Some(conversation) if conversation.ready != ready => {
				Arc::make_mut(conversation).ready = ready;
				true
			}
			_ => false,
		}
	}

	/// Puts the task in the state its agent is in.
	pub(super) fn follow_agent(&mut self, task: TaskId) {
		if self.follow_visit(task) {
			return;
		}
		let pull = self.pull_says(task);
		let Some(place) = self.places.of.get(&task) else {
			return;
		};
		let desk = &place.desk;
		let conversation = self.data.conversations.get(&task);
		let asks = conversation.is_some_and(|it| it.open_question().is_some());
		let has_changes = conversation.is_some_and(|it| it.ready.is_some());
		let state = match &desk.now {
			Now::Working { doing, step } => TaskState::Working {
				doing: step.clone().unwrap_or_else(|| in_words(doing)),
			},
			Now::Asking => TaskState::Waiting(match desk.ask.as_ref().map(|ask| &ask.kind) {
				Some(AskKind::Plan { .. }) => Need::Plan,
				_ => Need::Answer,
			}),
			Now::Idle { .. } | Now::Gone { .. } if desk.halt.is_some() => TaskState::Paused,
			Now::Idle { trouble: Some(_) } | Now::Gone { trouble: Some(_) } => TaskState::Paused,
			Now::Idle { trouble: None } | Now::Gone { trouble: None }
				if desk.unsent == 0 && self.plan_waits(task) =>
			{
				TaskState::Waiting(Need::Plan)
			}
			Now::Idle { trouble: None } | Now::Gone { trouble: None } if desk.unsent == 0 => {
				// With a pull request, what is left to do is there.
				pull.filter(|_| !asks)
					.unwrap_or(TaskState::Waiting(if has_changes {
						Need::Review { question: asks }
					} else {
						Need::Answer
					}))
			}
			// The person stopped it before it had what they said.
			Now::Idle { .. } | Now::Gone { .. } => TaskState::Paused,
			Now::Starting | Now::Stopping => return,
		};
		self.set_state(task, state);
	}
}

/// The same but for what is there to review, which the session does not know.
fn same(one: &Conversation, other: &Conversation) -> bool {
	one.model == other.model
		&& one.context == other.context
		&& one.entries.len() == other.entries.len()
		&& one
			.entries
			.iter()
			.zip(&other.entries)
			.all(|(one, other)| Arc::ptr_eq(one, other) || one == other)
}

/// What can be said of it without words of any language. Nothing when there is none.
pub(super) fn in_words(doing: &Doing) -> String {
	match doing {
		Doing::Thinking { about: what }
		| Doing::Editing { path: what }
		| Doing::Running { line: what }
		| Doing::Looking { at: what }
		| Doing::Browsing { what }
		| Doing::Using { what } => what.clone(),
		Doing::Writing | Doing::Compacting => String::new(),
	}
}
