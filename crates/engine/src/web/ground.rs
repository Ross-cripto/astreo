//! What the web of a task needs of the place where the task works.

use std::{path::PathBuf, sync::Arc};

use crate::{Halt, TaskId, engine::State, sandbox::Enclosure};

/// Where a task works, and the wall around it.
#[derive(Clone)]
pub(crate) struct Ground {
	pub wall: Arc<Enclosure>,
	/// The folder of the project in the copy of the task.
	pub folder: PathBuf,
}

impl State {
	/// Does `apply` with the place where the task works, which is brought if it is not there. The wall is
	/// the one of its agent, so the server is also the agent's, and [`State::leave_web`] goes before it
	/// falls.
	pub(super) fn ground(
		&mut self,
		task: TaskId,
		apply: impl FnOnce(&mut State, Result<Ground, Halt>) + Send + 'static,
	) {
		self.with_wall(task, move |state, wall| {
			let ground = match (wall, state.copy_at(task)) {
				(Ok(wall), Some(at)) => Ok(Ground {
					wall,
					folder: at.copy.folder,
				}),
				(Err(halt), _) => Err(halt),
				// A wall goes around a copy.
				(Ok(_), None) => return,
			};
			apply(state, ground);
		});
	}
}
