use serde::{Deserialize, Serialize};

use crate::{
	ComputerFailure, GitError, HarnessFailure, KeyFailure, PhotoFailure, ProjectFailure,
	StoreError, link::NotArrived, reach::CopyFailure,
};

/// Something that was asked for, or that the engine does by itself, did not work. The window says
/// it in the person's language. Each part of the engine adds its own kind.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Failure {
	Store(StoreError),
	Project(ProjectFailure),
	Copy(CopyFailure),
	Computer(ComputerFailure),
	Harness(HarnessFailure),
	Photo(PhotoFailure),
	Key(KeyFailure),
	Git(GitError),
	/// What a task changed can't be read.
	Changes(GitError),
	/// Something that was being done stopped by a mistake of Astreo.
	Job,
	/// It is done in the computer that has the projects, and not from a device.
	OnlyThere,
	/// Something that was asked from a device didn't get to the computer that has the projects, or it
	/// isn't known.
	NotArrived(NotArrived),
	/// What says which computer has the projects can't be read, so the window works with this one.
	HomeUnreadable {
		detail: String,
	},
}

impl From<StoreError> for Failure {
	fn from(error: StoreError) -> Self {
		Self::Store(error)
	}
}

impl From<ProjectFailure> for Failure {
	fn from(failure: ProjectFailure) -> Self {
		Self::Project(failure)
	}
}

impl From<CopyFailure> for Failure {
	fn from(failure: CopyFailure) -> Self {
		Self::Copy(failure)
	}
}

impl From<ComputerFailure> for Failure {
	fn from(failure: ComputerFailure) -> Self {
		Self::Computer(failure)
	}
}

impl From<HarnessFailure> for Failure {
	fn from(failure: HarnessFailure) -> Self {
		Self::Harness(failure)
	}
}
