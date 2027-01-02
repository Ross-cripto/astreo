//! From a task to its pull request and to the day it closes, with a bare repository in the place
//! of GitHub and a script in the place of `gh`.

mod others;

use crate::testing::{PATIENCE, Patience};
use std::{
	fs,
	path::PathBuf,
	sync::Arc,
	time::{Duration, Instant},
};

use async_channel::Receiver;

use crate::{
	Agent, Board, Command, Conversation, Engine, Entry, Need, Permissions, Pull, PullCommand,
	Repository, Settings, Start, TaskId, TaskState, Update, World,
	agents::proof::files_of,
	engine::Message,
	forge::{GitHub, State},
	project::testing::{Folder, git_in},
};

const STATUS: &str = include_str!("../forge/recorded/draft.json");
const MERGED: &str = include_str!("../forge/recorded/merged.json");
const MERGED_AT: &str = "2026-12-30T14:55:24Z";

const GH: &str = r#"here=$(dirname "$0")
printf '%s\n' "$*" >>"$here/asked"
case "$*" in
	*"-X POST"*) cat >"$here/posted"; echo '{"number":31,"html_url":"https://github.com/cli/cli/pull/31"}' ;;
	*/branches/*) echo 'gh: Branch not found (HTTP 404)' >&2; exit 1 ;;
	*viewer*) cat "$here/status" ;;
	*headRefName*) echo '{"data":{"repository":{"pullRequests":{"nodes":[]}}}}' ;;
	*) echo '{"full_name":"cli/cli","default_branch":"main","permissions":{"push":true}}' ;;
esac
"#;

struct Trial {
	folder: Folder,
	engine: Option<Engine>,
	updates: Receiver<Update>,
	world: Arc<World>,
	pull: Arc<Pull>,
	board: Arc<Board>,
	branch: String,
}

impl Trial {
	/// A task with a copy that has a change, in a project whose remote is the bare repository.
	fn new() -> Self {
		let folder = Folder::new();
		let path = folder.path().to_owned();
		folder.write("gh", GH);
		folder.write("status", STATUS);
		git_in(&path, &["init", "-q", "--bare", "server.git"]);
		// What ssh would do with the server, here.
		folder.write(
			"ssh",
			format!(
				"case \"$2\" in *upload-pack*) does=upload-pack ;; *) does=receive-pack ;; esac\n\
				exec git $does '{}/server.git'\n",
				path.display()
			),
		);
		fs::create_dir(path.join("project")).unwrap();
		let project = path.join("project");
		folder.write("project/a.txt", "one\n");
		folder.write(
			"person.gitconfig",
			format!(
				"[core]\n\tsshCommand = sh '{}/ssh'\n[ssh]\n\tvariant = simple\n",
				path.display()
			),
		);
		for args in [
			&["init", "-q", "-b", "main"][..],
			&["config", "user.name", "Ada"],
			&["config", "user.email", "ada@example.com"],
			&["config", "core.sshCommand", "touch stolen; false"],
			&["remote", "add", "origin", "git@github.com:cli/cli.git"],
			&["add", "."],
			&["commit", "-q", "-m", "start"],
		] {
			git_in(&project, args);
		}
		let (engine, updates) = Engine::open(&path.join("data/astreo.db")).unwrap();
		let mut trial = Self {
			folder,
			engine: Some(engine),
			updates,
			world: Arc::default(),
			pull: Arc::default(),
			board: Arc::default(),
			branch: String::new(),
		};
		trial.use_fake_gh();
		trial.send(Command::AddProject {
			path: project.clone(),
		});
		trial.until("the project", |it| !it.world.projects.is_empty());
		let id = trial.world.projects[0].id;
		trial.apply(move |state| state.make_task(id, "Export to PDF".into(), Agent::Claude));
		trial.until("the task", |it| it.world.tasks().next().is_some());

		let copies = path.join("data/copies");
		let copy = Repository::open(&project, &copies)
			.unwrap()
			.create("Export to PDF", Start::DefaultBranch)
			.unwrap();
		fs::write(copy.folder.join("pdf.txt"), "a page\n").unwrap();
		trial.branch = copy.branch.clone();
		let task = trial.task();
		trial.apply(move |state| {
			state.put_copy(task, copy);
			let said = Entry::Agent {
				text: "Added the export.".into(),
			};
			state.data.conversations.insert(
				task,
				Arc::new(Conversation {
					entries: vec![Arc::new(said)],
					..Conversation::default()
				}),
			);
		});
		trial
	}

	fn use_fake_agent(&self) {
		let data = self.folder.path().join("data");
		crate::desk::tests::use_fake_agent(self.engine.as_ref().unwrap(), data);
	}

	fn let_it_open(&self, opens_pull: bool) {
		self.send(Command::ChangeSettings {
			was: Arc::default(),
			to: Settings {
				permissions: Permissions {
					opens_pull,
					..Permissions::default()
				},
				..Settings::default()
			},
		});
	}

	fn say(&self, text: &str) {
		let (task, text) = (self.task(), text.into());
		self.send(Command::Say { task, text });
	}

	fn use_fake_gh(&self) {
		let script = self.folder.path().join("gh");
		self.apply(move |state| state.pulls.github = GitHub::fake(&script));
	}

	fn apply(&self, change: impl FnOnce(&mut crate::engine::State) + Send + 'static) {
		let inbox = &self.engine.as_ref().unwrap().inbox;
		inbox.try_send(Message::Apply(Box::new(change))).unwrap();
	}

	/// What the engine knows, once it does.
	fn ask<T: Send + 'static>(
		&self,
		what: impl Fn(&crate::engine::State) -> Option<T> + Send + Clone + 'static,
	) -> T {
		let start = Instant::now();
		loop {
			let (tell, told) = std::sync::mpsc::channel();
			let what = what.clone();
			self.apply(move |state| _ = tell.send(what(state)));
			if let Some(told) = told.recv().unwrap() {
				return told;
			}
			assert!(
				start.elapsed() < PATIENCE,
				"what was asked of the engine did not come"
			);
			std::thread::sleep(Duration::from_millis(20));
		}
	}

	fn send(&self, command: Command) {
		self.engine.as_ref().unwrap().send(command);
	}

	fn task(&self) -> TaskId {
		self.world.tasks().next().unwrap().id
	}

	fn state(&self) -> Option<TaskState> {
		self.world.tasks().next().map(|task| task.state.clone())
	}

	#[track_caller]
	fn until(&mut self, what: &str, is_it: impl Fn(&Self) -> bool) {
		let patience = Patience::new();
		while !is_it(self) {
			match self.updates.try_recv() {
				Ok(Update::World(world)) => self.world = world,
				Ok(Update::Pull(_, pull)) => self.pull = pull,
				Ok(Update::Board(board)) => self.board = board,
				Ok(Update::Failed(failure)) => panic!("{failure:?}"),
				Ok(_) => {}
				Err(_) => {
					patience.rest(format_args!("{what}: {:?} {:?}", self.pull, self.state()));
				}
			}
		}
	}

	fn server(&self, args: &[&str]) -> String {
		let output = std::process::Command::new("git")
			.arg("--git-dir")
			.arg(self.folder.path().join("server.git"))
			.args(args)
			.output()
			.unwrap();
		String::from_utf8(output.stdout).unwrap()
	}

	fn gh_was_asked(&self, what: &str) -> usize {
		let asked = fs::read_to_string(self.folder.path().join("asked")).unwrap_or_default();
		asked.matches(what).count()
	}

	/// Closes Astreo and opens it again.
	fn another_day(&mut self) {
		let task = self.task();
		let closing = self.engine.take().unwrap().close();
		let mut closing = std::pin::pin!(closing);
		let mut context = std::task::Context::from_waker(std::task::Waker::noop());
		while closing.as_mut().poll(&mut context).is_pending() {
			std::thread::sleep(Duration::from_millis(5));
		}
		let data = self.folder.path().join("data/astreo.db");
		let (engine, updates) = Engine::open(&data).unwrap();
		self.engine = Some(engine);
		self.updates = updates;
		self.world = Arc::default();
		self.pull = Arc::default();
		self.use_fake_gh();
		self.apply(move |state| state.follow_pull(task));
	}

	fn write_in_copy(&self, name: &str) {
		fs::write(self.copy().join(name), "more\n").unwrap();
	}

	fn copy(&self) -> PathBuf {
		let copies = self.folder.path().join("data/copies/project");
		fs::read_dir(copies)
			.unwrap()
			.map(|entry| entry.unwrap().path())
			.find(|path| path.is_dir())
			.unwrap()
	}
}

#[test]
fn seconds_that_are_no_date_are_none() {
	assert!(super::date(1_767_312_000).is_some());
	assert_eq!(super::date(u64::MAX), None);
	assert_eq!(super::date(i64::MAX as u64), None);
}

#[test]
fn one_press_commits_pushes_and_opens_and_the_next_one_only_pushes() {
	let mut trial = Trial::new();
	let task = trial.task();
	trial.send(Command::Pull(PullCommand::Send(task)));
	trial.until("the pull request", |it| {
		it.pull.opened.as_ref().is_some_and(|it| it.read.is_some()) || it.pull.trouble.is_some()
	});
	assert_eq!(trial.pull.trouble, None);
	let branch = trial.branch.clone();
	let log = trial.server(&["log", "--format=%an %s", &branch]);
	assert_eq!(log.lines().next(), Some("Ada Export to PDF"), "{log}");
	let posted = fs::read_to_string(trial.folder.path().join("posted")).unwrap();
	assert!(posted.contains("Added the export."), "{posted}");
	// The recorded one has a comment that nobody answered.
	trial.until("its turn", |it| {
		it.state() == Some(TaskState::Waiting(Need::Review { question: false }))
	});

	trial.write_in_copy("more.txt");
	trial.send(Command::OpenTask(task));
	trial.until("the new change", |it| it.pull.unsent);
	trial.send(Command::Pull(PullCommand::Send(task)));
	trial.until("it to be sent", |it| {
		!it.pull.unsent && it.pull.step.is_none()
	});
	let files = trial.server(&["ls-tree", "--name-only", &branch]);
	assert!(files.contains("more.txt"), "{files}");
	assert_eq!(trial.gh_was_asked("-X POST"), 1);
}

#[test]
fn it_is_followed_another_day_and_the_task_closes_once_it_has_been_merged_for_days() {
	let mut trial = Trial::new();
	let task = trial.task();
	trial.send(Command::Pull(PullCommand::Send(task)));
	trial.until("the pull request", |it| {
		it.pull.opened.as_ref().is_some_and(|it| it.read.is_some())
	});
	trial
		.folder
		.write("status", MERGED.replace(MERGED_AT, "2026-01-02T00:00:00Z"));
	let after = |was: u32, close_after_days| {
		let was = Settings {
			close_after_days: was,
			..Settings::default()
		};
		Command::ChangeSettings {
			was: was.into(),
			to: Settings {
				close_after_days,
				..Settings::default()
			},
		}
	};
	trial.send(after(3, 10_000));
	trial.another_day();
	trial.until("the merge", |it| {
		let opened = it.pull.opened.as_ref();
		let merged = opened.is_some_and(|it| matches!(it.state, State::Merged { .. }));
		merged && it.state() == Some(TaskState::Done)
	});
	// The moment of `2026-01-02T00:00:00Z`.
	let merged = std::time::UNIX_EPOCH + Duration::from_secs(1_767_312_000);
	trial.until("the day it closes", |it| {
		it.pull.closes == Some(crate::forge::closes_at(merged, 10_000))
	});
	// Fewer days count at once.
	trial.send(after(10_000, 3));
	trial.until("the task to close", |it| {
		!it.world.projects.is_empty() && it.state().is_none()
	});
	trial.send(Command::Board(crate::BoardCommand::Watch));
	trial.until("the closed one", |it| {
		it.board
			.closed
			.iter()
			.any(|closed| closed.task.id == task && closed.card.merged)
	});
	// One that the person wants back stays, and says no day.
	trial.send(Command::Board(crate::BoardCommand::Reopen(task)));
	trial.until("it back", |it| {
		it.state() == Some(TaskState::Done) && it.pull.closes.is_none()
	});
}

#[test]
fn one_that_was_closed_and_is_opened_again_is_followed_again() {
	let mut trial = Trial::new();
	let task = trial.task();
	let closed = STATUS.replacen(r#""state": "OPEN""#, r#""state": "CLOSED""#, 1);
	assert_ne!(closed, STATUS);
	let is = |closed| {
		move |it: &Trial| {
			let opened = it.pull.opened.as_ref();
			opened.is_some_and(|it| it.read.is_some() && (it.state == State::Closed) == closed)
		}
	};
	trial.send(Command::Pull(PullCommand::Send(task)));
	trial.until("the pull request", is(false));
	trial.folder.write("status", &closed);
	trial.send(Command::Pull(PullCommand::Refresh(task)));
	trial.until("it to be closed", is(true));
	// The person goes to the task.
	trial.folder.write("status", STATUS);
	trial.send(Command::OpenTask(task));
	trial.until("it to be open again", is(false));

	trial.folder.write("status", &closed);
	trial.send(Command::Pull(PullCommand::Refresh(task)));
	trial.until("it to be closed again", is(true));
	trial.folder.write("status", STATUS);
	trial.another_day();
	trial.until("it to be open another day", is(false));
}

#[test]
fn what_stops_it_is_told_and_nothing_reaches_the_server() {
	let mut trial = Trial::new();
	let script = trial.folder.path().join("none");
	trial.apply(move |state| state.pulls.github = GitHub::fake(&script));
	let task = trial.task();
	trial.send(Command::Pull(PullCommand::Send(task)));
	trial.until("the trouble", |it| it.pull.trouble.is_some());
	assert_eq!(trial.pull.step, None);
	assert_eq!(trial.server(&["for-each-ref"]), "");
}

#[test]
fn a_key_does_not_go_out_even_when_a_later_commit_takes_it_away() {
	let mut trial = Trial::new();
	let task = trial.task();
	// In pieces, so that nobody takes this file for one with a key.
	let key = format!(
		"TOKEN={}{}\n",
		"ghp_", "a8Kq2LmZ7xWc4VtB9nRy3PdF6gHjS5uE1oTi"
	);
	let copy = trial.copy();
	// The project says that it is no text.
	fs::write(copy.join(".gitattributes"), "*.txt -diff\n").unwrap();
	fs::write(copy.join("with key.txt"), &key).unwrap();
	let sent = |trial: &mut Trial| {
		trial.send(Command::Pull(PullCommand::Send(task)));
		trial.until("it to begin", |it| it.pull.step.is_some());
		trial.until("it to end", |it| it.pull.step.is_none());
		trial.pull.trouble.clone()
	};
	let trouble = Some(super::Trouble::Secret {
		file: "with key.txt".into(),
	});
	assert_eq!(sent(&mut trial), trouble);
	git_in(&copy, &["add", "."]);
	git_in(&copy, &["commit", "-q", "-m", "with it"]);
	git_in(&copy, &["branch", "other"]);
	fs::remove_file(copy.join("with key.txt")).unwrap();
	assert_eq!(sent(&mut trial), trouble);
	assert_eq!(trial.server(&["for-each-ref"]), "");

	// Nor in what a commit says, nor as the name of a file.
	let token = key.trim().trim_start_matches("TOKEN=");
	git_in(&copy, &["reset", "-q", "--hard", "main"]);
	git_in(&copy, &["commit", "-q", "--allow-empty", "-m", token]);
	let trouble = |file: String| Some(super::Trouble::Secret { file });
	assert_eq!(sent(&mut trial), trouble(String::new()));
	git_in(&copy, &["reset", "-q", "--hard", "main"]);
	let name = format!("{token}.txt");
	trial.write_in_copy(&name);
	assert_eq!(sent(&mut trial), trouble(name.clone()));
	assert_eq!(trial.server(&["for-each-ref"]), "");

	fs::rename(copy.join(name), copy.join("more.txt")).unwrap();
	assert_eq!(sent(&mut trial), None);
	assert!(trial.server(&["for-each-ref"]).contains(&trial.branch));
}

#[test]
fn what_is_sent_after_it_was_merged_goes_in_a_new_one() {
	let mut trial = Trial::new();
	let task = trial.task();
	let sent = |trial: &mut Trial| {
		trial.send(Command::Pull(PullCommand::Send(task)));
		trial.until("it to begin", |it| it.pull.step.is_some());
		trial.until("it to end", |it| it.pull.step.is_none());
		assert_eq!(trial.pull.trouble, None);
		trial.gh_was_asked("-X POST")
	};
	assert_eq!(sent(&mut trial), 1);
	// Nobody has looked since.
	trial.folder.write("status", MERGED);
	trial.write_in_copy("more.txt");
	assert_eq!(sent(&mut trial), 2);
}

#[test]
fn what_is_asked_while_it_is_being_sent_is_done_after() {
	let mut trial = Trial::new();
	trial.use_fake_agent();
	let task = trial.task();
	// Git notes there what it brings, and the agent can write there too.
	let theirs = trial.folder.path().join("theirs");
	fs::write(&theirs, "of the person\n").unwrap();
	let own = (trial.folder.path().join("project/.git/worktrees")).join(&trial.branch);
	std::os::unix::fs::symlink(&theirs, own.join("FETCH_HEAD")).unwrap();
	trial.send(Command::Pull(PullCommand::Send(task)));
	let text = "mend the checks".into();
	trial.send(Command::Pull(PullCommand::Mend { task, text }));
	let asked = trial.folder.path().join("data/account/asked");
	trial.until("its agent to be asked", |_| {
		let asked = fs::read_to_string(&asked).unwrap_or_default();
		asked.contains("mend the checks")
	});
	assert!(trial.server(&["for-each-ref"]).contains(&trial.branch));
	assert_eq!(fs::read_to_string(theirs).unwrap(), "of the person\n");
}

/// Whether the engine has still to say if a task opens one without the person. What it told before is
/// in the updates.
fn may_open_alone(engine: &Engine, task: TaskId) -> bool {
	let (say, said) = std::sync::mpsc::channel();
	crate::others::tests::apply(engine, move |state| {
		say.send(state.may_open_alone(task)).unwrap();
	});
	said.recv().unwrap()
}

const REVIEW: TaskState = TaskState::Waiting(Need::Review { question: false });

#[test]
fn a_task_that_ends_opens_its_pull_request_by_itself_if_the_person_lets_it() {
	let mut trial = Trial::new();
	trial.use_fake_agent();
	trial.say("print the recipes");
	trial.until("its end", |it| it.state() == Some(REVIEW));
	// Letting it is for what ends from then on.
	trial.let_it_open(true);
	trial.until("the press to be there", |it| it.pull.step.is_none());
	assert_eq!(trial.gh_was_asked("-X POST"), 0);

	trial.say("and the photos");
	trial.until("the pull request", |it| {
		it.pull.opened.as_ref().is_some_and(|it| it.read.is_some()) || it.pull.trouble.is_some()
	});
	assert_eq!(trial.pull.trouble, None);
	let branch = trial.branch.clone();
	let commits = |trial: &Trial| {
		trial
			.server(&["log", "--format=%s", &branch])
			.lines()
			.count()
	};
	let before = commits(&trial);

	// What comes later goes to the same one.
	trial.say("and the names");
	let start = Instant::now();
	while commits(&trial) == before {
		assert!(start.elapsed() < PATIENCE, "the new commit did not come");
		std::thread::sleep(Duration::from_millis(20));
	}
	trial.until("it to be sent", |it| it.pull.step.is_none());
	assert_eq!(trial.gh_was_asked("-X POST"), 1);
	assert_eq!(
		trial.gh_was_asked("/merge") + trial.gh_was_asked("pr merge"),
		0
	);
}

/// What goes out can't be taken back.
#[test]
fn only_what_the_guardrails_take_is_opened_without_the_person() {
	let mut trial = Trial::new();
	trial.use_fake_agent();
	trial.say("print the recipes");
	trial.until("its end", |it| it.state() == Some(REVIEW));
	let project = trial.world.projects[0].id;
	let look = r#"{"name":"mended","area":"tests","script":{"file":"look.sh","code":"[ -e mended.txt ] || { echo no; exit 1; }\n"}}"#;
	let proposal = crate::limits::Proposal::read(look).unwrap();
	trial.apply(move |state| {
		let scope = crate::limits::Scope::Project(project);
		state.keep_guardrail(proposal, scope, None, |_, _| {});
	});
	let number = trial.ask(|state| state.data.harnesses.softer.first().map(|it| it.number));
	trial.send(Command::AnswerSofter { number, yes: true });
	trial.ask(|state| state.data.harnesses.softer.is_empty().then_some(()));
	trial.let_it_open(true);

	let is_at_work = |it: &Trial| matches!(it.state(), Some(TaskState::Working { .. }));
	for said in ["and the photos", "LEARN nothing, it is well"] {
		trial.say(said);
		trial.until("it to begin", is_at_work);
		trial.until("its end", |it| it.state() == Some(REVIEW));
		std::thread::sleep(Duration::from_millis(200));
		assert_eq!(trial.server(&["for-each-ref"]), "", "{said}");
	}

	trial.folder.write("data/account/mends", "");
	trial.say("and the names");
	trial.until("the pull request", |it| {
		it.pull.opened.is_some() || it.pull.trouble.is_some()
	});
	assert_eq!(trial.pull.trouble, None);
	let sent = trial.server(&["ls-tree", "--name-only", &trial.branch]);
	assert!(sent.contains("mended.txt"), "{sent}");
}

#[test]
fn what_changed_since_it_was_looked_at_waits_for_the_person() {
	let mut trial = Trial::new();
	trial.use_fake_agent();
	trial.say("print the recipes");
	trial.until("its end", |it| it.state() == Some(REVIEW));
	let task = trial.task();
	let looked = trial.ask(move |state| Some(files_of(state.data.changes.get(&task)?)));
	trial.write_in_copy("later.txt");
	let alone = looked.clone();
	trial.apply(move |state| _ = state.send_alone(task, alone));
	trial.until("it to be looked at", |it| it.pull.step.is_some());
	trial.until("it to be left", |it| it.pull.step.is_none());
	assert_eq!(trial.server(&["for-each-ref"]), "");
	assert_eq!(trial.pull.trouble, None);

	fs::remove_file(trial.copy().join("later.txt")).unwrap();
	trial.apply(move |state| _ = state.send_alone(task, looked));
	trial.until("the pull request", |it| it.pull.opened.is_some());
}

#[test]
fn a_task_of_a_project_that_says_no_opens_nothing() {
	let mut trial = Trial::new();
	trial.use_fake_agent();
	trial.let_it_open(true);
	trial.send(Command::ChangePermissions {
		project: trial.world.projects[0].id,
		was: Permissions {
			opens_pull: true,
			..Permissions::default()
		},
		to: Permissions::default(),
	});
	trial.say("print the recipes");
	trial.until("its end", |it| it.state() == Some(REVIEW));
	trial.say("and the photos");
	let asked = trial.folder.path().join("data/account/asked");
	let ends = || {
		let asked = fs::read_to_string(&asked).unwrap_or_default();
		asked.matches("does not tell what you changed").count()
	};
	trial.until("its second end", |it| {
		ends() == 2 && it.state() == Some(REVIEW)
	});
	let task = trial.task();
	trial.until("it to be decided", |it| {
		!may_open_alone(it.engine.as_ref().unwrap(), task)
	});
	trial.until("what was told", |it| it.updates.is_empty());
	assert_eq!(*trial.pull, Pull::default());
	assert_eq!(trial.server(&["for-each-ref"]), "");
}
