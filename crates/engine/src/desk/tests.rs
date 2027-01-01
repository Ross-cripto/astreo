//! A task from the first message to another day, behind a real wall and with an agent that is not one.

use std::{
	collections::HashMap,
	fs,
	os::unix::fs::PermissionsExt,
	path::{Path, PathBuf},
	process::Command as Program,
	sync::Arc,
	task::{Context, Waker},
	time::{Duration, Instant},
};

use async_channel::Receiver;
use tempfile::TempDir;

use super::{
	Desk, Halt, Tools,
	bring::{Brought, Job, wall},
};
use crate::{
	Agent, Changes, Command, Conversation, Engine, Entry, Need, Note, ProjectId, Question,
	QuestionId, Review, ReviewCommand, Row, Sent, TaskId, TaskState, Update, World,
	agent::{Mode, Now},
	engine::Message,
	project::{Period, Summary},
	sandbox::{Enclosure, WallError},
};

/// It is seen from inside, so that it can't be written is for the wall and not for the folder not
/// being there: in Linux each wall has a `/tmp` of its own.
const OUTSIDE: &str = "bin/outside";

/// It answers each message with the text of it, after writing it in a file of the copy. It leaves
/// what it was asked at its side, which is the folder the account of a real agent would be in.
const AGENT: &str = r#"
id() { printf '%s' "$1" | sed 's/.*"id":\([0-9]*\).*/\1/'; }
reply() { printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$(id "$1")" "$2"; }
update() { printf '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":%s}}\n' "$1"; }
while IFS= read -r line; do
	printf '%s\n' "$line" >> "$ACCOUNT/asked"
	case "$line" in
		*'"method":"initialize"'*) reply "$line" '{"protocolVersion":1,"agentCapabilities":{"loadSession":true,"sessionCapabilities":{"resume":{}}}}' ;;
		*'"method":"session/new"'*) reply "$line" '{"sessionId":"s1"}' ;;
		*'"method":"session/prompt"'*'RUN '*)
			run=$(printf '%s' "$line" | sed 's/.*RUN \([^"]*\)".*/\1/')
			printf '{"jsonrpc":"2.0","id":901,"method":"session/request_permission","params":{"sessionId":"s1","toolCall":{"toolCallId":"c1","title":"run","kind":"execute","rawInput":{"command":"%s"}},"options":[{"optionId":"yes","name":"yes","kind":"allow_once"},{"optionId":"no","name":"no","kind":"reject_once"}]}}\n' "$run"
			IFS= read -r answer
			case "$answer" in *'"optionId":"yes"'*) said=ran ;; *) said=refused ;; esac
			update '{"sessionUpdate":"agent_message_chunk","messageId":"m2","content":{"type":"text","text":"'$said'"}}'
			reply "$line" '{"stopReason":"end_turn"}' ;;
		*'"method":"session/prompt"'*)
			printf 'done\n' >> made.txt
			if printf 'x' > "$OUTSIDE" 2>/dev/null; then said=escaped; else said=closed; fi
			update '{"sessionUpdate":"agent_message_chunk","messageId":"m1","content":{"type":"text","text":"'$said'"}}'
			update '{"sessionUpdate":"token_usage","usage":{"totalTokens":1200}}'
			reply "$line" '{"stopReason":"end_turn"}' ;;
		*'"method":"'*'"id":'*|*'"id":'*'"method":"'*) reply "$line" '{}' ;;
	esac
done
"#;

fn bring_fake(job: &Job) -> Result<Brought, Halt> {
	let data = job.folders.data();
	let account = data.join("account");
	let mut wall = wall(job, &account)?;
	wall.readable = vec![data.join("bin")];
	wall.environment.extend([
		("ACCOUNT".into(), account.into()),
		("OUTSIDE".into(), data.join(OUTSIDE).into()),
	]);
	let wall = Enclosure::raise(wall).map_err(Halt::Wall)?;
	let command = wall
		.command("/bin/sh", [data.join("bin/agent")])
		.map_err(Halt::Wall)?;
	Ok(Brought { command, wall })
}

/// Forty lines that start with this one.
fn readme(first: &str) -> String {
	let rest = (2..=40).map(|number| format!("{number}\n"));
	format!("{first}\n{}", rest.collect::<String>())
}

