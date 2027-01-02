//! What is done with a task as a whole: renamed, closed and brought back, and what the person says
//! and answers in it.

use std::{sync::Arc, time::SystemTime};

use crate::{
	Entry, Need, ProjectId, QuestionId, Task, TaskId, TaskState, Written, engine::State,
	project::Closing,
};

/// A task that was just closed, and where it was.
pub(crate) struct Closed {
	project: ProjectId,
	position: usize,
	task: Arc<Task>,
}

impl State {
	pub(crate) fn close(&mut self, id: TaskId, how: Closing) {
		self.forget_web(id);
		self.leave_place(id);
		self.leave_pull(id);
		// While it is still among the open ones, which say where its branch is.
		self.note_commits(id);
		for known in &mut self.data.world.projects {
			if let Some(position) = known.tasks.iter().position(|task| task.id == id) {
				let task = Arc::make_mut(known).tasks.remove(position);
				let project = known.id;
				self.keep_closed(&task);
				let closed = Closed {
					project,
					position,
					task: task.clone(),
				};
				self.closed.insert(id, closed);
				self.tell_world();
				self.note_closing(&task, how);
				return;
			}
		}
	}

	pub(crate) fn undo_close(&mut self, id: TaskId) {
		let Some(Closed {
			project,
			position,
			task,
		}) = self.closed.remove(&id)
		else {
			return;
		};
		// It may have come back from the list of the closed ones.
		if self.data.world.task(id).is_some() {
			return;
		}
		let projects = &mut self.data.world.projects;
		if let Some(project) = projects.iter_mut().find(|known| known.id == project) {
			let tasks = &mut Arc::make_mut(project).tasks;
			tasks.insert(position.min(tasks.len()), task);
			self.forget_kept(id);
			self.tell_world();
			self.refresh_page();
			self.follow_pull(id);
		}
	}

	/// The closed tasks of a project that is gone have nowhere to come back to.
	pub(crate) fn take_closed(&mut self, project: ProjectId) -> Vec<TaskId> {
		let closed = self
			.closed
			.extract_if(|_, closed| closed.project == project);
		closed.map(|(task, _)| task).collect()
	}

	pub(crate) fn say(&mut self, task: TaskId, text: Written) {
		let text = text.trimmed();
		if text.is_empty() || !self.load_conversation(task) {
			return;
		}
		if self.say_to_called(task, &text) {
			return;
		}
		self.note_changes_asked(task);
		if self.say_at_work(task, &text) {
			return;
		}
		let conversation = Arc::make_mut(self.data.conversations.entry(task).or_default());
		let said = Entry::Person { text: text.clone() };
		conversation.entries.push(Arc::new(said));
		self.tell_conversation(task);
		self.start_agent(task, text);
	}

	pub(crate) fn answer(&mut self, task: TaskId, question: QuestionId, text: String) {
		self.load_conversation(task);
		if self.answer_at_work(task, question, &text) {
			return;
		}
		let Some(conversation) = self.data.conversations.get_mut(&task) else {
			return;
		};
		// A question is answered once, however many places it was shown in.
		let answered = |entry: &Arc<Entry>| matches!(&**entry, Entry::Question(asked) if asked.id == question && asked.answer.is_some());
		if conversation.entries.iter().any(answered) {
			return;
		}
		let is_of_host = |entry: &Arc<Entry>| matches!(&**entry, Entry::Question(asked) if asked.id == question && asked.reaching.is_some());
		if conversation.entries.iter().any(is_of_host) {
			return self.leave_asked_hosts(task);
		}
		let conversation = Arc::make_mut(conversation);
		for entry in &mut conversation.entries {
			if let Entry::Question(asked) = &**entry
				&& asked.id == question
			{
				let asked = crate::Question {
					answer: Some(text.clone()),
					..asked.clone()
				};
				*entry = Arc::new(Entry::Question(asked));
			}
		}
		self.tell_conversation(task);
		self.change_task(task, |task| {
			if let TaskState::Waiting(Need::Answer | Need::Review { question: true }) = task.state {
				task.state = TaskState::Waiting(Need::Review { question: false });
				task.changed_at = SystemTime::now();
			}
		});
		self.start_agent_with(task, question, text);
	}

	pub(crate) fn mark_read(&mut self, task: TaskId, path: &str, read: bool) {
		let Some(changes) = self.data.changes.get_mut(&task) else {
			return;
		};
		if let Some(file) = Arc::make_mut(changes)
			.files
			.iter_mut()
			.find(|file| file.path == path)
		{
			Arc::make_mut(file).read = read;
			self.save_mark(task, path, read);
			self.tick(task, path, read);
			self.tell_changes(task);
		}
	}

	pub(crate) fn change_task(&mut self, id: TaskId, change: impl FnOnce(&mut Task)) {
		for project in &mut self.data.world.projects {
			if let Some(position) = project.tasks.iter().position(|task| task.id == id) {
				change(Arc::make_mut(&mut Arc::make_mut(project).tasks[position]));
				self.tell_world();
				return;
			}
		}
	}

	pub(crate) fn rename_task(&mut self, id: TaskId, name: &str) {
		let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
		if !name.is_empty() {
			self.change_task(id, |task| task.title = name);
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::{
		Command, Update,
		engine::tests::{engine, next_titles},
	};

	#[test]
	fn a_task_is_never_left_without_a_name() {
		let (engine, updates) = engine();
		assert_eq!(next_titles(&updates), ["one", "two", "three"]);
		for name in ["  ", " first \n of  all "] {
			engine.send(Command::RenameTask {
				task: TaskId(1),
				name: name.into(),
			});
		}
		assert_eq!(next_titles(&updates), ["first of all", "two", "three"]);
	}

	#[test]
	fn a_closed_task_comes_back_to_its_place() {
		let (engine, updates) = engine();
		assert_eq!(next_titles(&updates), ["one", "two", "three"]);
		engine.send(Command::CloseTask(TaskId(2)));
		assert_eq!(next_titles(&updates), ["one", "three"]);
		// Somebody else closes another one before the first is undone.
		engine.send(Command::CloseTask(TaskId(3)));
		assert_eq!(next_titles(&updates), ["one"]);
		engine.send(Command::UndoClose(TaskId(2)));
		assert_eq!(next_titles(&updates), ["one", "two"]);
	}

	#[test]
	fn what_the_person_says_is_in_the_conversation() {
		let (engine, updates) = engine();
		next_titles(&updates);
		engine.send(Command::Say {
			task: TaskId(1),
			text: "hello".into(),
		});
		let Ok(Update::Conversation(TaskId(1), conversation)) = updates.recv_blocking() else {
			panic!("expected the conversation");
		};
		assert_eq!(
			*conversation.entries[0],
			Entry::Person {
				text: "hello".into()
			}
		);
	}
}
