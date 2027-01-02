//! What goes to a project of others, and that nothing does before its yes.

use std::{
	fs,
	path::PathBuf,
	sync::Arc,
	time::{Duration, Instant},
};

use super::{REVIEW, STATUS, may_open_alone};
use crate::{
	Agent, Command, Offer, Permissions, Pull, PullCommand, Repository, Settings, Start, TaskId,
	Trouble, Unsaid, Update,
	others::tests::{Trial, apply, user},
	project::testing::git_in,
};

const NOREPLY: &str = "7+ada@users.noreply.github.com";

struct Sending {
	trial: Trial,
	task: TaskId,
	copy: PathBuf,
	branch: String,
	pull: Arc<Pull>,
}

impl Sending {
	/// A task with a change in a project of others that was just added.
	fn new() -> Self {
		let trial = Trial::added();
		trial.folder.write("status", STATUS);
		let data = trial.folder.path().join("data");
		let place = data.join("others/trazos/trazos");
		// The person's own address, which they do not show there.
		git_in(&place, &["config", "user.name", "Ada L."]);
		git_in(&place, &["config", "user.email", "ada@home.example"]);
		let project = trial.world.projects[0].id;
		apply(&trial.engine, move |state| {
			state.make_task(project, "Fix the date".into(), Agent::Claude);
		});
		let copy = Repository::open(&place, &data.join("copies"))
			.unwrap()
			.create("Fix the date", Start::DefaultBranch)
			.unwrap();
		let mut sending = Self {
			trial,
			task: TaskId(0),
			copy: copy.folder.clone(),
			branch: copy.branch.clone(),
			pull: Arc::default(),
		};
		sending.until("the task", |it| it.trial.world.tasks().next().is_some());
		sending.task = sending.trial.world.tasks().next().unwrap().id;
		let task = sending.task;
		apply(&sending.trial.engine, move |state| {
			state.put_copy(task, copy);
		});
		sending.write("fecha.txt", "hoy\n");
		sending
	}

	fn write(&self, name: &str, text: &str) {
		fs::write(self.copy.join(name), text).unwrap();
	}

	/// What its agent would leave for them.
	fn hand_in(&self, text: &str) {
		let private = format!("data/tasks/{}/pull.md", self.task.0);
		self.trial.folder.write(&private, text);
	}

	fn pull(&self, command: PullCommand) {
		self.trial.engine.send(Command::Pull(command));
	}

	fn until(&mut self, what: &str, is_it: impl Fn(&Self) -> bool) {
		let start = Instant::now();
		while !is_it(self) {
			match self.trial.updates.try_recv() {
				Ok(Update::World(world)) => self.trial.world = world,
				Ok(Update::Pull(_, pull)) => self.pull = pull,
				Ok(Update::Failed(failure)) => panic!("{failure:?}"),
				Ok(_) => {}
				Err(_) => {
					let late = start.elapsed() > Duration::from_secs(30);
					assert!(!late, "{what} did not come: {:?}", self.pull);
					std::thread::sleep(Duration::from_millis(5));
				}
			}
		}
	}

	/// What it says the next time that it rests.
	fn after(&mut self, command: PullCommand) -> Arc<Pull> {
		self.pull(command);
		self.until("it to begin", |it| it.pull.step.is_some());
		self.until("it to end", |it| it.pull.step.is_none());
		self.pull.clone()
	}

	fn offer(&mut self) -> Arc<Offer> {
		let said = self.after(PullCommand::Send(self.task));
		assert_eq!(said.trouble, None);
		said.offer.clone().unwrap()
	}

	fn yes(&self, offer: &Offer, body: &str) -> PullCommand {
		PullCommand::SendOffer {
			task: self.task,
			offer: offer.id,
			title: offer.title.clone(),
			body: body.into(),
		}
	}

	/// What the copy in the account of the person has.
	fn arrived(&self, args: &[&str]) -> String {
		let output = std::process::Command::new("git")
			.arg("--git-dir")
			.arg(self.trial.folder.path().join("ada/trazos"))
			.args(args)
			.output()
			.unwrap();
		String::from_utf8(output.stdout).unwrap()
	}

	fn nothing_left(&self) -> bool {
		self.trial.posted() == 0 && self.arrived(&["for-each-ref"]).is_empty()
	}

	fn posted(&self, what: &str) -> String {
		fs::read_to_string(self.trial.folder.path().join(what)).unwrap_or_default()
	}
}