fn bring_nothing(_: &Job) -> Result<Brought, Halt> {
	Err(Halt::Wall(WallError::Leaks))
}

/// What the window would know.
#[derive(Default)]
struct Seen {
	world: Arc<World>,
	conversations: HashMap<TaskId, Arc<Conversation>>,
	changes: HashMap<TaskId, Arc<Changes>>,
	desks: HashMap<TaskId, Arc<Desk>>,
	reviews: HashMap<TaskId, Arc<Review>>,
	summary: Option<Arc<Summary>>,
}

struct Trial {
	folder: TempDir,
	engine: Option<Engine>,
	updates: Receiver<Update>,
	seen: Seen,
}

impl Trial {
	fn new(bring: fn(&Job) -> Result<Brought, Halt>) -> Self {
		let folder = tempfile::tempdir().unwrap();
		let bin = folder.path().join("data/bin");
		fs::create_dir_all(&bin).unwrap();
		fs::write(bin.join("agent"), AGENT).unwrap();
		fs::set_permissions(bin.join("agent"), fs::Permissions::from_mode(0o755)).unwrap();
		let project = folder.path().join("recetario");
		fs::create_dir(&project).unwrap();
		fs::write(project.join("leeme.txt"), readme("hola")).unwrap();
		for arguments in [
			&["init", "-q", "-b", "main"][..],
			&["config", "user.name", "Ada"],
			&["config", "user.email", "ada@example.com"],
			&["add", "."],
			&["commit", "-q", "-m", "start"],
		] {
			let done = Program::new("git")
				.arg("-C")
				.arg(&project)
				.args(arguments)
				.status();
			assert!(done.unwrap().success());
		}
		let (engine, updates) = open(folder.path(), bring);
		let mut trial = Self {
			folder,
			engine: Some(engine),
			updates,
			seen: Seen::default(),
		};
		trial.send(Command::AddProject { path: project });
		trial.until("the project", |seen| !seen.world.projects.is_empty());
		trial.send(Command::NewTask {
			project: trial.seen.world.projects[0].id,
			title: "Imprimir".into(),
			agent: Agent::Claude,
		});
		trial.until("the task", |seen| seen.world.tasks().next().is_some());
		trial
	}

	fn task(&self) -> TaskId {
		self.seen.world.tasks().next().unwrap().id
	}

	fn project(&self) -> ProjectId {
		self.seen.world.projects[0].id
	}

	fn data(&self) -> PathBuf {
		self.folder.path().join("data")
	}

	fn send(&self, command: Command) {
		self.engine.as_ref().unwrap().send(command);
	}

	fn say(&self, text: &str) {
		let task = self.task();
		let text = text.into();
		self.send(Command::Say { task, text });
	}

	fn until(&mut self, what: &str, is_it: impl Fn(&Seen) -> bool) {
		let start = Instant::now();
		while !is_it(&self.seen) {
			match self.updates.try_recv() {
				Ok(Update::World(world)) => self.seen.world = world,
				Ok(Update::Conversation(task, it)) => {
					let count = it.entries.len();
					let known = self.seen.conversations.insert(task, it);
					// What was said is never out of sight, not even while the agent starts.
					assert!(known.is_none_or(|known| known.entries.len() <= count));
				}
				Ok(Update::Changes(task, it)) => {
					self.seen.changes.insert(task, it);
				}
				Ok(Update::Desk(task, it)) => {
					self.seen.desks.insert(task, it);
				}
				Ok(Update::Review(task, it)) => {
					self.seen.reviews.insert(task, it);
				}
				Ok(Update::Summary(_, it)) => self.seen.summary = Some(it),
				Ok(Update::Failed(failure)) => panic!("{failure:?}"),
				Ok(_) => {}
				Err(_) => {
					assert!(
						start.elapsed() < Duration::from_secs(30),
						"{what} did not come: {:?} {:?}",
						self.seen.world,
						self.seen.desks
					);
					std::thread::sleep(Duration::from_millis(5));
				}
			}
		}
	}

	fn until_state(&mut self, state: &TaskState) {
		self.until(&format!("{state:?}"), |seen| {
			seen.world
				.tasks()
				.next()
				.is_some_and(|task| task.state == *state)
		});
	}

