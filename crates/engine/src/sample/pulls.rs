//! How the pull request of the PDF export could be at each step of its way.

use std::{sync::Arc, time::SystemTime};

use crate::{
	GitError, Opened, Pull, PullStep, Trouble,
	forge::{self, Check, CheckState, Comment, Decision, Merging, PullRequest},
};

const URL: &str = "https://github.com/ana/recetario/pull/31";

fn check(name: &str, state: CheckState) -> Check {
	Check {
		name: name.into(),
		group: None,
		state,
		url: None,
	}
}

fn read(state: forge::State, checks: Vec<Check>) -> PullRequest {
	PullRequest {
		number: 31,
		url: URL.into(),
		title: "Exportar recetas a PDF".into(),
		state,
		base: "main".into(),
		head: "4f1c2ab".into(),
		merging: Merging::Blocked,
		checks,
		more_checks: false,
		reviews: Vec::new(),
		decision: Some(Decision::ReviewRequired),
		to_answer: Vec::new(),
	}
}

fn opened(read: PullRequest) -> Pull {
	Pull {
		opened: Some(Opened {
			number: read.number,
			url: read.url.clone(),
			state: read.state,
			read: Some(Arc::new(read)),
		}),
		..Pull::default()
	}
}

/// Nothing opened yet, and being sent.
pub fn sending() -> Pull {
	Pull {
		step: Some(PullStep::Pushing),
		..Pull::default()
	}
}

/// Git has no name to sign the commit with.
pub fn stopped() -> Pull {
	Pull {
		trouble: Some(Trouble::Git(GitError::NoIdentity)),
		..Pull::default()
	}
}

pub fn waiting() -> Pull {
	opened(read(
		forge::State::Open,
		vec![check("pruebas", CheckState::Running)],
	))
}

/// A check fails, there are conflicts and a comment waits.
pub fn failing() -> Pull {
	let mut read = read(
		forge::State::Open,
		vec![
			check("pruebas", CheckState::Failed),
			check("estilo", CheckState::Passed),
		],
	);
	read.merging = Merging::Conflicts;
	read.to_answer = vec![Comment {
		author: "marta".into(),
		bot: false,
		body: "¿Y en horizontal?".into(),
		path: None,
		line: None,
		at: None,
		url: URL.into(),
	}];
	opened(read)
}

/// It went well and something changed after.
pub fn changed() -> Pull {
	let mut read = read(
		forge::State::Open,
		vec![check("pruebas", CheckState::Passed)],
	);
	read.decision = Some(Decision::Approved);
	Pull {
		unsent: true,
		..opened(read)
	}
}

pub fn merged(now: SystemTime) -> Pull {
	opened(read(forge::State::Merged { at: now }, Vec::new()))
}

pub fn closed() -> Pull {
	opened(read(forge::State::Closed, Vec::new()))
}
