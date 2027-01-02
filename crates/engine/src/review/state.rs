use std::{sync::Arc, time::SystemTime};

use super::{Note, Review, ReviewCommand, Sent, Standing, message, records};
use crate::{
	Changes, Entry, Need, NoteId, Row, StoreError, TaskId, TaskState, Ticks, Update,
	audit::{Audit, Doubt, Fact, Facts, What},
	engine::State,
	limits::{Hit, Name},
	plan::{Plan, PlanState},
	reach::{Found, hand},
	store::Store,
};

/// What a task's start hands in.
#[allow(dead_code)]
impl State {
	/// What a task has changed by now. Its notes go where their lines are.
	pub(crate) fn set_changes(&mut self, task: TaskId, changes: Arc<Changes>) {
		self.load_review(task);
		let known = self.data.changes.insert(task, changes.clone());
		if known.is_some_and(|known| known == changes) {
			return;
		}
		self.tell_changes(task);
		let review = self.data.reviews.entry(task).or_default();
		let (mut moved, mut finished) = (Vec::new(), Vec::new());
		for note in &mut review.notes {
			let mut now = (**note).clone();
			now.follow(&changes);
			if now == **note {
				continue;
			}
			if now.sent && now.standing == Standing::Gone {
				finished.push(now.id);
			} else {
				*note = Arc::new(now);
				moved.push(note.clone());
			}
		}
		review.notes.retain(|note| !finished.contains(&note.id));
		for note in &moved {
			self.save_review(task, |store| records::save_note(store.db(), task, note));
			if note.standing == Standing::Hidden {
				self.uncover(task, note);
			}
		}
		for note in finished {
			self.save_review(task, |store| records::remove_note(store.db(), task, note));
		}
		self.tell_review(task);
	}

	/// Which version of each file the person has read, to start [`Repository::watch`] with.
	///
	/// [`Repository::watch`]: crate::Repository::watch
	pub(crate) fn ticks(&mut self, task: TaskId) -> Ticks {
		let Some(store) = &self.store else {
			let changes = self.data.changes.get(&task);
			let files = changes.iter().flat_map(|changes| &changes.files);
			return files
				.filter(|file| file.read)
				.map(|file| (file.path.clone(), file.version))
				.collect();
		};
		store.ticks(task).unwrap_or_else(|error| {
			self.tell(Update::Failed(error.into()));
			Ticks::new()
		})
	}

	/// Something happened in a task, and its audit counts it.
	pub(crate) fn add_fact(&mut self, task: TaskId, at: SystemTime, what: What) {
		self.add_facts(task, vec![(at, what)]);
	}

	pub(crate) fn add_facts(&mut self, task: TaskId, new: Vec<(SystemTime, What)>) {
		if new.is_empty() {
			return;
		}
		self.load_review(task);
		let facts = &mut self.data.reviews.entry(task).or_default().facts;
		let count = new.len();
		let old: Vec<Fact> = new
			.into_iter()
			.flat_map(|(at, what)| facts.add(at, what))
			.collect();
		let new = facts.log[facts.log.len().saturating_sub(count)..].to_vec();
		self.save_review(task, |store| {
			records::save_facts(store.db(), task, &old, &new)
		});
		self.tell_review(task);
	}

	/// What the person said when a limit asked.
	pub(crate) fn answer_limit(&mut self, task: TaskId, hit: &Hit, yes: bool) {
		self.load_review(task);
		let facts = &mut self.data.reviews.entry(task).or_default().facts;
		let before = facts.log.clone();
		facts.answer(hit, yes);
		let changed = before
			.into_iter()
			.zip(facts.log.clone())
			.find(|(old, new)| old != new);
		if let Some((old, new)) = changed {
			self.save_review(task, |store| {
				records::change_fact(store.db(), task, &old, &new)
			});
			self.tell_review(task);
		}
	}

	/// The plan an agent handed in, already read with [`Plan::read`] after the one in [`State::plan`].
	pub(crate) fn set_plan(&mut self, task: TaskId, plan: Plan) {
		self.load_review(task);
		if plan.state == PlanState::Waiting && !self.is_at_work(task) {
			self.change_task(task, |task| {
				if task.state != TaskState::Waiting(Need::Plan) {
					task.state = TaskState::Waiting(Need::Plan);
					task.changed_at = SystemTime::now();
				}
			});
		}
		self.keep_plan(task, plan);
	}