	/// Closes Astreo and opens it again.
	fn another_day(&mut self, bring: fn(&Job) -> Result<Brought, Halt>) {
		wait_for(self.engine.take().unwrap().close());
		let (engine, updates) = open(self.folder.path(), bring);
		self.engine = Some(engine);
		self.updates = updates;
		self.seen = Seen::default();
		self.until("the world", |seen| seen.world.tasks().next().is_some());
	}

	fn said(&self) -> Vec<String> {
		let conversation = self.seen.conversations.get(&self.task());
		conversation
			.iter()
			.flat_map(|it| &it.entries)
			.filter_map(|entry| match &**entry {
				Entry::Person { text } => Some(format!("> {text}")),
				Entry::Agent { text } => Some(text.to_string()),
				_ => None,
			})
			.collect()
	}
}

/// What the window would do with it.
fn wait_for(what: impl Future<Output = ()>) {
	let mut what = std::pin::pin!(what);
	let mut context = Context::from_waker(Waker::noop());
	while what.as_mut().poll(&mut context).is_pending() {
		std::thread::sleep(Duration::from_millis(2));
	}
}

fn open(folder: &Path, bring: fn(&Job) -> Result<Brought, Halt>) -> (Engine, Receiver<Update>) {
	let data = folder.join("data");
	let (engine, updates) = Engine::open(&data.join("astreo.db")).unwrap();
	let change = Message::Apply(Box::new(move |state| {
		state.places.tools = Some(Tools { data, bring });
	}));
	engine.inbox.try_send(change).ok().unwrap();
	(engine, updates)
}

const REVIEW: TaskState = TaskState::Waiting(Need::Review { question: false });

#[test]
fn what_is_said_starts_the_agent_in_a_copy_behind_the_wall() {
	let mut trial = Trial::new(bring_fake);
	trial.say("imprime las recetas");
	trial.until_state(&REVIEW);
	let task = trial.task();
	assert_eq!(trial.said(), ["> imprime las recetas", "closed"]);
	assert!(!trial.data().join(OUTSIDE).exists());

	let known = trial.seen.world.task(task).unwrap();
	assert_eq!(known.branch.as_deref(), Some("imprimir"));
	trial.until("the changes", |seen| seen.changes.contains_key(&task));
	let changes = &trial.seen.changes[&task];
	assert_eq!(changes.files[0].path, "made.txt");
	assert!(!trial.folder.path().join("recetario/made.txt").exists());
	trial.until("what there is to review", |seen| {
		seen.conversations[&task]
			.ready
			.is_some_and(|ready| ready.files == 1)
	});
}

#[test]
fn the_limits_of_the_project_hold_before_the_agent_acts() {
	let mut trial = Trial::new(bring_fake);
	let task = trial.task();
	let mut runs = |line: &str| {
		let before = trial
			.seen
			.conversations
			.get(&task)
			.map_or(0, |it| it.entries.len());
		trial.say(&format!("RUN {line}"));
		trial.until(line, |seen| {
			let rests = seen
				.desks
				.get(&task)
				.is_some_and(|desk| matches!(desk.now, Now::Idle { .. }) && desk.unsent == 0);
			rests && seen.conversations[&task].entries.len() > before + 1
		});
		let said = |word: &str| {
			let entries = &trial.seen.conversations[&task].entries[before..];
			let wrote = |entry: &Arc<Entry>| matches!(&**entry, Entry::Agent { text, .. } if text.contains(word));
			entries.iter().any(wrote)
		};
		assert!(said("ran") || said("refused"));
		said("ran")
	};
	assert!(runs("git status"));
	assert!(!runs("git push origin main"));
}

#[test]
fn what_an_agent_spends_is_in_its_project() {
	let mut trial = Trial::new(bring_fake);
	let (project, period) = (trial.project(), Period::Month);
	trial.send(Command::CloseTask(trial.task()));
	trial.send(Command::OpenSummary { project, period });
	trial.send(Command::StartTask {
		project,
		text: "Ordena las recetas".into(),
		agent: Agent::Claude,
	});
	trial.until_state(&REVIEW);
	let spent = |tokens| {
		move |seen: &Seen| {
			let summary = seen.summary.as_ref();
			summary.is_some_and(|it| it.total_tokens() == tokens && !it.worked.is_zero())
		}
	};
	trial.until("what it spent", spent(1_200));

	trial.say("por orden alfabético");
	trial.until("the second turn", spent(2_400));
	trial.another_day(bring_fake);
	trial.send(Command::OpenSummary { project, period });
	trial.until("what it spent another day", spent(2_400));
}

