//! How the pull request of the PDF export could be at each step of its way.

use std::{sync::Arc, time::SystemTime};

use crate::{
	GitError, Offer, Opened, Pull, PullStep, Trouble,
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
		merge_commit: None,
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

/// All that would go to a project of others, before the yes.
pub fn offered() -> Pull {
	let body = "The hour that is repeated in October was counted twice.\n\nChecked with the tests of \
	            the project and with two new ones.\n\nAn AI agent wrote this change.";
	let changes = Arc::new(super::changes());
	let offer = Offer::drawn(changes, "Count the repeated hour once", body);
	Pull {
		offer: Some(Arc::new(offer)),
		..Pull::default()
	}
}

/// The same, that is not what they saw any more.
pub fn offered_again() -> Pull {
	Pull {
		trouble: Some(Trouble::Changed),
		..offered()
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