	pub(crate) fn plan(&mut self, task: TaskId) -> Option<Arc<Plan>> {
		self.load_review(task);
		self.data.reviews.get(&task)?.plan.clone()
	}
}

impl State {
	pub(crate) fn review(&mut self, task: TaskId, command: ReviewCommand) {
		self.load_review(task);
		match command {
			ReviewCommand::OpenFold { path, line } => self.open_fold(task, &path, line),
			ReviewCommand::AddNote(note) => self.add_note(task, note),
			ReviewCommand::ChangeNote { note, text } => self.change_note(task, note, |note| {
				(note.text, note.sent) = (text, false);
			}),
			ReviewCommand::RemoveNote(id) => {
				let review = self.data.reviews.entry(task).or_default();
				review.notes.retain(|note| note.id != id);
				self.save_review(task, |store| records::remove_note(store.db(), task, id));
				self.tell_review(task);
			}
			ReviewCommand::SendNotes => self.send_notes(task),
			ReviewCommand::Check(key) => self.ask_to_check(task, key),
			ReviewCommand::ApprovePlan { version } => self.decide(task, |plan| {
				let message = plan.approve(version).ok()?;
				Some((Sent::Approved, message))
			}),
			ReviewCommand::LeavePlan { version } => {
				let plan = self
					.data
					.reviews
					.get(&task)
					.and_then(|review| review.plan.clone());
				if let Some(mut plan) = plan
					&& Arc::make_mut(&mut plan).leave(version).is_ok()
				{
					self.stop_waiting(task);
					self.keep_plan(task, Arc::unwrap_or_clone(plan));
				}
			}
			ReviewCommand::CommentPlan {
				version,
				part,
				text,
			} => self.decide(task, |plan| {
				let message = plan.ask_changes(version, part, &text).ok()?;
				let part = part.and_then(|part| plan.parts.get(part));
				let sent = Sent::Comment {
					part: part.map(|part| part.what.clone()),
					text,
				};
				Some((sent, message))
			}),
		}
	}

	/// Ticks a file as read in who looks at its copy, which tells it with the next changes.
	pub(crate) fn tick(&self, task: TaskId, path: &str, read: bool) {
		if let (Some(watching), Some(changes)) = (self.watching(task), self.data.changes.get(&task))
			&& let Some(file) = changes.files.iter().find(|file| file.path == path)
		{
			watching.tick(file, read);
		}
	}

	/// Tells what there is to review in a task now.
	pub(crate) fn tell_review(&mut self, task: TaskId) {
		self.load_review(task);
		let audit = self.audit(task).map(Arc::new);
		let unchecked = audit.as_ref().map_or(0, |audit| audit.unchecked.len());
		let Some(data) = self.data.reviews.get(&task) else {
			return;
		};
		let review = Review {
			notes: data.notes.clone(),
			audit,
			plan: data.plan.clone(),
			sent: data.sent.clone(),
			copy: self
				.watching(task)
				.and(self.copy_folder(task))
				.map(Arc::from),
		};
		self.tell(Update::Review(task, Arc::new(review)));
		if let Some(conversation) = self.data.conversations.get_mut(&task)
			&& conversation
				.ready
				.is_some_and(|ready| ready.unchecked != unchecked)
		{
			if let Some(ready) = &mut Arc::make_mut(conversation).ready {
				ready.unchecked = unchecked;
			}
			self.tell_conversation(task);
		}
	}

	/// Nothing while nothing has happened in the task.
	fn audit(&self, task: TaskId) -> Option<Audit> {
		let facts = &self.data.reviews.get(&task)?.facts;
		let changes = self.data.changes.get(&task).cloned().unwrap_or_default();
		let mut facts = self.facts(task, facts);
		// One that the person took out is not asked of anybody any more.
		facts.log.retain(|fact| match &fact.what {
			What::Looked(looked) => self.data.harnesses.has(&looked.guardrail),
			_ => true,
		});
		(!facts.log.is_empty()).then(|| facts.audit(&changes))
	}

