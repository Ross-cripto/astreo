//! Adding a project of others, with a script in the place of `gh` and a folder in the place of its
//! address.

use std::{
	fs,
	path::{Path, PathBuf},
	sync::{Arc, mpsc},
	time::{Duration, Instant},
};

use async_channel::Receiver;

use super::{AddStep, AddTrouble, Adding, Fork, OthersCommand, Stage, Theirs, Unfit};
use crate::{
	Command, Engine, Origin, Update, World,
	engine::{Message, State},
	forge::{GitHub, slug},
	project::testing::{Folder, git_in},
};

const GH: &str = r#"here=$(dirname "$0")
printf '%s\n' "$*" >>"$here/asked"
while [ -e "$here/hold" ]; do sleep 0.02; done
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
	*repos/bea/*) missing ;;
	*viewer*) cat "$here/status" ;;
	*headRefName*) echo '{"data":{"repository":{"pullRequests":{"nodes":[]}}}}' ;;
	*" user") cat "$here/user" ;;
	*search/repositories*) printf '{"items":[%s]}' "$(cat "$here/listing")" ;;
	*/timeline*) echo '[]' ;;
	*trazos/issues\?*) printf '[%s]' "$(cat "$here/issue")" ;;
	*trazos/issues/*) cat "$here/issue" ;;
	*contents/CONTRIBUTING.md*) echo '{"content":"VXNlIGBnaXQgY29tbWl0IC1zYC4K"}' ;;
	*trazos/contents/) echo '[{"type":"file","name":"CONTRIBUTING.md"}]' ;;
	*contents/*) echo '[]' ;;
	*pulls?state=closed*) echo '[]' ;;
	*) cat "$here/listing" ;;
esac
"#;

/// What `gh` says of who is signed in.
pub(crate) fn user(login: &str) -> String {
	format!(r#"{{"login":"{login}","id":7,"name":"Ada","email":null}}"#)
}

/// A project of others in a folder, with what tells about it and where the copy of Ada goes.
pub(crate) fn lay_out(place: &Path, more: &str) {
	let write = |path: &str, text: &str| fs::write(place.join(path), text).unwrap();
	write("gh", GH);
	write("user", &user("ada"));
	let listing =
		r#"{"full_name":"Trazos/trazos","default_branch":"main","private":false,"size":1"#;
	write("listing", &format!("{listing}{more}}}"));
	let theirs = place.join("theirs");
	fs::create_dir(&theirs).unwrap();
	write("theirs/leeme.txt", "uno\n");
	for args in [
		&["init", "-q", "-b", "main"][..],
		&["add", "."],
		&["commit", "-q", "-m", "start"],
	] {
		git_in(&theirs, args);
	}
	git_in(place, &["init", "-q", "--bare", "ada/trazos"]);
	let instead = |at: &str, of: &str| {
		let at = place.join(at);
		format!(
			"[url \"{}\"]\n\tinsteadOf = https://github.com/{of}\n",
			at.display()
		)
	};
	write(
		"person.gitconfig",
		&(instead("theirs", "Trazos/trazos") + &instead("ada/trazos", "ada/trazos")),
	);
}

/// How many times something was written there.
pub(crate) fn posted(place: &Path) -> usize {
	let asked = fs::read_to_string(place.join("asked")).unwrap_or_default();
	asked.matches("-X POST").count()
}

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
		lay_out(folder.path(), more);
		let (engine, updates) = open(&folder);
		Self {
			folder,
			engine,
			updates,
			world: Arc::default(),
			adding: None,
		}
	}

	fn add(&self, fork: Fork) {
		let project = slug("trazos/Trazos").unwrap();
		let command = OthersCommand::Add { project, fork };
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

	fn ends(&mut self, what: &str) -> Stage {
		self.adding = None;
		self.until(what, |stage| {
			matches!(stage, Stage::Added(_) | Stage::Failed(_))
		})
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
		trial.add(Fork::Not);
		trial.until("the project", |stage| matches!(stage, Stage::Added(_)));
		trial
	}

	pub fn posted(&self) -> usize {
		posted(self.folder.path())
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
fn its_copy_is_only_made_in_the_account_of_the_yes_and_then_it_is_here_with_its_steps() {
	let mut trial = Trial::new("");
	// Nobody said yes to one, and then only to one in another account.
	for fork in [Fork::Known, Fork::In("eve".into())] {
		trial.add(fork);
		assert_eq!(trial.ends("a no"), Stage::Failed(AddTrouble::NoCopy));
		assert_eq!(trial.posted(), 0);
		assert!(!trial.place().exists());
	}

	let ada = Fork::In("ada".into());
	trial.add(ada.clone());
	assert!(matches!(trial.ends("the project"), Stage::Added(_)));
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
	trial.add(ada);
	assert!(matches!(trial.ends("the project"), Stage::Added(_)));
	assert_eq!(trial.posted(), 1);
	assert_eq!(trial.theirs().unwrap(), theirs);
}

#[test]
fn what_takes_no_changes_is_not_copied() {
	for (more, unfit) in [
		(r#","private":true"#, Unfit::Private),
		(r#","archived":true"#, Unfit::Archived),
		(r#","permissions":{"push":true}"#, Unfit::Own),
	] {
		let mut trial = Trial::new(more);
		trial.add(Fork::In("ada".into()));
		assert_eq!(
			trial.ends("the end"),
			Stage::Failed(AddTrouble::Unfit(unfit))
		);
		assert_eq!(trial.posted(), 0);
	}
}

#[test]
fn the_yes_of_before_astreo_was_closed_is_for_nothing_of_after() {
	let first = || super::Others::default().next_offer();
	assert_ne!(first(), first());
}