#[test]
fn what_is_said_while_it_starts_waits_its_turn() {
	let mut trial = Trial::new(bring_fake);
	trial.say("uno");
	trial.say("dos");
	let task = trial.task();
	trial.until("both answers", |seen| {
		let desk = seen.desks.get(&task);
		desk.is_some_and(|desk| desk.unsent == 0 && matches!(desk.now, Now::Idle { .. }))
	});
	let said = trial.said();
	assert!(said.contains(&"> uno".into()) && said.contains(&"> dos".into()));
	let asked = fs::read_to_string(trial.data().join("account/asked")).unwrap();
	let at = |text: &str| asked.find(text).unwrap();
	assert!(at("uno") < at("dos"));
}

#[test]
fn another_day_it_goes_on_in_the_same_copy_and_session() {
	let mut trial = Trial::new(bring_fake);
	trial.say("uno");
	trial.until_state(&REVIEW);
	let task = trial.task();
	trial.send(Command::SetMode {
		task,
		mode: Mode::Careful,
	});
	trial.until("the mode", |seen| seen.desks[&task].mode == Mode::Careful);

	trial.another_day(bring_fake);
	trial.send(Command::OpenTask(task));
	trial.until("its changes", |seen| seen.changes.contains_key(&task));
	assert_eq!(trial.seen.desks[&task].mode, Mode::Careful);
	trial.say("dos");
	trial.until("the second answer", |seen| {
		seen.conversations
			.get(&task)
			.is_some_and(|it| it.entries.len() == 4)
	});
	assert_eq!(trial.said(), ["> uno", "closed", "> dos", "closed"]);
	let asked = fs::read_to_string(trial.data().join("account/asked")).unwrap();
	assert_eq!(asked.matches("\"session/new\"").count(), 1);
	let copies = fs::read_dir(trial.data().join("copies/recetario")).unwrap();
	assert_eq!(copies.count(), 1);
}

#[test]
fn without_a_wall_nothing_runs() {
	let mut trial = Trial::new(bring_nothing);
	trial.say("uno");
	let task = trial.task();
	trial.until("why not", |seen| {
		seen.desks
			.get(&task)
			.is_some_and(|desk| desk.halt.is_some())
	});
	assert_eq!(
		trial.seen.desks[&task].halt,
		Some(Halt::Wall(WallError::Leaks))
	);
	trial.until_state(&TaskState::Paused);
	assert_eq!(trial.said(), ["> uno"]);

	// What was said is not lost: it goes when there is a wall.
	trial.another_day(bring_fake);
	assert_eq!(
		trial.seen.world.task(task).unwrap().state,
		TaskState::Paused
	);
	trial.send(Command::OpenTask(task));
	trial.send(Command::Retry(task));
	trial.until_state(&REVIEW);
	assert_eq!(trial.said(), ["> uno", "closed"]);
}

#[test]
fn a_project_without_git_says_so() {
	let mut trial = Trial::new(bring_fake);
	fs::remove_dir_all(trial.folder.path().join("recetario/.git")).unwrap();
	trial.say("uno");
	let task = trial.task();
	trial.until("why not", |seen| {
		seen.desks
			.get(&task)
			.is_some_and(|desk| desk.halt.is_some())
	});
	assert_eq!(
		trial.seen.desks[&task].halt,
		Some(Halt::Copy(crate::GitError::NotARepository))
	);
}

#[test]
fn removing_the_project_ends_its_agents() {
	let mut trial = Trial::new(bring_fake);
	trial.say("uno");
	trial.until_state(&REVIEW);
	let agent = trial.data().join("bin/agent");
	let is_running = || {
		let found = Program::new("pgrep").arg("-f").arg(&agent).output();
		!found.unwrap().stdout.is_empty()
	};
	assert!(is_running());
	trial.send(Command::RemoveProject(trial.project()));
	trial.until("nothing", |seen| seen.world.projects.is_empty());
	// Closing waits for all that ran.
	trial.engine = None;
	while trial.updates.recv_blocking().is_ok() {}
	assert!(!is_running());
}