	/// How much of what a task did nobody has checked.
	pub(crate) fn unchecked(&self, task: TaskId) -> usize {
		self.audit(task).map_or(0, |audit| audit.unchecked.len())
	}

	/// What was asked and how long it took are in the conversation, unless someone told them.
	fn facts(&self, task: TaskId, facts: &Facts) -> Facts {
		let mut facts = facts.clone();
		let Some(conversation) = self.data.conversations.get(&task) else {
			return facts;
		};
		if facts.asked.is_empty() {
			let asked = conversation
				.entries
				.iter()
				.find_map(|entry| match &**entry {
					Entry::Person { text } => Some(hand(text, |_| Found::Named).text),
					_ => None,
				});
			facts.asked = asked.unwrap_or_default();
		}
		if facts.worked == 0 {
			let worked = conversation.entries.iter().map(|entry| match &**entry {
				Entry::Work(work) => work.seconds,
				_ => 0,
			});
			facts.worked = worked.sum();
		}
		facts
	}

	pub(crate) fn load_review(&mut self, task: TaskId) {
		if self.data.reviews.contains_key(&task) || self.data.world.task(task).is_none() {
			return;
		}
		let Some(store) = &self.store else {
			self.data.reviews.entry(task).or_default();
			return;
		};
		match records::read(store.db(), task) {
			Ok(mut review) => {
				if let Some(changes) = self.data.changes.get(&task) {
					for note in &mut review.notes {
						Arc::make_mut(note).follow(changes);
					}
				}
				self.data.reviews.insert(task, review);
			}
			Err(error) => {
				self.data.reviews.entry(task).or_default();
				self.tell(Update::Failed(error.into()));
			}
		}
	}

	/// Writes something of a task that may have been made by this very message.
	fn save_review(&mut self, task: TaskId, write: impl FnOnce(&Store) -> Result<(), StoreError>) {
		if self
			.store
			.as_ref()
			.is_some_and(|store| !store.has_task(task))
		{
			self.save();
		}
		if let Some(store) = &self.store
			&& store.has_task(task)
			&& let Err(error) = write(store)
		{
			self.tell(Update::Failed(error.into()));
		}
	}

	fn open_fold(&self, task: TaskId, path: &str, line: u32) {
		let (Some(watching), Some(changes)) = (self.watching(task), self.data.changes.get(&task))
		else {
			return;
		};
		if let Some(file) = changes.files.iter().find(|file| file.path == path) {
			let fold = file
				.rows
				.iter()
				.zip(file.numbers())
				.position(|(row, numbers)| {
					matches!(row, Row::Fold { .. }) && numbers.new == Some(line)
				});
			if let Some(fold) = fold {
				watching.open(file, fold);
			}
		}
	}

	/// Brings the lines of a note out of the fold that hides them.
	fn uncover(&self, task: TaskId, note: &Note) {
		if let (Some(watching), Some(changes)) = (self.watching(task), self.data.changes.get(&task))
			&& let Some(file) = changes.files.iter().find(|file| file.path == note.path)
			&& let Some(fold) = note.fold(file)
		{
			watching.open(file, fold);
		}
	}

	fn add_note(&mut self, task: TaskId, mut note: Note) {
		if note.text.trim().is_empty() || self.data.world.task(task).is_none() {
			return;
		}
		let review = self.data.reviews.entry(task).or_default();
		let last = review.notes.iter().map(|note| note.id.0).max();
		note.id = NoteId(last.unwrap_or(0) + 1);
		note.sent = false;
		if let Some(changes) = self.data.changes.get(&task) {
			note.follow(changes);
		}
		let note = Arc::new(note);
		review.notes.push(note.clone());
		self.save_review(task, |store| records::save_note(store.db(), task, &note));
		self.tell_review(task);
	}

	fn change_note(&mut self, task: TaskId, id: NoteId, change: impl FnOnce(&mut Note)) {
		let review = self.data.reviews.entry(task).or_default();
		let Some(note) = review.notes.iter_mut().find(|note| note.id == id) else {
			return;
		};
		change(Arc::make_mut(note));
		let note = note.clone();
		self.save_review(task, |store| records::save_note(store.db(), task, &note));
		self.tell_review(task);
	}