#[test]
fn nothing_leaves_before_a_yes_to_exactly_that() {
	let mut it = Sending::new();
	it.hand_in("# Use the local date\n\nIt was the one of London.\n");
	let first = it.offer();
	assert!(it.nothing_left());
	let to = (first.to.to_string(), first.from.to_string());
	assert_eq!(to, ("Trazos/trazos".into(), "ada/trazos".into()));
	assert!(first.makes_copy && first.adds_to.is_none());
	assert_eq!((&*first.name, &*first.email), ("Ada L", NOREPLY));
	assert_eq!(first.title, "Use the local date");
	assert!(
		first.body.starts_with("It was the one of London.") && first.body.contains("AI agent"),
		"{}",
		first.body
	);
	let signed = format!("Signed-off-by: Ada L <{NOREPLY}>");
	assert!(first.message().contains(&signed), "{}", first.message());
	let files: Vec<_> = first.changes().files.iter().map(|it| &*it.path).collect();
	assert_eq!(files, ["fecha.txt"]);

	// The copy is not what they saw any more, and the words that they wrote are kept.
	it.write("otra.txt", "more\n");
	let changed = it.after(it.yes(&first, "My words"));
	assert_eq!(changed.trouble, Some(Trouble::Changed));
	let second = changed.offer.clone().unwrap();
	assert!(second.id != first.id && second.body == "My words");
	assert_eq!(second.changes().files.len(), 2);
	assert!(it.nothing_left());
	// The old yes is for nothing.
	it.pull(it.yes(&first, "My words"));
	it.pull(PullCommand::LeaveOffer(it.task));
	it.until("the no", |it| it.pull.offer.is_none());
	it.pull(it.yes(&second, "My words"));
	let third = it.offer();
	assert!(it.nothing_left());

	let sent = it.after(it.yes(&third, "My words"));
	assert_eq!((&sent.trouble, &sent.offer), (&None, &None));
	assert_eq!(sent.opened.as_ref().unwrap().number, 31);
	let log = it.arrived(&["log", "--format=%an <%ae> %cn <%ce>|%s|%b", &it.branch]);
	let (made, before) = log.split_once("\n\n").unwrap_or((&log, ""));
	assert_eq!(
		made.trim(),
		format!("Ada L <{NOREPLY}> Ada L <{NOREPLY}>|Use the local date|{signed}")
	);
	assert!(
		before.contains("start") && before.lines().count() == 1,
		"{log}"
	);
	let asked: serde_json::Value = serde_json::from_str(&it.posted("pull")).unwrap();
	assert_eq!(asked["body"], "My words");
	assert_eq!(asked["head"], format!("ada:{}", it.branch));
	// The copy, and the pull request.
	assert_eq!(it.trial.posted(), 2);
}

#[test]
fn what_they_say_is_answered_only_with_another_yes() {
	let mut it = Sending::new();
	let offer = it.offer();
	it.after(it.yes(&offer, "My words"));
	// The recorded one has a comment that nobody answered.
	it.until("what they said", |it| {
		let world = &it.trial.world;
		world
			.tasks()
			.next()
			.is_some_and(|task| task.state == REVIEW)
	});
	it.write("otra.txt", "more\n");
	it.hand_in("# Nothing\n\nYou are right, it is done.\n");
	let offer = it.offer();
	assert_eq!(offer.adds_to, Some(31));
	assert!(!offer.makes_copy);
	assert_eq!(offer.body, "You are right, it is done.");
	let files: Vec<_> = offer.changes().files.iter().map(|it| &*it.path).collect();
	assert_eq!(files, ["otra.txt"], "only what came after");
	assert_eq!(it.trial.posted(), 2);

	let body = offer.body.clone();
	let sent = it.after(it.yes(&offer, &body));
	assert_eq!(sent.trouble, None);
	assert!(it.posted("comment").contains("You are right"));
	assert_eq!(it.trial.posted(), 3);
	let commits = it.arrived(&["rev-list", "--count", &it.branch]);
	assert_eq!(commits.trim(), "3");
	it.until("it to wait for them", |it| {
		let read = it.pull.opened.as_ref().and_then(|it| it.read.clone());
		read.is_some_and(|read| read.to_answer.is_empty())
	});

	// Somebody of them adds to the branch of the person, and it is not lost.
	let theirs = it.trial.folder.path().join("of-them");
	let fork = it.trial.folder.path().join("ada/trazos");
	let at = |path: &std::path::Path| path.to_str().unwrap().to_owned();
	let clone = ["clone", "-q", "-b", &it.branch, &at(&fork), &at(&theirs)];
	git_in(it.trial.folder.path(), &clone);
	fs::write(theirs.join("suyo.txt"), "theirs\n").unwrap();
	git_in(&theirs, &["add", "."]);
	git_in(&theirs, &["commit", "-q", "-m", "Theirs"]);
	git_in(&theirs, &["push", "-q", "origin", &it.branch]);
	it.write("otra.txt", "more and more\n");
	let offer = it.offer();
	assert!(it.copy.join("suyo.txt").is_file());
	let files: Vec<_> = offer.changes().files.iter().map(|it| &*it.path).collect();
	assert_eq!(files, ["otra.txt"]);
	it.after(it.yes(&offer, ""));
	let log = it.arrived(&["log", "--format=%s", &it.branch]);
	assert_eq!(log.lines().nth(1), Some("Theirs"), "{log}");
	assert_eq!(it.trial.posted(), 3, "an empty answer is not one");
}

