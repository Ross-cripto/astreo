//! What is proved of the agents: what one of the market finds beside the one it does the job of, and
//! what gets away from those of the person.

use std::{
	fs,
	process::Command as Program,
	sync::{Arc, mpsc},
};

use super::{
	REVIEW, Trial, change,
	visits::{FINDS, WELL, is_running, wait, with_visitors},
};
use crate::{
	AgentRequest, Agents, Command, LineChange, Listing, Manual, NotLooked, Note, ReviewCommand,
	Row, SpecialistId, Spender, Spending, TaskId, Untried, When, Witness,
	agents::proof::Escape,
	engine::State,
	forge::{self, Check, CheckState, Merging, PullRequest},
	project::testing::git_in,
};

const BREAKS: &str = r#"leaves '{"findings": [{"what": "Zero breaks it", "where": "made.txt:1"}, {"what": "A big one is lost", "where": "made.txt:80"}]}'; says 'I broke it'"#;

fn pull_request(checks: CheckState, head: &str) -> PullRequest {
	PullRequest {
		number: 12,
		url: "https://github.com/ada/trazos/pull/12".into(),
		title: "Print the recipes".into(),
		state: forge::State::Open,
		base: "main".into(),
		head: head.into(),
		merge_commit: None,
		merging: Merging::Unknown,
		checks: vec![Check {
			name: "test".into(),
			group: Some("CI".into()),
			state: checks,
			url: None,
		}],
		more_checks: false,
		reviews: Vec::new(),
		decision: None,
		to_answer: Vec::new(),
	}
}

/// One of the market that does the job of the reviewer.
const BREAKER: &str = "breaker";

fn breaker(agents: &Agents) -> &Listing {
	let mut market = agents.market.iter();
	market.find(|listing| listing.key == BREAKER).unwrap()
}

/// The reviewer does the first thing when it comes, and who comes after it the others.
fn with_breaker(looks: &[&str]) -> Trial {
	let mut trial = with_visitors(WELL);
	trial.looks(&in_turns(looks));
	change(trial.engine.as_ref().unwrap(), |state| {
		let market = &mut state.data.agents.market;
		market.retain(|listing| listing.instead_of.is_none());
		let listing = Listing {
			key: BREAKER.into(),
			instead_of: Some("reviewer".into()),
			added: false,
			manual: Manual {
				instructions: "Break it".into(),
				read_only: true,
				..Manual::default()
			},
			..Listing::clone(&market[0])
		};
		market.push(Arc::new(listing));
		state.tell_agents();
	});
	trial.until("the one of the market", |seen| {
		seen.agents.market.iter().any(|it| it.key == BREAKER)
	});
	trial
}

fn in_turns(looks: &[&str]) -> String {
	let turns = looks.iter().enumerate();
	let turns: Vec<_> = turns
		.map(|(n, looks)| format!("{}) {looks} ;;\n", n + 1))
		.collect();
	format!("case $came in\n{}esac", turns.concat())
}

impl Trial {
	fn agents(&self, request: AgentRequest) {
		self.send(Command::Agents(request));
	}

	fn try_breaker(&self) {
		let (listing, task) = (BREAKER.into(), self.task());
		self.agents(AgentRequest::Try { listing, task });
	}

	fn until_it_can_be_tried(&mut self) {
		let task = self.task();
		self.until("a task to try it in", |seen| {
			let tasks = &seen.agents.to_try;
			tasks.iter().any(|it| it.task == task && !it.is_tried)
		});
	}

	/// Something that only the engine knows.
	fn from<T: Send + 'static>(&self, look: impl FnOnce(&State) -> T + Send + 'static) -> T {
		let (tell, said) = mpsc::channel();
		change(self.engine.as_ref().unwrap(), move |state| {
			_ = tell.send(look(state));
		});
		said.recv().unwrap()
	}

	fn escapes(&self) -> Vec<Escape> {
		self.from(|state| state.store.as_ref().unwrap().escapes().unwrap())
	}

	fn spent_by_task(&self) -> (u64, u64) {
		let task = self.task();
		self.from(move |state| {
			let store = state.store.as_ref().unwrap();
			(state.places.of[&task].spent, store.tokens_of(task).unwrap())
		})
	}
}

