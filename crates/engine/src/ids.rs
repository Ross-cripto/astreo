use serde::{Deserialize, Serialize};

macro_rules! ids {
	($($(#[$doc:meta])* $name:ident,)*) => {
		$(
			$(#[$doc])*
			#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
			#[serde(transparent)]
			pub struct $name(pub i64);
		)*
	};
}

ids!(ProjectId, TaskId, BotId, QuestionId, NoteId, JobId, LineId,);