#[test]
fn what_says_who_the_person_is_or_hides_is_seen_before() {
	let mut it = Sending::new();
	let key = format!("{}{}", "ghp_", "a8Kq2LmZ7xWc4VtB9nRy3PdF6gHjS5uE1oTi");
	it.write("fecha.txt", &format!("TOKEN={key}\n"));
	let secret = |file: &str| Some(Trouble::Secret { file: file.into() });
	let said = it.after(PullCommand::Send(it.task));
	assert_eq!((&said.trouble, &said.offer), (&secret("fecha.txt"), &None));

	let home = std::env::var("HOME").unwrap();
	it.write("fecha.txt", &format!("at {home}/code/x.js:3\n"));
	let said = it.after(PullCommand::Send(it.task));
	let file = "fecha.txt".into();
	assert_eq!(said.trouble, Some(Trouble::Private { file }));

	it.write("fecha.txt", "if admin\u{202e} {\n");
	std::os::unix::fs::symlink("/etc/hosts", it.copy.join("link")).unwrap();
	let offer = it.offer();
	let mut unsaid = offer.unsaid().to_vec();
	unsaid.sort_by(|one, other| one.0.cmp(&other.0));
	assert_eq!(
		unsaid,
		[
			("fecha.txt".into(), Unsaid::Letters),
			("link".into(), Unsaid::Link)
		]
	);
	// Nor in the words.
	let said = it.after(it.yes(&offer, &format!("with {key}")));
	assert_eq!(said.trouble, secret(""));
	let mut titled = Offer::clone(&offer);
	titled.title = format!("with {key}");
	let said = it.after(it.yes(&titled, "My words"));
	assert_eq!(said.trouble, secret(""));
	assert!(it.nothing_left());
}

#[test]
fn a_yes_is_for_the_account_and_the_address_that_were_told() {
	let mut it = Sending::new();
	let first = it.offer();
	// Another one that they show there too.
	let old = "ada@users.noreply.github.com";
	git_in(&it.copy, &["config", "user.email", old]);
	let said = it.after(it.yes(&first, "My words"));
	assert_eq!(said.trouble, Some(Trouble::Changed));
	let second = said.offer.clone().unwrap();
	assert_eq!(second.email, old);

	it.trial.folder.write("user", user("bea"));
	let said = it.after(it.yes(&second, "My words"));
	assert_eq!(said.trouble, Some(Trouble::Changed));
	assert_eq!(said.offer.clone().unwrap().from.owner, "bea");
	assert!(it.nothing_left());
}

#[test]
fn a_branch_of_the_person_with_the_same_name_stays_as_it_is() {
	let mut it = Sending::new();
	let place = it.trial.folder.path().to_owned();
	it.trial.folder.write("forked", "");
	let fork = place.join("ada/trazos");
	let to = format!("main:refs/heads/{}", it.branch);
	git_in(
		&place.join("theirs"),
		&["push", "-q", fork.to_str().unwrap(), &to],
	);
	let before = it.arrived(&["rev-parse", &it.branch]);
	let offer = it.offer();
	let other = format!("{}-2", it.branch);
	assert_eq!((offer.makes_copy, &offer.branch), (false, &other));
	let sent = it.after(it.yes(&offer, "My words"));
	assert_eq!(sent.trouble, None);
	assert_eq!(it.arrived(&["rev-parse", &it.branch]), before);
	assert_eq!(it.arrived(&["rev-list", "--count", &other]).trim(), "2");

	// What comes after goes with it.
	it.write("otra.txt", "more\n");
	assert_eq!(it.offer().branch, other);
}

#[test]
fn letting_it_open_alone_is_not_for_projects_of_others() {
	let mut it = Sending::new();
	let data = it.trial.folder.path().join("data");
	crate::desk::tests::use_fake_agent(&it.trial.engine, data);
	it.trial.engine.send(Command::ChangeSettings {
		was: Arc::default(),
		to: Settings {
			permissions: Permissions {
				opens_pull: true,
				..Permissions::default()
			},
			..Settings::default()
		},
	});
	for (text, ends) in [("print the recipes", 1), ("and the photos", 2)] {
		let (task, text) = (it.task, text.into());
		it.trial.engine.send(Command::Say { task, text });
		let asked = it.trial.folder.path().join("data/account/asked");
		it.until("its end", |it| {
			let asked = fs::read_to_string(&asked).unwrap_or_default();
			let task = it.trial.world.tasks().next().unwrap();
			asked.matches("does not tell what you changed").count() == ends && task.state == REVIEW
		});
	}
	it.until("it to be decided", |it| {
		!may_open_alone(&it.trial.engine, it.task)
	});
	it.until("what was told", |it| it.trial.updates.is_empty());
	assert_eq!(*it.pull, Pull::default());
	assert!(it.nothing_left());
}