#[test]
fn one_of_the_market_is_tried_and_only_the_person_hears_of_it() {
	let mut trial = with_breaker(&[FINDS, BREAKS]);
	trial.say("imprime las recetas");
	trial.until("what the reviewer found", |seen| {
		seen.agents.findings.len() == 1
	});
	trial.until_state(&REVIEW);
	trial.until_it_can_be_tried();
	assert_eq!(breaker(&trial.seen.agents).trial, None);
	let (told, findings) = (trial.told(), trial.seen.agents.findings.clone());
	let (spent, made) = (trial.spent_by_task(), trial.copy().join("made.txt"));
	let (written, asked) = (fs::read(&made).unwrap(), trial.asked("It fails with 0"));

	trial.try_breaker();
	trial.until("it to be at it", |seen| {
		let trying = seen.agents.trying.as_ref();
		trying.is_some_and(|it| it.listing == BREAKER && it.failed.is_none())
	});
	trial.until("what it found", |seen| {
		breaker(&seen.agents).trial.is_some()
	});
	let agents = &trial.seen.agents;
	assert_eq!(agents.trying, None);
	let compared = breaker(agents).trial.as_ref().unwrap();
	let rows = compared.rows.iter();
	let rows: Vec<_> = rows.map(|it| (&*it.text, it.rival, it.found)).collect();
	assert_eq!(
		rows,
		[
			("A big one is lost", false, true),
			("Zero breaks it", true, true)
		]
	);
	assert_eq!(compared.rival.0, agents.mine[0].title);
	assert!(agents.to_try.len() == 1 && agents.to_try[0].is_tried);

	// It was not told what the other one found, and nobody was told what it did.
	assert_eq!(trial.asked("It fails with 0"), asked);
	assert_eq!(trial.told(), told);
	assert_eq!(trial.seen.agents.findings, findings);
	assert_eq!(agents.mine.len(), 1);
	assert_eq!(agents.mine[0].uses, Some(1));
	assert!(trial.seen.desks[&trial.task()].visit.is_none());
	assert_eq!(trial.spent_by_task(), spent);
	assert_eq!(fs::read(&made).unwrap(), written);
	assert!(trial.escapes().is_empty());
	trial.until_clean();

	// To see it again spends nothing.
	trial.try_breaker();
	trial.agents(AgentRequest::LeaveTrial);
	trial.spent_by_task();
	assert_eq!(trial.came(), 2);
	assert!(breaker(&trial.seen.agents).trial.is_some());
}

#[test]
fn what_a_trial_spends_is_of_the_project_of_the_person() {
	let mut trial = with_breaker(&[WELL, WELL]);
	trial.say("imprime las recetas");
	trial.until_it_can_be_tried();
	let spent = |trial: &Trial| -> u64 {
		trial.from(|state| {
			let spent = state.store.as_ref().unwrap().spending().unwrap();
			let of_projects = |it: &&Spending| matches!(it.spender, Spender::Project(_));
			spent.iter().filter(of_projects).map(|it| it.tokens).sum()
		})
	};
	let before = spent(&trial);
	trial.try_breaker();
	trial.until("its end", |seen| breaker(&seen.agents).trial.is_some());
	assert!(
		breaker(&trial.seen.agents)
			.trial
			.as_ref()
			.unwrap()
			.rows
			.is_empty()
	);
	assert_eq!(spent(&trial), before + 100);
}

