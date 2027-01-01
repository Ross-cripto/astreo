use crate::{HarnessFailure, PhotoFailure, ProjectFailure, StoreError, reach::CopyFailure};

/// Something that was asked for, or that the engine does by itself, did not work. The window says
/// it in the person's language. Each part of the engine adds its own kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
	Store(StoreError),
	Project(ProjectFailure),
	Copy(CopyFailure),
	Harness(HarnessFailure),
	Photo(PhotoFailure),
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

impl From<HarnessFailure> for Failure {
	fn from(failure: HarnessFailure) -> Self {
		Self::Harness(failure)
	}
}