#[test]
fn an_answer_to_a_question_of_another_day_reaches_the_agent() {
	let mut trial = Trial::new(bring_nothing);
	let task = trial.task();
	let question = Question {
		id: QuestionId(7),
		text: "¿En papel?".into(),
		options: vec!["Sí".into()],
		details: Vec::new(),
		about: None,
		answer: None,
	};
	let ask = Message::Apply(Box::new(move |state| {
		let conversation = Conversation {
			entries: vec![Arc::new(Entry::Question(question))],
			..Conversation::default()
		};
		state.data.conversations.insert(task, conversation.into());
	}));
	trial
		.engine
		.as_ref()
		.unwrap()
		.inbox
		.try_send(ask)
		.ok()
		.unwrap();
	trial.send(Command::Answer {
		task,
		question: QuestionId(7),
		text: "Sí".into(),
	});
	trial.until("why not", |seen| {
		seen.desks
			.get(&task)
			.is_some_and(|desk| desk.halt.is_some())
	});
	assert_eq!(trial.seen.conversations[&task].open_question(), None);

	trial.another_day(bring_fake);
	trial.send(Command::OpenTask(task));
	trial.send(Command::Retry(task));
	trial.until_state(&REVIEW);
	let asked = fs::read_to_string(trial.data().join("account/asked")).unwrap();
	assert!(asked.contains(r#""text":"¿En papel?\n\nSí""#));
}

#[test]
fn what_it_changed_is_read_and_commented_on_while_it_goes_on() {
	let mut trial = Trial::new(bring_fake);
	trial.say("imprime las recetas");
	trial.until_state(&REVIEW);
	let task = trial.task();
	trial.until("where the copy is", |seen| {
		seen.reviews
			.get(&task)
			.is_some_and(|review| review.copy.is_some())
	});
	let path = "leeme.txt";
	let readme_in = |seen: &Seen| {
		let changes = seen.changes.get(&task)?;
		changes.files.iter().find(|file| file.path == path).cloned()
	};
	let copy = trial.seen.reviews[&task].copy.clone().unwrap();
	fs::write(copy.join(path), readme("buenas")).unwrap();
	trial.until("the change", |seen| readme_in(seen).is_some());

	let file = readme_in(&trial.seen).unwrap();
	let is_fold = |row: &Row| matches!(row, Row::Fold { .. });
	let fold = file.rows.iter().position(is_fold).unwrap();
	let line = file.numbers()[fold].new.unwrap();
	let path = path.to_owned();
	trial.send(Command::Review(
		task,
		ReviewCommand::OpenFold { path, line },
	));
	trial.until("the hidden lines", |seen| {
		readme_in(seen).is_some_and(|file| !file.rows.iter().any(is_fold))
	});

	let read = |path: &str| Command::MarkRead {
		task,
		path: path.into(),
		read: true,
	};
	trial.send(read("leeme.txt"));
	trial.until("the tick", |seen| {
		readme_in(seen).is_some_and(|file| file.read)
	});
	fs::write(copy.join("leeme.txt"), readme("buenos días")).unwrap();
	trial.until("no tick, because it is another version", |seen| {
		readme_in(seen).is_some_and(|file| !file.read)
	});

	let file = readme_in(&trial.seen).unwrap();
	let added = |row: &Row| matches!(row, Row::Line(line) if &*line.code.text == "buenos días");
	let row = file.rows.iter().position(added).unwrap();
	let note = Note::new(&file, [row], "¿Y por la tarde?".into()).unwrap();
	trial.send(Command::Review(task, ReviewCommand::AddNote(note)));
	trial.send(Command::Review(task, ReviewCommand::SendNotes));
	trial.until("the agent has the note", |seen| {
		let conversation = &seen.conversations[&task];
		let said = conversation.entries.iter().any(|entry| match &**entry {
			Entry::Person { text } => {
				matches!(seen.reviews[&task].sent.get(text), Some(Sent::Notes(_)))
			}
			_ => false,
		});
		said && matches!(&**conversation.entries.last().unwrap(), Entry::Agent { .. })
	});
}