#[test]
fn a_trial_is_stopped_and_leaves_nothing() {
	let mut trial = with_breaker(&[WELL, "sleep 4251"]);
	trial.say("imprime las recetas");
	trial.until_it_can_be_tried();
	trial.try_breaker();
	wait("it to be at it", || is_running("^sleep 4251"));
	trial.agents(AgentRequest::LeaveTrial);
	wait("it to end", || !is_running("^sleep 4251"));
	trial.until("nobody at it", |seen| seen.agents.trying.is_none());
	trial.until_clean();
	assert_eq!(breaker(&trial.seen.agents).trial, None);

	// The task it looks at is closed in the middle.
	trial.looks("sleep 4252");
	trial.try_breaker();
	wait("it to be at it again", || is_running("^sleep 4252"));
	let task = trial.task();
	change(trial.engine.as_ref().unwrap(), move |state| {
		state.leave_place(task);
	});
	wait("it to end too", || !is_running("^sleep 4252"));
	trial.until("nobody at it", |seen| seen.agents.trying.is_none());
	trial.until_clean();
}

#[test]
fn a_trial_that_can_not_be_compared_says_why() {
	let mut trial = with_breaker(&[WELL, "says 'I leave nothing'"]);
	trial.say("imprime las recetas");
	trial.until_it_can_be_tried();
	let failed = |trial: &mut Trial, why: Untried| {
		trial.until(&format!("{why:?}"), |seen| {
			let trying = seen.agents.trying.as_ref();
			trying.is_some_and(|it| it.failed == Some(why))
		});
		assert_eq!(breaker(&trial.seen.agents).trial, None);
		trial.until_clean();
	};
	trial.try_breaker();
	failed(&mut trial, Untried::NotLooked(NotLooked::Failed));
	trial.agents(AgentRequest::LeaveTrial);
	trial.until("it to be forgotten", |seen| seen.agents.trying.is_none());

	// Nobody knows yet that the task is not as the reviewer saw it.
	let (task, made) = (trial.task(), trial.copy().join("made.txt"));
	change(trial.engine.as_ref().unwrap(), move |state| {
		fs::write(made, "another thing").unwrap();
		state.try_agent(BREAKER, task);
		state.tell_agents();
	});
	failed(&mut trial, Untried::Changed);
	assert_eq!(trial.came(), 2);
}

#[test]
fn what_the_person_finds_got_away_from_who_looked() {
	let mut trial = with_breaker(&[WELL, WELL, WELL]);
	trial.say("imprime las recetas");
	trial.until_it_can_be_tried();
	trial.say("otra vez");
	trial.until("the second time", |seen| {
		seen.agents.mine[0].uses == Some(1) && seen.agents.mine[0].doing.is_none()
	});
	trial.until_told(&[
		"> imprime las recetas",
		"written",
		"Reviewer: All is well",
		"> otra vez",
		"written",
		"Reviewer: All is well",
	]);
	assert!(trial.escapes().is_empty());
	let task = trial.task();
	trial.send(Command::OpenTask(task));
	let made = |seen: &super::Seen| {
		let changes = seen.changes.get(&task)?;
		let mut files = changes.files.iter();
		files.find(|file| file.path == "made.txt").cloned()
	};
	let added = |row: &Row| matches!(row, Row::Line(line) if line.change == LineChange::Added);
	trial.until("its two lines", |seen| {
		made(seen).is_some_and(|file| file.rows.iter().filter(|row| added(row)).count() == 2)
	});
	let file = made(&trial.seen).unwrap();
	let rows = (0..file.rows.len()).filter(|row| added(&file.rows[*row]));
	let words = [
		"Con una foto grande sale sin ella",
		"Sin pasos sale en blanco",
	];
	for (row, words) in rows.zip(words) {
		let note = Note::new(&file, [row], words.into()).unwrap();
		trial.send(Command::Review(task, ReviewCommand::AddNote(note)));
	}
	trial.send(Command::Review(task, ReviewCommand::SendNotes));
	trial.until("who does it better", |seen| seen.agents.spotlight.is_some());
	let told = trial.seen.agents.spotlight.clone().unwrap();
	assert_eq!(told.listing, BREAKER);
	assert_eq!(told.from, trial.seen.agents.mine[0].title);
	let mut missed: Vec<_> = told.missed.iter().map(|it| &*it.what).collect();
	missed.sort_unstable();
	assert_eq!(missed, words);
	assert!(told.missed.iter().all(|it| it.by == Witness::Person));

	// Closed, it does not come back.
	trial.agents(AgentRequest::Decline(BREAKER.into()));
	trial.until("it to be gone", |seen| seen.agents.spotlight.is_none());
	let declined = trial.from(|state| state.store.as_ref().unwrap().declined().unwrap());
	assert_eq!(declined, [BREAKER]);
	assert_eq!(trial.escapes().len(), 2);
}