	fn send_notes(&mut self, task: TaskId) {
		let changes = self.data.changes.get(&task).cloned();
		let review = self.data.reviews.entry(task).or_default();
		let mut pending: Vec<Arc<Note>> = review
			.notes
			.iter()
			.filter(|note| !note.sent)
			.cloned()
			.collect();
		if pending.is_empty() {
			return;
		}
		message::in_order(&mut pending, changes.as_deref());
		for note in &mut review.notes {
			if !note.sent {
				Arc::make_mut(note).sent = true;
			}
		}
		// The agent has them now, so there is nothing to wait for where there are no lines.
		review
			.notes
			.retain(|note| !(note.sent && note.standing == Standing::Gone));
		let kept = review.notes.clone();
		for note in &pending {
			match kept.iter().find(|kept| kept.id == note.id) {
				Some(note) => {
					self.save_review(task, |store| records::save_note(store.db(), task, note))
				}
				None => self.save_review(task, |store| {
					records::remove_note(store.db(), task, note.id)
				}),
			}
		}
		self.note_asked(task, &pending);
		let sent = pending.iter().map(|note| message::sent(note)).collect();
		self.ask(task, Sent::Notes(sent), message::message(&pending));
	}

	fn ask_to_check(&mut self, task: TaskId, key: Option<String>) {
		let Some(audit) = self.audit(task) else {
			return;
		};
		let Some(message) = audit.ask_to_check(key.as_deref()) else {
			return;
		};
		let names = audit
			.unchecked
			.iter()
			.filter(|doubt| key.as_ref().is_none_or(|key| *key == doubt.key))
			.filter_map(|doubt| match &doubt.doubt {
				Doubt::Said(note) | Doubt::Unproven(note) => Some(note.what.clone()),
				Doubt::Old(proof) | Doubt::Failed(proof) => Some(proof.run.line.clone()),
				Doubt::NothingRan => None,
				Doubt::Guardrail(looked) => match &looked.name {
					Name::Own(name) => Some(name.clone()),
					Name::Starting(_) => Some(looked.run.line.clone()),
				},
			})
			.collect();
		self.add_fact(task, SystemTime::now(), What::AskedToCheck { key });
		self.ask(task, Sent::Check(names), message);
	}

	/// Changes the plan with what the person decided, and tells the agent.
	fn decide(&mut self, task: TaskId, decision: impl FnOnce(&mut Plan) -> Option<(Sent, String)>) {
		let plan = self
			.data
			.reviews
			.get(&task)
			.and_then(|review| review.plan.clone());
		let Some(mut plan) = plan.map(Arc::unwrap_or_clone) else {
			return;
		};
		if let Some((sent, message)) = decision(&mut plan) {
			self.stop_waiting(task);
			self.keep_plan(task, plan);
			self.ask(task, sent, message);
		}
	}

	/// The person decided, so the task does not wait for them. If its agent goes on, it says so.
	fn stop_waiting(&mut self, task: TaskId) {
		self.change_task(task, |task| {
			if task.state == TaskState::Waiting(Need::Plan) {
				task.state = TaskState::Paused;
				task.changed_at = SystemTime::now();
			}
		});
	}

	fn keep_plan(&mut self, task: TaskId, plan: Plan) {
		let plan = Arc::new(plan);
		self.data.reviews.entry(task).or_default().plan = Some(plan.clone());
		self.follow_plan(task, &plan);
		self.save_review(task, |store| records::save_plan(store.db(), task, &plan));
		self.tell_review(task);
	}

	/// Says to the agent what Astreo wrote for the person, who reads `sent` in its place.
	fn ask(&mut self, task: TaskId, sent: Sent, text: String) {
		let review = self.data.reviews.entry(task).or_default();
		Arc::make_mut(&mut review.sent).insert(text.clone(), sent.clone());
		self.save_review(task, |store| {
			records::save_sent(store.db(), task, &text, &sent)
		});
		self.tell_review(task);
		self.say(task, text.into());
	}
}
