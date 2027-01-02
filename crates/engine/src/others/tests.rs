//! Adding a project of others, with a script in the place of `gh` and a folder in the place of its
//! address.

use std::{
	fs,
	path::PathBuf,
	sync::{Arc, mpsc},
	time::{Duration, Instant},
};

use async_channel::Receiver;

use super::{AddStep, AddTrouble, Adding, OfferId, OthersCommand, Stage, Theirs, Unfit};
use crate::{
	Command, Engine, Origin, Update, World,
	engine::{Message, State},
	forge::{GitHub, slug},
	project::testing::{Folder, git_in},
};

const GH: &str = r#"here=$(dirname "$0")
printf '%s\n' "$*" >>"$here/asked"
missing() { echo 'gh: Not Found (HTTP 404)' >&2; exit 1; }
case "$*" in
	*"-X POST"*/forks*) cat >/dev/null; echo > "$here/forked"; echo '{"full_name":"ada/trazos"}' ;;
	*"-X POST"*/pulls*) cat >"$here/pull"; echo '{"number":31,"html_url":"https://github.com/Trazos/trazos/pull/31"}' ;;
	*"-X POST"*/issues/31/comments*) cat >"$here/comment"; echo '{"html_url":"https://github.com/Trazos/trazos/pull/31#1"}' ;;
	*"-X POST"*) exit 1 ;;
	*repos/ada/trazos/branches/*)
		branch=$(echo "$*" | sed 's,.*/branches/,,; s,%2F,/,g')
		at=$(git --git-dir "$here/ada/trazos" rev-parse -q --verify "refs/heads/$branch") || missing
		printf '{"protected":false,"commit":{"sha":"%s"}}' "$at" ;;
	*repos/ada/trazos*)
		[ -e "$here/forked" ] || missing
		echo '{"full_name":"ada/trazos","default_branch":"main","private":false,"size":1,"parent":{"full_name":"Trazos/trazos"}}' ;;
	*viewer*) cat "$here/status" ;;
	*headRefName*) echo '{"data":{"repository":{"pullRequests":{"nodes":[]}}}}' ;;
	*" user") echo '{"login":"ada","id":7,"name":"Ada","email":null}' ;;
	*contents/CONTRIBUTING.md*) echo '{"content":"VXNlIGBnaXQgY29tbWl0IC1zYC4K"}' ;;
	*trazos/contents/) echo '[{"type":"file","name":"CONTRIBUTING.md"}]' ;;
	*contents/*) echo '[]' ;;
	*pulls?state=closed*) echo '[]' ;;
	*) cat "$here/listing" ;;
esac
"#;

pub(crate) struct Trial {
	pub folder: Folder,
	pub engine: Engine,
	pub updates: Receiver<Update>,
	pub world: Arc<World>,
	adding: Option<Arc<Adding>>,
}

impl Trial {
	pub fn new(more: &str) -> Self {
		let folder = Folder::new();
		folder.write("gh", GH);
		let listing =
			r#"{"full_name":"Trazos/trazos","default_branch":"main","private":false,"size":1"#;
		folder.write("listing", format!("{listing}{more}}}"));
		folder.write("theirs/leeme.txt", "uno\n");
		let theirs = folder.path().join("theirs");
		for args in [
			&["init", "-q", "-b", "main"][..],
			&["add", "."],
			&["commit", "-q", "-m", "start"],
		] {
			git_in(&theirs, args);
		}
		git_in(folder.path(), &["init", "-q", "--bare", "ada/trazos"]);
		let instead = |place: &str, of: &str| {
			let place = folder.path().join(place);
			format!(
				"[url \"{}\"]\n\tinsteadOf = https://github.com/{of}\n",
				place.display()
			)
		};
		folder.write(
			"person.gitconfig",
			instead("theirs", "Trazos/trazos") + &instead("ada/trazos", "ada/trazos"),
		);
		let (engine, updates) = open(&folder);
		Self {
			folder,
			engine,
			updates,
			world: Arc::default(),
			adding: None,
		}
	}

	fn add(&self, copy: bool) {
		let project = slug("trazos/Trazos").unwrap();
		let command = OthersCommand::Add { project, copy };
		self.engine.send(Command::Others(command));
	}

	fn answer(&self, offer: OfferId, yes: bool) {
		let command = OthersCommand::Answer { offer, yes };
		self.engine.send(Command::Others(command));
	}

	fn until(&mut self, what: &str, is_it: impl Fn(&Stage) -> bool) -> Stage {
		let start = Instant::now();
		loop {
			if let Some(adding) = &self.adding
				&& is_it(&adding.stage)
			{
				return adding.stage.clone();
			}
			match self.updates.try_recv() {
				Ok(Update::World(world)) => self.world = world,
				Ok(Update::Adding(adding)) => self.adding = Some(adding),
				Ok(_) => {}
				Err(_) => {
					let late = start.elapsed() > Duration::from_secs(30);
					assert!(!late, "{what} did not come: {:?}", self.adding);
					std::thread::sleep(Duration::from_millis(5));
				}
			}
		}
	}

	fn asks(&mut self) -> OfferId {
		match self.until("the question", |stage| matches!(stage, Stage::Asks(_))) {
			Stage::Asks(offer) => offer,
			_ => unreachable!(),
		}
	}

	fn theirs(&self) -> Option<Theirs> {
		let (sender, receiver) = mpsc::channel();
		let id = self.world.projects[0].id;
		apply(&self.engine, move |state| {
			sender.send(state.theirs(id).cloned()).unwrap();
		});
		receiver.recv().unwrap()
	}

	fn place(&self) -> PathBuf {
		self.folder.path().join("data/others/trazos/trazos")
	}

	/// It is here, and there is no copy of it in the account of the person.
	pub fn added() -> Self {
		let mut trial = Self::new("");
		trial.add(false);
		trial.until("the project", |stage| matches!(stage, Stage::Added(_)));
		trial
	}

	pub fn posted(&self) -> usize {
		let asked = fs::read_to_string(self.folder.path().join("asked")).unwrap_or_default();
		asked.matches("-X POST").count()
	}
}

fn open(folder: &Folder) -> (Engine, Receiver<Update>) {
	let data = folder.path().join("data/astreo.db");
	let opened = || {
		// The one before may still be leaving it.
		std::thread::sleep(Duration::from_millis(5));
		Engine::open(&data).ok()
	};
	let (engine, updates) = std::iter::repeat_with(opened)
		.take(2000)
		.flatten()
		.next()
		.unwrap();
	let script = folder.path().join("gh");
	apply(&engine, move |state| {
		state.pulls.github = GitHub::fake(&script)
	});
	(engine, updates)
}

pub(crate) fn apply(engine: &Engine, change: impl FnOnce(&mut State) + Send + 'static) {
	let change = Message::Apply(Box::new(change));
	engine.inbox.try_send(change).unwrap();
}

#[test]
fn its_copy_waits_for_a_yes_and_then_it_is_here_with_its_steps() {
	let mut trial = Trial::new("");
	trial.add(true);
	let offer = trial.asks();
	assert_eq!(
		trial.adding.as_ref().unwrap().account.as_deref(),
		Some("ada")
	);
	trial.answer(OfferId(offer.0 + 1), true);
	trial.add(true);
	let again = {
		trial.adding = None;
		trial.asks()
	};
	assert_ne!(again, offer, "each question is another");
	trial.answer(offer, true);
	assert_eq!(trial.posted(), 0);
	assert!(!trial.place().exists());

	trial.answer(again, true);
	trial.until("the project", |stage| matches!(stage, Stage::Added(_)));
	assert_eq!(trial.posted(), 1);
	let steps: Vec<_> = trial
		.adding
		.as_ref()
		.unwrap()
		.took
		.iter()
		.map(|it| it.step)
		.collect();
	assert_eq!(steps, [AddStep::Copy, AddStep::Bring, AddStep::Read]);
	let project = trial.world.projects[0].clone();
	assert_eq!((&*project.name, project.origin), ("trazos", Origin::Others));
	assert_eq!(project.path, trial.place());
	assert!(trial.place().join("leeme.txt").is_file());
	let theirs = trial.theirs().unwrap();
	assert_eq!(theirs.copy, slug("ada/trazos"));
	assert!(theirs.rules.sign_off);

	// Another day it is known, and nothing is asked again.
	let folder = trial.folder;
	drop(trial.engine);
	let (engine, updates) = open(&folder);
	let mut trial = Trial {
		folder,
		engine,
		updates,
		world: Arc::default(),
		adding: None,
	};
	trial.add(true);
	trial.until("the project", |stage| matches!(stage, Stage::Added(_)));
	assert_eq!(trial.posted(), 1);
	assert_eq!(trial.theirs().unwrap(), theirs);
}

#[test]
fn with_a_no_nothing_is_made_anywhere() {
	let mut trial = Trial::new("");
	trial.add(true);
	let offer = trial.asks();
	trial.answer(offer, false);
	trial.until("the end", |stage| *stage == Stage::Left);
	trial.answer(offer, true);
	assert_eq!(trial.adding.as_ref().unwrap().stage, Stage::Left);
	assert_eq!(trial.posted(), 0);
	assert!(!trial.place().exists());
}

#[test]
fn what_takes_no_changes_is_not_copied() {
	for (more, unfit) in [
		(r#","private":true"#, Unfit::Private),
		(r#","archived":true"#, Unfit::Archived),
		(r#","permissions":{"push":true}"#, Unfit::Own),
	] {
		let mut trial = Trial::new(more);
		trial.add(true);
		let end = trial.until("the end", |stage| matches!(stage, Stage::Failed(_)));
		assert_eq!(end, Stage::Failed(AddTrouble::Unfit(unfit)));
		assert_eq!(trial.posted(), 0);
	}
}

#[test]
fn the_yes_of_before_astreo_was_closed_is_for_nothing_of_after() {
	let first = || super::Others::default().next_offer();
	assert_ne!(first(), first());
}