#[test]
fn what_another_agent_found_got_away_once_it_is_mended() {
	let mended = r#"leaves '{"findings": [], "mended": [1]}'; says 'It is well now'"#;
	let mut trial = with_breaker(&[WELL, FINDS, WELL, mended]);
	fs::write(trial.data().join("account/mends"), "").unwrap();
	trial.add_agent(BREAKER);
	let id = trial.seen.agents.mine[1].id;
	trial.agents(AgentRequest::When(id, When::AfterEach));
	trial.say("imprime las recetas");
	trial.until("what it found to be mended", |seen| {
		let breaker = &seen.agents.mine[1];
		breaker.uses == Some(1) && breaker.doing.is_none()
	});
	trial.until_state(&REVIEW);
	wait("all to have looked", || trial.came() == 4);
	wait("what got away", || !trial.escapes().is_empty());
	let escapes = trial.escapes();
	assert_eq!(escapes.len(), 1);
	assert_eq!(escapes[0].agent, trial.seen.agents.mine[0].id);
	assert_eq!(escapes[0].proof.what, "It fails with 0");
	assert_eq!(
		escapes[0].proof.by,
		Witness::Agent(trial.seen.agents.mine[1].title.clone())
	);
}

#[test]
fn what_the_checks_found_got_away_until_they_pass_with_the_same_commit() {
	let mut trial = with_breaker(&[WELL]);
	trial.say("imprime las recetas");
	trial.until_it_can_be_tried();
	let (task, copy) = (trial.task(), trial.copy());
	let told = move |trial: &Trial, state: CheckState, head: &str| {
		let pull = pull_request(state, head);
		change(trial.engine.as_ref().unwrap(), move |state| {
			state.note_checks(task, &pull);
		});
	};
	let another: String = "3".repeat(40);
	git_in(&copy, &["add", "."]);
	git_in(&copy, &["commit", "-qm", "print"]);
	let head = Program::new("git")
		.args(["rev-parse", "HEAD"])
		.current_dir(&copy)
		.output();
	let head = String::from_utf8(head.unwrap().stdout)
		.unwrap()
		.trim()
		.to_owned();
	let agent = trial.seen.agents.mine[0].id;
	let escaped = |trial: &Trial| -> Vec<(SpecialistId, TaskId, String)> {
		let escapes = trial.escapes().into_iter();
		escapes
			.map(|it| (it.agent, it.task, it.proof.what))
			.collect()
	};

	// They looked at something that is not what is here.
	told(&trial, CheckState::Failed, &another);
	std::thread::sleep(std::time::Duration::from_millis(500));
	assert!(escaped(&trial).is_empty());

	told(&trial, CheckState::Failed, &head);
	wait("what got away", || !escaped(&trial).is_empty());
	assert_eq!(escaped(&trial), [(agent, task, "test".to_owned())]);
	// Another commit mended it, so it was true.
	told(&trial, CheckState::Passed, &another);
	assert_eq!(escaped(&trial).len(), 1);
	// The same one passes now.
	told(&trial, CheckState::Passed, &head);
	assert!(escaped(&trial).is_empty());
}
