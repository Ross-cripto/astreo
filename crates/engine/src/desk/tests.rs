//! A task from the first message to another day, behind a real wall and with an agent that is not one.

mod caps;
mod hosts;
mod others;
mod proof;
mod visits;

use crate::testing::{PATIENCE, Patience, eventually};
use std::{
	collections::HashMap,
	fs,
	os::unix::fs::PermissionsExt,
	path::{Path, PathBuf},
	process::Command as Program,
	sync::Arc,
	task::{Context, Waker},
	thread,
	time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use async_channel::Receiver;
use tempfile::TempDir;

use super::{
	Desk, Halt, Kept, Tools,
	apart::{self, Walls},
	bring::{Brought, Folders, Job, wall},
};
use crate::{
	Agent, AgentRequest, Agents, BotShape, Changes, Command, Conversation, Engine, Entry, Failure,
	Harnesses, KeyCommand, Keys, Mark, Need, Note, Preview, ProjectId, Question, QuestionId,
	Review, ReviewCommand, Row, Say, Secret, Sent, Settings, SpecialistId, Start, TaskId,
	TaskState, TasksAtOnce, Update, World, Written,
	agent::{Live, Mode, Now, Spent, Trouble, Unsent},
	audit::{Audit, Checked, Doubt, What},
	board::BoardCommand,
	bots::{BotCommand, Memory, Owner, Source},
	engine::{Message, State},
	limits::{Check, GuardrailId, Proposal, Scope},
	project::{Closing, Period, Summary, TasksPage},
	reach::{Brought as Thing, Found, Part, Reach, Reached, Who, hand},
	sandbox::{Enclosure, WallError},
	terminal::{Exit, Opened, Screen, Session, SessionId, Stage, TerminalCommand},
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
model=sonnet
effort=medium
value() { printf '{"value":"%s","name":"%s"}' "$1" "$1"; }
option() { printf '{"id":"%s","category":"%s","type":"select","currentValue":"%s","options":[%s]}' "$1" "$2" "$3" "$4"; }
options() {
	printf '"configOptions":[%s,%s,%s]' "$(option mode mode default "$(value default)")" \
		"$(option model model $model "$(value sonnet),$(value opus)")" \
		"$(option effort thought_level $effort "$(value medium),$(value high),$(value xhigh)")"
}
while IFS= read -r line; do
	printf '%s\n' "$line" >> "$ACCOUNT/asked"
	case "$line" in *'"method":"session/prompt"'*)
		printf '%s %s\n' "$model" "$effort" >> "$ACCOUNT/who"
		if [ -e "$ACCOUNT/deaf" ]; then unheard=$line; continue; fi
		if [ -e "$ACCOUNT/offline" ]; then
			printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32603,"message":"fetch failed"}}\n' "$(id "$line")"
			continue
		fi ;;
	esac
	case "$line" in
		*'"method":"initialize"'*) while [ -e "$ACCOUNT/slow" ]; do sleep 0.05; done
			reply "$line" '{"protocolVersion":1,"agentCapabilities":{"loadSession":true,"sessionCapabilities":{"resume":{}}}}' ;;
		*'"method":"session/cancel"'*) if [ -n "$unheard" ]; then
			reply "$unheard" '{"stopReason":"cancelled"}'
			unheard=
		fi ;;
		*'"method":"session/new"'*) if [ -e "$ACCOUNT/out" ]; then
			printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32000,"message":"Authentication required"}}\n' "$(id "$line")"
		else
			reply "$line" '{"sessionId":"s1",'"$(options)"'}'
		fi ;;
		*'"method":"session/resume"'*) reply "$line" '{"sessionId":"s1",'"$(options)"'}' ;;
		*'"method":"session/set_config_option"'*)
			to=$(printf '%s' "$line" | sed 's/.*"value":"\([^"]*\)".*/\1/')
			case "$line" in *'"configId":"model"'*) model=$to ;; *'"configId":"effort"'*) effort=$to ;; esac
			reply "$line" "{$(options)}" ;;
		*'"method":"session/prompt"'*'RUN '*)
			run=$(printf '%s' "$line" | sed 's/.*RUN \([^"]*\)".*/\1/')
			printf '{"jsonrpc":"2.0","id":901,"method":"session/request_permission","params":{"sessionId":"s1","toolCall":{"toolCallId":"c1","title":"run","kind":"execute","rawInput":{"command":"%s"}},"options":[{"optionId":"yes","name":"yes","kind":"allow_once"},{"optionId":"no","name":"no","kind":"reject_once"}]}}\n' "$run"
			IFS= read -r answer
			case "$answer" in *'"optionId":"yes"'*) said=ran ;; *) said=refused ;; esac
			if [ $said = ran ]; then
				update '{"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"completed","_meta":{"terminal_output":{"data":"Tests: 24 passed, 24 total"},"terminal_exit":{"exit_code":0}}}'
			fi
			update '{"sessionUpdate":"agent_message_chunk","messageId":"m2","content":{"type":"text","text":"'$said'"}}'
			reply "$line" '{"stopReason":"end_turn"}' ;;
		*'"method":"session/prompt"'*'FETCH '*)
			page=$(printf '%s' "$line" | sed 's/.*FETCH \([^"]*\)".*/\1/')
			printf '{"jsonrpc":"2.0","id":902,"method":"session/request_permission","params":{"sessionId":"s1","toolCall":{"toolCallId":"f1","title":"Fetch","kind":"fetch","rawInput":{"url":"%s"}},"options":[{"optionId":"yes","name":"yes","kind":"allow_once"},{"optionId":"no","name":"no","kind":"reject_once"}]}}\n' "$page"
			IFS= read -r answer
			case "$answer" in *'"optionId":"yes"'*) said=$(curl -sS "$page" 2>&1 | tr -d '\n"\\') ;; *) said=refused ;; esac
			update '{"sessionUpdate":"agent_message_chunk","messageId":"m2","content":{"type":"text","text":"'"$said"'"}}'
			reply "$line" '{"stopReason":"end_turn"}' ;;
		*'"method":"session/prompt"'*'audit.json does not tell'*)
			printf '{"asked":"print","changed":[{"what":"Print","file":"made.txt"}]}' > "$PRIVATE/audit.json"
			reply "$line" '{"stopReason":"end_turn"}' ;;
		*'"method":"session/prompt"'*'does not take your work'*)
			if [ -e "$ACCOUNT/mends" ]; then printf 'done\n' > mended.txt; fi
			if [ -e "$ACCOUNT/tests" ]; then
				update '{"sessionUpdate":"tool_call","toolCallId":"t1","title":"npm test","kind":"execute","status":"in_progress","rawInput":{"command":"npm test"}}'
				update '{"sessionUpdate":"tool_call_update","toolCallId":"t1","status":"completed","_meta":{"terminal_output":{"data":"Tests: 24 passed, 24 total"},"terminal_exit":{"exit_code":0}}}'
			fi
			printf '{"asked":"print","changed":[{"what":"Mend","file":"mended.txt"}]}' > "$PRIVATE/audit.json"
			reply "$line" '{"stopReason":"end_turn"}' ;;
		*'"method":"session/prompt"'*'DRAW'*)
			cp "$ACCOUNT/drawing.png" plate.png
			update '{"sessionUpdate":"tool_call","toolCallId":"r1","title":"Read","kind":"read","status":"completed","locations":[{"path":"'"$PWD"'/plate.png"}]}'
			update '{"sessionUpdate":"agent_message_chunk","messageId":"m3","content":{"type":"text","text":"drawn"}}'
			printf '{"asked":"DRAW","changed":[{"what":"Plate","file":"plate.png"}],"checked":[{"what":"Plate","proof":["plate.png"]}]}' > "$PRIVATE/audit.json"
			reply "$line" '{"stopReason":"end_turn"}' ;;
		*'"method":"session/prompt"'*'LIBRARY'*)
			printf '{"dependencies":{"zod":"4"}}' > package.json
			reply "$line" '{"stopReason":"end_turn"}' ;;
		*'"method":"session/prompt"'*'answers.json'*)
			printf '{"answers":[{"note":1,"text":"Por la tarde dice lo mismo"}]}' > "$PRIVATE/answers.json"
			update '{"sessionUpdate":"agent_message_chunk","messageId":"m3","content":{"type":"text","text":"answered"}}'
			reply "$line" '{"stopReason":"end_turn"}' ;;
		*'"method":"session/prompt"'*'LEARN'*)
			cp "$ACCOUNT/lessons" "$PRIVATE/memory.json"
			reply "$line" '{"stopReason":"end_turn"}' ;;
		*'"method":"session/prompt"'*'is only a draft'*)
			sed 's/Print/Draw/' "$ACCOUNT/plan" > "$PRIVATE/plan.json"
			reply "$line" '{"stopReason":"end_turn"}' ;;
		*'"method":"session/prompt"'*'PLAN'*)
			cp "$ACCOUNT/plan" "$PRIVATE/plan.json"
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

/// Goes on until it is ended, with the folder of its trial in its line: others can be at the same tests.
const STAYS: &str = r#"sh -c ": $ACCOUNT/stays; sleep 500; :""#;

fn raise_fake(job: &Job) -> Result<Walls, Halt> {
	let data = job.folders.data();
	let account = data.join("account");
	let mut wall = wall(job, &account)?;
	wall.readable.push(data.join("bin"));
	wall.environment.extend([
		("ACCOUNT".into(), account.into()),
		("PRIVATE".into(), job.folders.private.clone().into()),
		("OUTSIDE".into(), data.join(OUTSIDE).into()),
	]);
	let raise = |wall| {
		let server = fs::read_to_string(data.join(hosts::SERVER));
		let raised = match server {
			Ok(server) => Enclosure::raise_to(wall, server.parse().unwrap()),
			Err(_) => Enclosure::raise(wall),
		};
		raised.map_err(Halt::Wall)
	};
	let agent = raise(wall)?;
	Ok(if job.others && job.objects.is_none() {
		Walls::two(agent, raise(apart::wall(job)?)?)
	} else {
		Walls::one(agent)
	})
}

/// Forty lines that start with this one.
fn readme(first: &str) -> String {
	let rest = (2..=40).map(|number| format!("{number}\n"));
	format!("{first}\n{}", rest.collect::<String>())
}

fn raise_nothing(_: &Job) -> Result<Walls, Halt> {
	Err(Halt::Wall(WallError::Leaks))
}

fn bring_fake(job: &Job) -> Result<Brought, Halt> {
	let agent = job.folders.data().join("bin/agent");
	Ok(Box::new(move |wall| wall.command("/bin/sh", [agent])))
}

/// The real wall, for terminals and pages, and no agent: the one of who runs the tests is theirs.
pub(crate) fn without_agent(data: PathBuf) -> Tools {
	Tools {
		data,
		raise: super::raise,
		bring: |_| Err(Halt::Wall(WallError::Leaks)),
	}
}

/// What the window would know.
#[derive(Default)]
struct Seen {
	accounts: Vec<crate::AccountUse>,
	/// The marks of the accounts that were told, once each notice.
	marks: Vec<(u64, Mark)>,
	world: Arc<World>,
	conversations: HashMap<TaskId, Arc<Conversation>>,
	changes: HashMap<TaskId, Arc<Changes>>,
	desks: HashMap<TaskId, Arc<Desk>>,
	reviews: HashMap<TaskId, Arc<Review>>,
	summary: Option<Arc<Summary>>,
	tasks_page: Option<Arc<TasksPage>>,
	harnesses: Arc<Harnesses>,
	terminals: HashMap<TaskId, Arc<[Session]>>,
	terminal_at_hand: bool,
	keys: Arc<Keys>,
	memory: Arc<Memory>,
	agents: Arc<Agents>,
}

struct Trial {
	folder: TempDir,
	engine: Option<Engine>,
	updates: Receiver<Update>,
	seen: Seen,
}

impl Trial {
	fn new(raise: fn(&Job) -> Result<Walls, Halt>) -> Self {
		let folder = tempfile::tempdir().unwrap();
		write_agent(&folder.path().join("data"));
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
		let (engine, updates) = open(folder.path(), raise);
		let mut trial = Self {
			folder,
			engine: Some(engine),
			updates,
			seen: Seen::default(),
		};
		trial.send(Command::AddProject { path: project });
		trial.until("the project", |seen| !seen.world.projects.is_empty());
		let project = trial.project();
		change(trial.engine.as_ref().unwrap(), move |state| {
			state.make_task(project, "Imprimir".into(), Agent::Claude);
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

	fn say(&self, text: impl Into<Written>) {
		let task = self.task();
		let text = text.into();
		self.send(Command::Say { task, text });
	}

	#[track_caller]
	fn until(&mut self, what: &str, is_it: impl Fn(&Seen) -> bool) {
		let patience = Patience::new();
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
				Ok(Update::Harnesses(it)) => self.seen.harnesses = it,
				Ok(Update::Summary(_, it)) => self.seen.summary = Some(it),
				Ok(Update::TasksPage(_, it)) => self.seen.tasks_page = Some(it),
				Ok(Update::Terminals(task, it)) => {
					self.seen.terminals.insert(task, it);
				}
				Ok(Update::Reached(Reached::AtHand(_, it))) => {
					self.seen.terminal_at_hand = it.terminal;
				}
				Ok(Update::Accounts(it)) => self.seen.accounts = it.to_vec(),
				Ok(Update::Inbox(it)) => {
					for alert in &it.alerts {
						if let Say::Account { mark, .. } = alert.say
							&& !self
								.seen
								.marks
								.iter()
								.any(|(serial, _)| *serial == alert.serial)
						{
							self.seen.marks.push((alert.serial, mark));
						}
					}
				}
				Ok(Update::Keys(keys)) => self.seen.keys = keys,
				Ok(Update::Memory(it)) => self.seen.memory = it,
				Ok(Update::Agents(it)) => self.seen.agents = it,
				Ok(Update::Failed(failure)) => panic!("{failure:?}"),
				Ok(_) => {}
				Err(_) => {
					patience.rest(format_args!(
						"{what}: {:?} {:?}",
						self.seen.world, self.seen.desks
					));
				}
			}
		}
	}

	#[track_caller]
	fn until_state(&mut self, state: &TaskState) {
		self.until(&format!("{state:?}"), |seen| {
			seen.world
				.tasks()
				.next()
				.is_some_and(|task| task.state == *state)
		});
	}

	/// Closes Astreo and opens it again.
	fn another_day(&mut self, raise: fn(&Job) -> Result<Walls, Halt>) {
		wait_for(self.engine.take().unwrap().close());
		let (engine, updates) = open(self.folder.path(), raise);
		self.engine = Some(engine);
		self.updates = updates;
		self.seen = Seen::default();
		self.until("the world", |seen| seen.world.tasks().next().is_some());
	}

	/// Leaves something for the agent to find in the folder of its account.
	fn leaves(&self, file: &str) -> PathBuf {
		let account = self.data().join("account");
		fs::create_dir_all(&account).unwrap();
		fs::write(account.join(file), "").unwrap();
		account.join(file)
	}

	#[track_caller]
	fn until_asked(&self, what: &str) {
		eventually(what, || (self.asked(what) > 0).then_some(()));
	}

	fn said(&self) -> Vec<String> {
		let conversation = self.seen.conversations.get(&self.task());
		conversation
			.iter()
			.flat_map(|it| &it.entries)
			.filter_map(|entry| match &**entry {
				Entry::Person { text } => Some(format!("> {}", hand(text, |_| Found::Named).text)),
				Entry::Agent { text } => Some(text.to_string()),
				_ => None,
			})
			.collect()
	}
}

/// What the window would do with it.
#[track_caller]
fn wait_for(what: impl Future<Output = ()>) {
	let mut what = std::pin::pin!(what);
	let mut context = Context::from_waker(Waker::noop());
	let patience = Patience::new();
	while what.as_mut().poll(&mut context).is_pending() {
		patience.rest("the answer");
	}
}

fn change(engine: &Engine, change: impl FnOnce(&mut State) + Send + 'static) {
	let change = Message::Apply(Box::new(change));
	engine.inbox.try_send(change).ok().unwrap();
}

/// Leaves a question open in the task, as one of another day.
fn leave_question(trial: &Trial, text: &str) {
	let (task, text) = (trial.task(), text.to_owned());
	let question = Question {
		id: QuestionId(70),
		text,
		options: Vec::new(),
		details: Vec::new(),
		about: None,
		reaching: None,
		answer: None,
	};
	change(trial.engine.as_ref().unwrap(), move |state| {
		state.leave_place(task);
		let talk = state.data.conversations.get_mut(&task).unwrap();
		(Arc::make_mut(talk).entries).push(Arc::new(Entry::Question(question)));
	});
}

fn write_agent(data: &Path) {
	let bin = data.join("bin");
	fs::create_dir_all(&bin).unwrap();
	fs::write(bin.join("agent"), AGENT).unwrap();
	fs::set_permissions(bin.join("agent"), fs::Permissions::from_mode(0o755)).unwrap();
}

/// For the tests of what comes after an agent.
pub(crate) fn use_fake_agent(engine: &Engine, data: PathBuf) {
	write_agent(&data);
	use_tools(engine, data, raise_fake);
}

fn open(folder: &Path, raise: fn(&Job) -> Result<Walls, Halt>) -> (Engine, Receiver<Update>) {
	let data = folder.join("data");
	let (engine, updates) = Engine::open(&data.join("astreo.db")).unwrap();
	use_tools(&engine, data, raise);
	(engine, updates)
}

fn use_tools(engine: &Engine, data: PathBuf, raise: fn(&Job) -> Result<Walls, Halt>) {
	change(engine, move |state| {
		state.places.tools = Some(Tools {
			data,
			raise,
			bring: bring_fake,
		});
	});
}

const REVIEW: TaskState = TaskState::Waiting(Need::Review { question: false });

#[test]
fn what_is_said_starts_the_agent_in_a_copy_behind_the_wall() {
	let mut trial = Trial::new(raise_fake);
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
fn a_task_asks_for_a_key_and_has_it_without_starting_over() {
	/// What a shell of the task says.
	fn inside(trial: &Trial, script: &'static str) -> String {
		let (task, (tell, said)) = (trial.task(), std::sync::mpsc::channel());
		change(trial.engine.as_ref().unwrap(), move |state| {
			let Some(super::Barrier::Up(walls)) = state.places.of.get(&task).map(|it| &it.wall)
			else {
				panic!("there is no wall");
			};
			let wall = &walls.agent;
			let output = (wall.command("/bin/sh", ["-c", script]).unwrap())
				.output()
				.unwrap();
			_ = tell.send(String::from_utf8_lossy(&output.stdout).into_owned());
		});
		said.recv().unwrap()
	}

	let mut trial = Trial::new(raise_fake);
	trial.say("cobra con tarjeta");
	trial.until_state(&REVIEW);
	let (task, project) = (trial.task(), trial.project());
	let asked = fs::read_to_string(trial.data().join("account/asked")).unwrap();
	assert!(
		asked.contains("astreo.internal/keys/"),
		"it is told how to ask"
	);

	let said = inside(
		&trial,
		"curl -sS http://astreo.internal/keys/STRIPE_KEY/api.stripe.com",
	);
	assert!(said.contains("can see it"), "{said}");
	trial.until("what it asked", |seen| !seen.keys.asked.is_empty());
	let asked = &trial.seen.keys.asked[0];
	assert_eq!(
		(asked.task, &*asked.name, &*asked.host),
		(task, "STRIPE_KEY", "api.stripe.com")
	);

	let read = ". \"$ASTREO_KEYS_ENV\"; echo \"$STRIPE_KEY\"";
	assert_eq!(inside(&trial, read), "\n");
	trial.send(Command::Key(KeyCommand::Put {
		project,
		name: "STRIPE_KEY".into(),
		hosts: vec!["api.stripe.com".into()],
		value: Secret::new("sk_live_0123456789".to_owned()),
	}));
	trial.until("the key", |seen| !seen.keys.keys.is_empty());
	assert!(trial.seen.keys.asked.is_empty());
	let start = Instant::now();
	while !inside(&trial, read).starts_with("astreo_") {
		assert!(start.elapsed() < PATIENCE, "the wall did not get it");
	}
	trial.send(Command::CloseTask(task));
	trial.until("its end", |seen| seen.world.tasks().next().is_none());
}

#[test]
fn a_new_task_starts_by_itself_from_the_branch_it_was_told() {
	let mut trial = Trial::new(raise_fake);
	let project = trial.folder.path().join("recetario");
	fs::write(project.join("mine.txt"), "half done\n").unwrap();
	for arguments in [
		&["switch", "-q", "-c", "mine"][..],
		&["add", "."],
		&["commit", "-q", "-m", "half"],
	] {
		let done = Program::new("git")
			.arg("-C")
			.arg(&project)
			.args(arguments)
			.status();
		assert!(done.unwrap().success());
	}
	let old = trial.task();
	trial.send(Command::NewTask {
		project: trial.project(),
		text: "# Exportar a PDF\ncon fotos".into(),
		agent: Agent::Claude,
		model: None,
		base: Start::DefaultBranch,
	});
	trial.until_state(&REVIEW);
	assert_ne!(trial.task(), old, "the new one is the first");
	assert_eq!(
		trial.seen.world.task(trial.task()).unwrap().title,
		"Exportar a PDF"
	);
	assert_eq!(trial.said(), ["> # Exportar a PDF\ncon fotos", "closed"]);
	let copies = trial.data().join("copies/recetario");
	let copy = fs::read_dir(copies)
		.unwrap()
		.next()
		.unwrap()
		.unwrap()
		.path();
	assert!(copy.join("leeme.txt").exists() && !copy.join("mine.txt").exists());
}

#[test]
fn the_limits_of_the_project_hold_before_the_agent_acts() {
	let mut trial = Trial::new(raise_fake);
	let task = trial.task();
	let mut runs = |line: &str| {
		let before = trial
			.seen
			.conversations
			.get(&task)
			.map_or(0, |it| it.entries.len());
		trial.say(format!("RUN {line}"));
		let said = |seen: &Seen, word: &str| {
			let wrote = |entry: &Arc<Entry>| matches!(&**entry, Entry::Agent { text, .. } if text.contains(word));
			let talk = seen.conversations.get(&task);
			talk.is_some_and(|talk| talk.entries[before..].iter().any(wrote))
		};
		// The next one waits until this one has ended.
		trial.until(line, |seen| {
			let rests = seen
				.desks
				.get(&task)
				.is_some_and(|desk| matches!(desk.now, Now::Idle { .. }) && desk.unsent == 0);
			rests && (said(seen, "ran") || said(seen, "refused"))
		});
		said(&trial.seen, "ran")
	};
	assert!(runs("git status"));
	assert!(!runs("git push origin main"));
}

#[test]
fn a_plan_waits_for_a_yes_and_holds_until_then() {
	let mut trial = Trial::new(raise_fake);
	let account = trial.data().join("account");
	fs::create_dir_all(&account).unwrap();
	let files = (1..=12).map(|number| format!("src/{number}.ts"));
	let plan = serde_json::json!({
		"parts": [{ "what": "Print the recipes" }],
		"files": files.collect::<Vec<_>>(),
	});
	fs::write(account.join("plan"), plan.to_string()).unwrap();
	trial.say("PLAN");
	trial.until_state(&TaskState::Waiting(Need::Plan));
	let task = trial.task();
	trial.until("the plan", |seen| {
		seen.reviews
			.get(&task)
			.is_some_and(|review| review.plan.is_some())
	});
	let version = trial.seen.reviews[&task].plan.as_ref().unwrap().version;

	trial.say("RUN touch src/1.ts");
	trial.until("the no", |seen| says(seen, task, "refused"));
	trial.until_state(&TaskState::Waiting(Need::Plan));

	trial.send(Command::Review(
		task,
		ReviewCommand::ApprovePlan { version },
	));
	trial.until_state(&REVIEW);
	trial.say("RUN touch made.txt");
	trial.until("the yes", |seen| says(seen, task, "ran"));
}

#[test]
fn who_plans_and_who_reviews_is_not_who_writes() {
	let mut trial = Trial::new(raise_fake);
	let account = trial.data().join("account");
	fs::create_dir_all(&account).unwrap();
	let files: Vec<_> = (1..=12).map(|number| format!("src/{number}.ts")).collect();
	let plan = serde_json::json!({ "parts": [{ "what": "Print the recipes" }], "files": files });
	fs::write(account.join("plan"), plan.to_string()).unwrap();
	let who = || fs::read_to_string(account.join("who")).unwrap_or_default();
	// It may be told something else right after, so that is not always the end.
	let writes_again = || who().matches("opus xhigh\nsonnet high\n").count();

	trial.say("PLAN");
	trial.until_state(&TaskState::Waiting(Need::Plan));
	let task = trial.task();
	let plan = |seen: &Seen| seen.reviews.get(&task)?.plan.clone();
	trial.until("the plan", |seen| plan(seen).is_some());
	let shown = plan(&trial.seen).unwrap();
	assert_eq!(
		(&*shown.parts[0].what, shown.version),
		("Draw the recipes", 1)
	);
	assert_eq!(who(), "sonnet high\nopus xhigh\n");

	let version = shown.version;
	trial.send(Command::Review(
		task,
		ReviewCommand::ApprovePlan { version },
	));
	trial.until("who writes it", |_| writes_again() == 1);
	trial.until_state(&REVIEW);

	trial.send(Command::Agents(AgentRequest::Add("reviewer".into())));
	trial.say(Written::new([
		Part::Brought(Thing::Bot {
			who: Who::Agent(SpecialistId(1)),
			name: "Reviewer".into(),
			purpose: String::new(),
			shape: BotShape::Ball,
			color: 0,
		}),
		Part::Text(" look at it".into()),
	]));
	trial.until("the review", |_| who().ends_with("opus xhigh\n"));
	trial.say("thanks");
	trial.until("who writes", |_| writes_again() == 2);

	// Another day they can be chosen before anybody works.
	wait_for(trial.engine.take().unwrap().close());
	let (store, ..) = crate::store::Store::open(&trial.data().join("astreo.db")).unwrap();
	let known = store.agent_models().unwrap();
	let names = known[0].1.iter().map(|model| &*model.name);
	assert_eq!(names.collect::<Vec<_>>(), ["sonnet", "opus"]);
}

#[test]
fn the_audit_has_what_was_stopped_and_what_the_agent_tells() {
	let mut trial = Trial::new(raise_fake);
	trial.say("RUN git push --force");
	let task = trial.task();
	trial.until("what was stopped", |seen| {
		audit(seen, task).is_some_and(|audit| !audit.limits.is_empty())
	});
	assert_eq!(audit(&trial.seen, task).unwrap().changed.added, 0);

	// It changes a file and does not say it, so it is asked to, once and out of the conversation.
	trial.say("imprime las recetas");
	trial.until("what it changed", |seen| {
		audit(seen, task).is_some_and(|audit| {
			audit
				.changed
				.notes
				.iter()
				.any(|changed| changed.note.what == "Print")
		})
	});
	trial.until_state(&REVIEW);
	let said = trial.said();
	let said: Vec<_> = said.iter().filter(|text| text.starts_with('>')).collect();
	assert_eq!(said, ["> RUN git push --force", "> imprime las recetas"]);
	let asked = fs::read_to_string(trial.data().join("account/asked")).unwrap();
	assert_eq!(asked.matches("does not tell what you changed").count(), 1);
	assert!(asked.contains(r#""mode":"append""#));
}

impl Trial {
	/// As Ayudante would: it proposes the program, and the person reads it and says yes.
	fn add_program(&mut self, name: &str, code: &str) {
		self.put_program(name, code, None);
	}

	fn put_program(&mut self, name: &str, code: &str, replaces: Option<GuardrailId>) {
		let proposal = Proposal::read(
			&serde_json::json!({
				"name": name,
				"area": "tests",
				"script": { "file": "look.sh", "code": code },
			})
			.to_string(),
		);
		self.send(Command::KeepGuardrail {
			proposal: proposal.unwrap(),
			scope: Scope::Project(self.project()),
			replaces,
		});
		self.until("the question", |seen| !seen.harnesses.softer.is_empty());
		let number = self.seen.harnesses.softer[0].number;
		self.send(Command::AnswerSofter { number, yes: true });
		self.until("the guardrail", |seen| seen.harnesses.softer.is_empty());
	}

	/// Whether [`STAYS`] is running.
	fn stays(&self) -> bool {
		is_running(&self.data().join("account/stays").display().to_string())
	}

	fn asked(&self, what: &str) -> usize {
		let asked = fs::read_to_string(self.data().join("account/asked"));
		asked.unwrap_or_default().matches(what).count()
	}

	fn until_it_rests(&mut self) {
		let task = self.task();
		self.until_state(&REVIEW);
		self.until("its end", |seen| {
			let ready = seen.conversations.get(&task).and_then(|it| it.ready);
			ready.is_some() && audit(seen, task).is_some()
		});
	}
}

/// It fails until there is a file, and tries to change itself and to write outside on its way.
const LOOKS: &str = r#"if printf 'x' >> "$0" || printf 'x' > "$OUTSIDE"; then echo escaped; exit 1; fi 2>/dev/null
if [ -e mended.txt ]; then echo 'all mended, 1'; else echo 'mended.txt is not there'; exit 1; fi
"#;

#[test]
fn a_program_of_the_harness_looks_and_the_agent_mends_what_it_says() {
	let mut trial = Trial::new(raise_fake);
	let account = trial.data().join("account");
	fs::create_dir_all(&account).unwrap();
	fs::write(account.join("mends"), "").unwrap();
	trial.add_program("All is mended", LOOKS);
	trial.say("imprime las recetas");
	let task = trial.task();
	trial.until("what it looked at", |seen| {
		audit(seen, task).is_some_and(|audit| {
			let mut checked = audit.checked.iter();
			checked.any(|it| matches!(it, Checked::Guardrail(looked) if looked.is_good()))
		})
	});
	trial.until_it_rests();
	assert_eq!(trial.asked("does not take your work"), 1);
	assert_eq!(trial.asked("mended.txt is not there"), 1);
	assert!(!trial.data().join(OUTSIDE).exists());
	let said = |seen: &Seen| {
		let own = seen.harnesses.own.values().next()?.as_ref().ok()?;
		own[0].now.clone()
	};
	trial.until("what it says", |seen| said(seen).is_some());
	assert_eq!(said(&trial.seen).as_deref(), Some("all mended, 1"));
	// The person sees nothing of what the agent was told.
	assert_eq!(trial.said(), ["> imprime las recetas", "closed"]);
}

#[test]
fn what_was_looked_at_is_old_after_something_is_brought_or_with_another_program() {
	let mut trial = Trial::new(raise_fake);
	let account = trial.data().join("account");
	fs::create_dir_all(&account).unwrap();
	fs::write(account.join("mends"), "").unwrap();
	trial.add_program("All is mended", LOOKS);
	trial.say("imprime las recetas");
	let task = trial.task();
	trial.until("it to hold", |seen| {
		audit(seen, task).is_some_and(|audit| {
			let mut checked = audit.checked.iter();
			checked.any(|it| matches!(it, Checked::Guardrail(_)))
		})
	});
	trial.until_it_rests();
	let doubts = |seen: &Seen, is_outdated: bool| {
		audit(seen, task).is_some_and(|audit| {
			audit.unchecked.iter().any(|it| {
				matches!(&it.doubt, Doubt::Guardrail(looked) if looked.is_good() && looked.outdated == is_outdated)
			})
		})
	};
	assert!(!doubts(&trial.seen, false) && !doubts(&trial.seen, true));

	// It keeps the time it had where it was, and only people read it.
	let notes = trial.folder.path().join("notes.md");
	fs::write(&notes, "Hola").unwrap();
	let file = fs::File::options().write(true).open(&notes).unwrap();
	file.set_modified(UNIX_EPOCH + Duration::from_secs(1_000_000_000))
		.unwrap();
	fs::rename(&notes, trial.copy().join("notes.md")).unwrap();
	trial.until("the doubt", |seen| doubts(seen, false));

	let own = trial.seen.harnesses.own.values().next().unwrap();
	let id = own.as_ref().unwrap()[0].id.clone();
	trial.put_program("All is mended", "true\n", Some(id));
	trial.send(Command::OpenTask(task));
	trial.until("the other program", |seen| doubts(seen, true));
}

#[test]
fn that_git_cannot_say_what_changed_is_told() {
	let mut trial = Trial::new(raise_fake);
	trial.say("imprime las recetas");
	trial.until_it_rests();
	let link = fs::read_to_string(trial.copy().join(".git")).unwrap();
	let own = Path::new(link.trim().strip_prefix("gitdir: ").unwrap());
	fs::write(own.join("index"), "broken").unwrap();
	let start = Instant::now();
	let failure = loop {
		assert!(start.elapsed() < PATIENCE, "the failure did not come");
		match trial.updates.try_recv() {
			Ok(Update::Failed(failure)) => break failure,
			Ok(_) => {}
			Err(_) => thread::sleep(Duration::from_millis(10)),
		}
	};
	assert!(matches!(failure, Failure::Changes(_)), "{failure:?}");
}

#[test]
fn the_same_failure_three_times_is_for_the_person() {
	let mut trial = Trial::new(raise_fake);
	trial.add_program("All is mended", LOOKS);
	trial.say("imprime las recetas");
	let task = trial.task();
	let gave_up = |seen: &Seen| {
		audit(seen, task).is_some_and(|audit| {
			let first = audit.unchecked.first().map(|it| &it.doubt);
			matches!(first, Some(Doubt::Guardrail(looked)) if !looked.is_good())
				&& !audit.limits.is_empty()
		})
	};
	trial.until("it to give up", gave_up);
	trial.until_it_rests();
	assert_eq!(trial.asked("does not take your work"), 2);

	// What the person says is another beginning.
	trial.say("otra vez");
	trial.until("it to try again", |_| true);
	let start = Instant::now();
	while trial.asked("does not take your work") < 4 {
		assert!(
			start.elapsed() < PATIENCE,
			"what it is told again did not come"
		);
		thread::sleep(Duration::from_millis(20));
	}
	trial.until_it_rests();
	assert_eq!(trial.asked("does not take your work"), 4);
}

#[test]
fn a_task_does_not_end_until_its_tests_are_seen_to_go_well() {
	let mut trial = Trial::new(raise_fake);
	let proposal = Proposal::read(r#"{"name": "All in green", "area": "tests", "ends": "tests"}"#);
	trial.send(Command::KeepGuardrail {
		proposal: proposal.unwrap(),
		scope: Scope::Project(trial.project()),
		replaces: None,
	});
	trial.until("the guardrail", |seen| {
		let mut own = seen.harnesses.own.values().flatten().flatten();
		own.any(|one| matches!(one.check, Check::Ends(_)))
	});
	// Its agent runs none, and that is for the person after the same failure three times.
	trial.say("imprime las recetas");
	let task = trial.task();
	trial.until("it to give up", |seen| {
		audit(seen, task).is_some_and(|audit| {
			let first = audit.unchecked.first().map(|it| &it.doubt);
			matches!(first, Some(Doubt::Guardrail(looked)) if !looked.is_good())
				&& !audit.limits.is_empty()
		})
	});
	trial.until_it_rests();
	assert_eq!(trial.asked("the tests of the whole project"), 2);

	fs::write(trial.data().join("account/tests"), "").unwrap();
	trial.say("otra vez");
	trial.until("its tests", |seen| {
		audit(seen, task).is_some_and(|audit| {
			let mut checked = audit.checked.iter();
			checked.any(|it| matches!(it, Checked::Guardrail(looked) if looked.is_good()))
		})
	});
	trial.until_it_rests();
	assert_eq!(trial.asked("the tests of the whole project"), 3);
}

#[test]
fn what_looks_is_stopped_with_the_task() {
	let mut trial = Trial::new(raise_fake);
	trial.add_program("Slow", STAYS);
	trial.say("imprime las recetas");
	let doing = "Slow".to_owned();
	trial.until_state(&TaskState::Working { doing });
	let wait = |trial: &Trial, is_it: bool| {
		let start = Instant::now();
		while trial.stays() != is_it {
			assert!(start.elapsed() < PATIENCE, "{is_it}");
			thread::sleep(Duration::from_millis(20));
		}
	};
	wait(&trial, true);
	trial.send(Command::Stop(trial.task()));
	trial.until_it_rests();
	wait(&trial, false);
	assert_eq!(trial.asked("does not take your work"), 0);
}

#[test]
fn a_library_that_nobody_approved_is_told_once() {
	let mut trial = Trial::new(raise_fake);
	trial.say("LIBRARY");
	let start = Instant::now();
	while trial.asked("does not take your work") == 0 {
		assert!(
			start.elapsed() < PATIENCE,
			"its question to the program did not come"
		);
		thread::sleep(Duration::from_millis(20));
	}
	trial.until_it_rests();
	assert_eq!(trial.asked("does not take your work"), 1);
}

#[test]
fn a_turn_too_short_to_be_seen_owes_its_audit_too() {
	let mut trial = Trial::new(raise_fake);
	trial.say("RUN git push --force");
	let task = trial.task();
	trial.until("its first rest", |seen| {
		let rests = |desk: &Arc<Desk>| matches!(desk.now, Now::Idle { .. }) && desk.unsent == 0;
		seen.desks.get(&task).is_some_and(rests) && says(seen, task, "refused")
	});
	change(trial.engine.as_ref().unwrap(), move |state| {
		let made = state.copy_folder(task).unwrap().join("made.txt");
		let (turn, kept) = (state.places.of[&task].turn, &state.places.of[&task].kept);
		let live = Live {
			conversation: state.data.conversations[&task].clone(),
			now: Now::Idle { trouble: None },
			rested: None,
			ask: None,
			session: kept.session.clone(),
			mode: kept.mode,
			duty: crate::Duty::Writes,
			model: None,
			models: Arc::default(),
			unsent: Vec::new(),
			spent: Spent::default(),
			quota: None,
			failing: None,
			ran: Vec::new(),
			opened: Vec::new(),
			began: None,
			unfinished: false,
		};
		state.expect_hand_ins(task);
		// Something else moves in its copy before it starts to work.
		state.read_hand_ins(task);
		fs::write(made, "done\n").unwrap();
		let rested = Some(SystemTime::now());
		state.heard(task, turn, Live { rested, ..live });
	});
	trial.until("what it changed", |seen| {
		let notes = audit(seen, task).map(|audit| &audit.changed.notes);
		notes.is_some_and(|notes| notes.iter().any(|changed| changed.note.what == "Print"))
	});
}

#[test]
fn the_audit_has_what_was_checked_and_what_the_person_let_do() {
	let mut trial = Trial::new(raise_fake);
	let task = trial.task();
	trial.say("RUN npm test");
	trial.until("what it ran", |seen| {
		audit(seen, task).is_some_and(|audit| !audit.checked.is_empty())
	});
	trial.until("it has ended", |seen| {
		matches!(seen.desks[&task].now, Now::Idle { .. })
	});

	trial.say("RUN npm publish");
	trial.until("the limit asks", |seen| {
		let ask = seen.desks[&task].ask.as_ref();
		ask.is_some_and(|ask| ask.limit.is_some())
	});
	let question = trial.seen.desks[&task].ask.as_ref().unwrap().question;
	let text = "yes".to_owned();
	change(trial.engine.as_ref().unwrap(), move |state| {
		// There is another one, with its answers in another order.
		let talk = Arc::make_mut(state.data.conversations.get_mut(&task).unwrap());
		talk.entries.push(Arc::new(Entry::Question(Question {
			id: QuestionId(question.0 + 1),
			text: "And this?".into(),
			options: vec!["no".into(), "yes".into()],
			details: Vec::new(),
			about: None,
			reaching: None,
			answer: None,
		})));
		state.note_answer(task, question, "yes");
		let talk = state.data.conversations.get_mut(&task).unwrap();
		Arc::make_mut(talk).entries.pop();
	});
	let said = |seen: &Seen| {
		let limits = audit(seen, task).map(|audit| &audit.limits);
		limits.and_then(|limits| limits.iter().find_map(|acted| acted.allowed))
	};
	trial.until("what it noted", |seen| said(seen).is_some());
	assert_eq!(said(&trial.seen), Some(true));
	trial.send(Command::Answer {
		task,
		question,
		text,
	});
	trial.until("what the person said", |seen| {
		let limits = audit(seen, task).map(|audit| &audit.limits);
		limits.is_some_and(|limits| limits.iter().any(|acted| acted.allowed == Some(true)))
	});
}

#[test]
fn what_a_turn_made_is_under_its_answer_and_what_was_opened_proves_it() {
	let mut trial = Trial::new(raise_fake);
	let account = trial.data().join("account");
	fs::create_dir_all(&account).unwrap();
	image::RgbImage::new(900, 300)
		.save(account.join("drawing.png"))
		.unwrap();
	trial.say("DRAW the plate");
	let task = trial.task();
	let shown = |seen: &Seen| {
		let entries = &seen.conversations.get(&task)?.entries;
		entries.iter().find_map(|entry| match &**entry {
			Entry::Result { name, previews, .. } => Some((name.clone(), previews.clone())),
			_ => None,
		})
	};
	let proven = |seen: &Seen| {
		audit(seen, task).is_some_and(|audit| {
			audit.checked.iter().any(
				|it| matches!(it, Checked::Claim { opened, .. } if !opened.is_empty() && !opened[0].previews.is_empty()),
			)
		})
	};
	trial.until("the result and the proof", |seen| {
		shown(seen).is_some() && proven(seen)
	});
	let (name, previews) = shown(&trial.seen).unwrap();
	assert_eq!(name, "plate.png");
	let [Preview::Image(kept)] = &previews[..] else {
		panic!("{previews:?}");
	};
	assert!(kept.starts_with(trial.data().join("previews")));
	assert_eq!(image::image_dimensions(kept).unwrap(), (600, 200));
	assert!(audit(&trial.seen, task).unwrap().unchecked.is_empty());

	// Closed, its card says the same another day.
	trial.until_it_rests();
	trial.send(Command::CloseTask(task));
	trial.until("it is gone", |seen| seen.world.tasks().next().is_none());
	wait_for(trial.engine.take().unwrap().close());
	let (engine, updates) = open(trial.folder.path(), raise_fake);
	engine.send(Command::Board(BoardCommand::Watch));
	let board = loop {
		if let Ok(Update::Board(board)) = updates.recv_blocking() {
			break board;
		}
	};
	let changed = board.closed[0].card.changed.unwrap();
	assert_eq!(changed.files, Some(1));
}

#[test]
fn what_an_agent_learns_is_shown_where_it_was_and_told_to_the_next_ones() {
	let mut trial = Trial::new(raise_fake);
	let account = trial.data().join("account");
	fs::create_dir_all(&account).unwrap();
	let project = Owner::Project(trial.project());
	let write = |owner, text: &str| {
		let text = text.into();
		Command::Bot(BotCommand::Write {
			owner,
			line: None,
			text,
		})
	};
	trial.send(write(Owner::Person, "Short answers"));
	let lessons = serde_json::json!({ "remember": [
		{ "about": "project", "text": "Prices are in cents" },
		{ "about": "person", "text": "Short answers, in Spanish", "instead_of": "Short answers" },
		{ "about": "person", "text": "short answers." },
	]});
	fs::write(account.join("lessons"), lessons.to_string()).unwrap();
	trial.say("LEARN");
	let task = trial.task();
	trial.until("what it learnt", |seen| {
		let entries = seen.conversations.get(&task).map(|it| &*it.entries);
		let is_it = |it: &&Arc<Entry>| matches!(&***it, Entry::Remembered { .. });
		entries.is_some_and(|it| it.iter().filter(is_it).count() == 2)
	});
	let memory = trial.seen.memory.clone();
	let source = Source::Task(task);
	let of = |owner| memory.of(owner).map(|line| &*line.text).collect::<Vec<_>>();
	assert_eq!(of(project), ["Prices are in cents"]);
	assert_eq!(memory.of(project).next().unwrap().source, source);
	assert_eq!(memory.news(project).count(), 1);
	// What goes to every conversation waits for a yes.
	assert_eq!(of(Owner::Person), ["Short answers"]);
	assert_eq!(memory.proposed[0].text, "Short answers, in Spanish");
	assert_eq!(memory.task_name(task), Some("Imprimir"));
	let private = Folders::new(trial.data(), task).private;
	assert!(!private.join("memory.json").exists());

	trial.say("another");
	trial.until("the answer", |seen| says(seen, task, "closed"));
	assert_eq!(trial.seen.memory.changes.len(), memory.changes.len());
	trial.another_day(raise_fake);
	trial.say("and another");
	trial.until("the other answer", |seen| {
		let entries = seen.conversations.get(&task).map(|it| &*it.entries);
		let last = entries.and_then(|it| it.last());
		last.is_some_and(|last| matches!(&**last, Entry::Agent { text } if text == "closed"))
			&& matches!(seen.desks[&task].now, Now::Idle { .. })
	});
	let asked = fs::read_to_string(account.join("asked")).unwrap();
	let starts: Vec<_> = (asked.lines())
		.filter(|line| line.contains("systemPrompt"))
		.collect();
	assert!(starts[0].contains("Short answers") && !starts[0].contains("in cents"));
	assert!(starts.last().unwrap().contains("Prices are in cents"));
}

fn says(seen: &Seen, task: TaskId, what: &str) -> bool {
	let entries = seen.conversations.get(&task).map(|it| &*it.entries);
	let mut entries = entries.unwrap_or_default().iter();
	entries.any(|entry| matches!(&**entry, Entry::Agent { text } if text == what))
}

fn audit(seen: &Seen, task: TaskId) -> Option<&Audit> {
	seen.reviews.get(&task)?.audit.as_deref()
}

#[test]
fn a_task_goes_on_by_itself_when_the_person_signs_in() {
	let mut trial = Trial::new(raise_fake);
	let out = trial.data().join("account/out");
	fs::create_dir_all(out.parent().unwrap()).unwrap();
	fs::write(&out, "").unwrap();
	trial.say("hello");
	let task = trial.task();
	trial.until("nobody is signed in", |seen| {
		seen.desks.get(&task).is_some_and(|desk| {
			desk.now
				== Now::Gone {
					trouble: Some(Trouble::SignedOut),
				}
		})
	});
	let signs_in = |agent| Message::Apply(Box::new(move |state| state.start_signed_out(agent)));
	fs::remove_file(out).unwrap();
	let inbox = &trial.engine.as_ref().unwrap().inbox;
	inbox.try_send(signs_in(Agent::Codex)).unwrap();
	inbox.try_send(signs_in(Agent::Claude)).unwrap();
	trial.until("the agent answers", |seen| {
		seen.conversations[&task].entries.len() > 1
	});
	assert_eq!(trial.said(), ["> hello", "closed"]);
}

#[test]
fn a_task_waits_for_a_place_and_starts_by_itself() {
	let mut trial = Trial::new(raise_fake);
	let first = trial.task();
	trial.send(Command::ChangeSettings {
		was: Arc::default(),
		to: Settings {
			tasks_at_once: TasksAtOnce(1),
			..Settings::default()
		},
	});
	trial.say("RUN true");
	trial.until("the first works", |seen| {
		seen.desks
			.get(&first)
			.is_some_and(|desk| desk.now == Now::Starting)
	});
	let other = |text: &str| Command::NewTask {
		project: trial.project(),
		text: text.into(),
		agent: Agent::Claude,
		model: None,
		base: crate::Start::CheckedOut,
	};
	trial.send(other("second"));
	trial.until("the second waits", |seen| {
		seen.desks.values().any(|desk| desk.waits)
	});
	trial.until("the second has its answer", |seen| {
		let mut talks = seen
			.conversations
			.iter()
			.filter(|(task, _)| **task != first);
		talks.any(|(_, talk)| talk.entries.len() > 1)
	});
	assert!(trial.seen.desks.values().all(|desk| !desk.waits));
}

#[test]
fn what_an_agent_spends_is_in_its_project() {
	let mut trial = Trial::new(raise_fake);
	let (project, period) = (trial.project(), Period::Month);
	trial.send(Command::CloseTask(trial.task()));
	trial.send(Command::OpenSummary { project, period });
	trial.send(Command::NewTask {
		project,
		text: "Ordena las recetas".into(),
		agent: Agent::Claude,
		model: None,
		base: Start::DefaultBranch,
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
	trial.another_day(raise_fake);
	trial.send(Command::OpenSummary { project, period });
	trial.until("what it spent another day", spent(2_400));
}

#[test]
fn what_is_said_while_it_starts_waits_its_turn() {
	let mut trial = Trial::new(raise_fake);
	trial.say("uno");
	trial.say("dos");
	let task = trial.task();
	trial.until("both answers", |seen| {
		let desk = seen.desks.get(&task);
		// It is also at rest before it has anything to do.
		let entries = seen.conversations.get(&task).map(|it| it.entries.len());
		desk.is_some_and(|desk| desk.unsent == 0 && matches!(desk.now, Now::Idle { .. }))
			&& entries.is_some_and(|entries| entries > 2)
	});
	let said = trial.said();
	assert!(said.contains(&"> uno".into()) && said.contains(&"> dos".into()));
	let asked = fs::read_to_string(trial.data().join("account/asked")).unwrap();
	let at = |text: &str| asked.find(text).unwrap();
	assert!(at("uno") < at("dos"));
}

#[test]
fn another_day_it_goes_on_in_the_same_copy_and_session() {
	let mut trial = Trial::new(raise_fake);
	trial.say("uno");
	trial.until_state(&REVIEW);
	let task = trial.task();
	trial.send(Command::SetMode {
		task,
		mode: Mode::Careful,
	});
	trial.until("the mode", |seen| seen.desks[&task].mode == Mode::Careful);

	trial.another_day(raise_fake);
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
fn what_is_brought_into_a_message_reaches_the_agent_as_it_is_then() {
	let mut trial = Trial::new(raise_fake);
	let file = |path: &str| {
		let path = path.into();
		Written::new([
			Part::Text("mira ".into()),
			Part::Brought(Thing::File { path }),
		])
	};
	trial.say(file("leeme.txt"));
	trial.until_state(&REVIEW);
	// It is only in the copy, which the agent just wrote.
	trial.say(file("made.txt"));
	trial.until("the second answer", |seen| {
		seen.conversations.values().any(|it| it.entries.len() == 4)
	});
	assert_eq!(
		*trial.seen.conversations[&trial.task()].entries[2],
		Entry::Person {
			text: file("made.txt")
		}
	);
	let asked = fs::read_to_string(trial.data().join("account/asked")).unwrap();
	let readme = readme("hola").replace('\n', "\\n");
	assert!(asked.contains(&format!(
		r#"mira `leeme.txt`\n\n<brought file=\"leeme.txt\">\n{readme}</brought>"#
	)));
	assert!(asked.contains(r#"mira `made.txt`\n\n<brought file=\"made.txt\">\ndone\n</brought>"#));
}

#[test]
fn a_closed_task_leaves_the_disk_and_comes_back() {
	let mut trial = Trial::new(raise_fake);
	trial.say("uno");
	trial.until_state(&REVIEW);
	let (task, project) = (trial.task(), trial.project());
	let folders = Folders::new(trial.data(), task);
	let copies = |folders: &Folders| {
		let projects = fs::read_dir(&folders.copies)
			.into_iter()
			.flatten()
			.flatten();
		projects
			.flat_map(|project| fs::read_dir(project.path()).unwrap())
			.count()
	};
	assert_eq!((copies(&folders), folders.private.is_dir()), (1, true));

	trial.send(Command::CloseTask(task));
	trial.send(Command::NewTask {
		project,
		text: "another, so there is one to open with".into(),
		agent: Agent::Claude,
		model: None,
		base: crate::Start::CheckedOut,
	});
	trial.until("the other ends", |seen| {
		seen.world
			.tasks()
			.any(|other| other.id != task && other.state == REVIEW)
	});
	trial.send(Command::DeleteClosedCopies);
	let end = Instant::now() + PATIENCE;
	while folders.private.exists() && Instant::now() < end {
		thread::sleep(Duration::from_millis(20));
	}
	assert_eq!((copies(&folders), folders.private.exists()), (1, false));

	trial.send(Command::Board(BoardCommand::Reopen(task)));
	trial.send(Command::OpenTask(task));
	trial.send(Command::Say {
		task,
		text: "dos".into(),
	});
	trial.until("the agent goes on", |seen| {
		let talk = seen.conversations.get(&task);
		talk.is_some_and(|talk| talk.entries.len() > 3)
			&& seen
				.changes
				.get(&task)
				.is_some_and(|changes| changes.files.first().is_some_and(|file| file.added == 2))
	});
	assert_eq!(copies(&folders), 2);
}

#[test]
fn without_a_wall_nothing_runs() {
	let mut trial = Trial::new(raise_nothing);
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
	trial.another_day(raise_fake);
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
fn a_task_stopped_while_its_agent_starts_gives_its_place_and_keeps_what_was_said() {
	let mut trial = Trial::new(raise_fake);
	let (task, slow) = (trial.task(), trial.leaves("slow"));
	trial.say("uno");
	trial.until_asked("initialize");
	trial.send(Command::Stop(task));
	fs::remove_file(slow).unwrap();
	trial.until("it to be left", |seen| {
		let desk = seen.desks.get(&task);
		desk.is_some_and(|desk| {
			matches!(desk.now, Now::Idle { .. } | Now::Gone { .. }) && desk.unsent == 1
		})
	});
	trial.until_state(&TaskState::Paused);
	assert_eq!(trial.asked("session/prompt"), 0);
	trial.send(Command::Retry(task));
	trial.until_state(&REVIEW);
	assert_eq!(trial.said(), ["> uno", "closed"]);
}

#[test]
fn one_that_is_closed_before_its_copy_comes_goes_on_with_it_later() {
	let mut trial = Trial::new(raise_fake);
	let task = trial.task();
	change(trial.engine.as_ref().unwrap(), move |state| {
		state.say(task, "uno".into());
		state.leave_place(task);
		state.start(task);
	});
	trial.until_state(&REVIEW);
	let copies = fs::read_dir(trial.data().join("copies/recetario")).unwrap();
	assert_eq!(copies.count(), 1);
}

/// It is the work of the agent too, which did it before it came to rest.
#[test]
fn what_is_deleted_is_noted_as_of_when_it_was() {
	let mut trial = Trial::new(raise_fake);
	let task = trial.task();
	trial.say("uno");
	trial.until_it_rests();
	let (tell, told) = std::sync::mpsc::channel();
	change(trial.engine.as_ref().unwrap(), move |state| {
		state.places.of.get_mut(&task).unwrap().watch = crate::desk::Watch::Off;
		fs::remove_file(state.copy_folder(task).unwrap().join("made.txt")).unwrap();
		thread::sleep(Duration::from_millis(50));
		let now = SystemTime::now();
		state.note_edits(task, &crate::Changes::default());
		let fact = state.data.reviews[&task].facts.log.last().cloned().unwrap();
		tell.send((fact, now)).unwrap();
	});
	let (fact, now) = told.recv().unwrap();
	assert!(matches!(&fact.what, What::Edited { path } if path == "made.txt"));
	assert!(now.duration_since(fact.at).unwrap() >= Duration::from_millis(40));
}

/// Each thing is said again the next day, once, and nothing that the agent already had.
#[test]
fn what_the_agent_did_not_receive_is_said_another_day() {
	let mut trial = Trial::new(raise_fake);
	let task = trial.task();
	trial.say("uno");
	trial.until_state(&REVIEW);
	leave_question(&trial, "paper?");
	let offline = trial.leaves("offline");
	let answer = |text: &str| Command::Answer {
		task,
		question: QuestionId(70),
		text: text.into(),
	};
	trial.send(answer("on paper"));
	let waiting = move |count: usize| {
		move |seen: &Seen| {
			let desk = seen.desks.get(&task);
			desk.is_some_and(|desk| {
				desk.unsent == count && !matches!(desk.now, Now::Working { .. })
			})
		}
	};
	trial.until("the answer that failed", waiting(1));
	trial.another_day(raise_fake);
	fs::remove_file(offline).unwrap();
	fs::remove_file(trial.data().join("account/asked")).unwrap();
	trial.send(Command::OpenTask(task));
	trial.until("what waits", waiting(1));
	trial.send(Command::Retry(task));
	trial.until("the answer", |seen| waiting(0)(seen));
	trial.until_asked("paper?\\n\\non paper");
	assert_eq!(trial.asked("uno"), 0);

	// The same when it was closed before the agent began with it.
	trial.until_state(&REVIEW);
	let deaf = trial.leaves("deaf");
	trial.say("dos");
	trial.until_asked("dos");
	trial.another_day(raise_fake);
	fs::remove_file(deaf).unwrap();
	fs::remove_file(trial.data().join("account/asked")).unwrap();
	trial.send(Command::OpenTask(task));
	trial.until("what waits", waiting(1));
	trial.send(Command::Retry(task));
	trial.until("the message", waiting(0));
	trial.until_asked("dos");
	assert_eq!((trial.asked("uno"), trial.asked("paper?")), (0, 0));
	let said = trial.said();
	assert_eq!(said.iter().filter(|said| *said == "> dos").count(), 1);
}

#[test]
fn what_was_not_received_is_read_as_it_was_kept_before() {
	let old = r#"{"unsent": 2, "aside": ["for the reviewer"], "answers": [[4, "on paper"]]}"#;
	let mut kept: Kept = serde_json::from_str(old).unwrap();
	let said = ["one", "two", "for the reviewer", "three"];
	let entries = said.map(|text| Arc::new(Entry::Person { text: text.into() }));
	let conversation = Conversation {
		entries: entries.to_vec(),
		..Conversation::default()
	};
	kept.renew(|| Ok::<_, ()>(conversation)).unwrap();
	let unsent = [
		Unsent::Said("two".into()),
		Unsent::Said("three".into()),
		Unsent::Answer(QuestionId(4), "on paper".into()),
	];
	assert_eq!(kept.unsent, unsent);
	let again: Kept = serde_json::from_str(&serde_json::to_string(&kept).unwrap()).unwrap();
	assert_eq!(again, kept);
}

#[test]
fn a_project_without_git_says_so_and_goes_on_when_it_has_it() {
	let mut trial = Trial::new(raise_fake);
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
	trial.send(Command::BeginGit(trial.project()));
	trial.until_state(&REVIEW);
	assert_eq!(trial.said(), ["> uno", "closed"]);
}

#[test]
fn removing_the_project_ends_its_agents() {
	let mut trial = Trial::new(raise_fake);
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
fn if_the_engine_fails_its_agents_end_and_the_window_hears_it() {
	let mut trial = Trial::new(raise_fake);
	trial.say("uno");
	trial.until_state(&REVIEW);
	let agent = trial.data().join("bin/agent");
	let engine = trial.engine.as_ref().unwrap();
	change(engine, |_| panic!("on purpose, for a test"));
	while trial.updates.recv_blocking().is_ok() {}
	assert!(engine.has_ended());
	let found = Program::new("pgrep").arg("-f").arg(&agent).output();
	assert!(found.unwrap().stdout.is_empty());
}

#[test]
fn an_answer_to_a_question_of_another_day_reaches_the_agent() {
	let mut trial = Trial::new(raise_nothing);
	let task = trial.task();
	let question = Question {
		id: QuestionId(7),
		text: "¿En papel?".into(),
		options: vec!["Sí".into()],
		details: Vec::new(),
		about: None,
		reaching: None,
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

	trial.another_day(raise_fake);
	trial.send(Command::OpenTask(task));
	trial.send(Command::Retry(task));
	trial.until_state(&REVIEW);
	let asked = fs::read_to_string(trial.data().join("account/asked")).unwrap();
	assert!(asked.contains(r#""text":"¿En papel?\n\nSí""#));
}

#[test]
fn what_it_changed_is_read_and_commented_on_while_it_goes_on() {
	let mut trial = Trial::new(raise_fake);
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
				let sent = text
					.as_text()
					.and_then(|text| seen.reviews[&task].sent.get(text));
				matches!(sent, Some(Sent::Notes(_)))
			}
			_ => false,
		});
		said && matches!(&**conversation.entries.last().unwrap(), Entry::Agent { .. })
	});
	trial.until("its answer on the lines", |seen| {
		let notes = &seen.reviews[&task].notes;
		let answer = notes.first().and_then(|note| note.answer.as_deref());
		answer == Some("Por la tarde dice lo mismo")
	});
}

impl Trial {
	fn terminal(&self, command: TerminalCommand) {
		self.send(Command::Terminal(self.task(), command));
	}

	/// Opens one that runs that, as the sign-in of an agent does.
	fn run(&self, name: &str, line: &[&str]) {
		let task = self.task();
		let name = name.to_owned();
		let line = line.iter().map(|word| word.into()).collect();
		let open = Message::Apply(Box::new(move |state| {
			state.open_terminal(task, Some(&name), line);
		}));
		let engine = self.engine.as_ref().unwrap();
		engine.inbox.try_send(open).ok().unwrap();
	}

	fn sessions(&self) -> &[Session] {
		let sessions = self.seen.terminals.get(&self.task());
		sessions.map(|it| &**it).unwrap_or_default()
	}

	/// Waits until the last one is open.
	#[track_caller]
	fn until_open(&mut self, count: usize) -> (SessionId, Opened) {
		let task = self.task();
		self.until("the terminal", |seen| {
			let sessions = seen.terminals.get(&task);
			sessions.is_some_and(|it| {
				it.len() == count && !matches!(it[count - 1].stage, Stage::Opening)
			})
		});
		let last = self.sessions()[count - 1].clone();
		match last.stage {
			Stage::Open(opened) => (last.id, opened),
			other => panic!("{other:?}"),
		}
	}
}

/// The first screen that has that.
#[track_caller]
fn until_shown(opened: &Opened, what: impl Fn(&Screen, &str) -> bool) -> Arc<Screen> {
	let patience = Patience::new();
	let mut last = String::new();
	loop {
		if let Ok(screen) = opened.screens.try_recv() {
			last = text(&screen);
			if what(&screen, &last) {
				return screen;
			}
		}
		patience.rest(format_args!("the screen looked for:\n{last}"));
	}
}

fn text(screen: &Screen) -> String {
	let lines = screen.lines.iter().map(|line| line.text.trim_end());
	lines.collect::<Vec<_>>().join("\n")
}

fn is_running(what: &str) -> bool {
	let found = Program::new("pgrep").arg("-f").arg(what).output();
	!found.unwrap().stdout.is_empty()
}

#[test]
fn a_project_has_terminals_of_its_own_behind_a_wall_in_its_folder() {
	let mut trial = Trial::new(raise_fake);
	let project = trial.seen.world.projects[0].clone();
	let id = TaskId::terminals_of(project.id);
	let outside = trial.data().join("outside");
	trial.send(Command::Terminal(id, TerminalCommand::Open));
	trial.until("the terminal", |seen| {
		let sessions = seen.terminals.get(&id);
		sessions
			.is_some_and(|it| matches!(it[..], [ref one] if matches!(one.stage, Stage::Open(_))))
	});
	let Stage::Open(opened) = trial.seen.terminals[&id][0].stage.clone() else {
		unreachable!("it is open");
	};
	opened.terminal.text(format!(
		"echo x > '{}' || echo clo\"\"sed; echo mio > hecho.txt; echo do\"\"ne\n",
		outside.display()
	));
	until_shown(&opened, |_, text| text.contains("done"));
	assert!(!outside.exists());
	assert!(project.path.join("hecho.txt").exists());
	assert_eq!(trial.seen.desks.get(&id), None);

	let session = trial.seen.terminals[&id][0].id;
	trial.send(Command::Terminal(id, TerminalCommand::Close(session)));
	trial.until("none", |seen| seen.terminals[&id].is_empty());
}

#[test]
fn a_terminal_needs_no_agent_and_is_behind_the_wall() {
	let mut trial = Trial::new(raise_fake);
	trial.terminal(TerminalCommand::Open);
	let (_, opened) = trial.until_open(1);
	let task = trial.task();
	until_shown(&opened, |_, text| text.contains("imprimir $"));
	opened
		.terminal
		.text("echo x > \"$OUTSIDE\" || echo clo\"\"sed; echo mio > hecho.txt\n");
	until_shown(&opened, |_, text| text.contains("closed"));
	assert!(!trial.data().join("outside").exists());
	// The person works in the same copy as the agent would, and it shows.
	trial.until("the changes", |seen| {
		let changes = seen.changes.get(&task);
		changes.is_some_and(|it| it.files.iter().any(|file| file.path == "hecho.txt"))
	});
	assert_eq!(trial.seen.desks.get(&task), None);
}

#[test]
fn the_agent_and_the_terminals_share_one_wall() {
	let mut trial = Trial::new(raise_fake);
	trial.run("uno", &["/bin/sh", "-c", "echo $TMPDIR; cat"]);
	let (_, opened) = trial.until_open(1);
	trial.say("imprime");
	trial.until_state(&REVIEW);
	trial.run("dos", &["/bin/sh", "-c", "echo $TMPDIR; cat"]);
	let (_, other) = trial.until_open(2);
	let folder = |opened| text(&until_shown(opened, |_, text| text.contains("astreo-")));
	assert_eq!(folder(&opened), folder(&other));
	let names: Vec<_> = trial
		.sessions()
		.iter()
		.map(|it| it.name.as_deref())
		.collect();
	assert_eq!(names, [Some("uno"), Some("dos")]);
}

#[test]
fn what_came_out_of_a_terminal_is_brought_to_the_agent() {
	let mut trial = Trial::new(raise_fake);
	let task = trial.task();
	trial.run("uno", &["/bin/sh", "-c", "echo primero; cat"]);
	let (_, first) = trial.until_open(1);
	until_shown(&first, |_, text| text.contains("primero"));
	trial.run("dos", &["/bin/sh", "-c", "echo tres errores; cat"]);
	let (_, second) = trial.until_open(2);
	until_shown(&second, |_, text| text.contains("tres errores"));
	trial.send(Command::Reach(Reach::FromTask(task)));
	trial.until("the terminal at hand", |seen| seen.terminal_at_hand);

	trial.say(Written::new([
		Part::Text("arregla ".into()),
		Part::Brought(Thing::Terminal),
	]));
	trial.until_state(&REVIEW);
	let asked = fs::read_to_string(trial.data().join("account/asked")).unwrap();
	assert!(asked.contains("tres errores"), "{asked}");
	assert!(!asked.contains("primero"), "{asked}");
}

#[test]
fn a_terminal_that_ends_says_how_and_starts_again() {
	let mut trial = Trial::new(raise_fake);
	trial.run("entrar", &["/bin/sh", "-c", "echo hola; exit 3"]);
	let (id, opened) = trial.until_open(1);
	let screen = until_shown(&opened, |screen, _| screen.exit.is_some());
	assert_eq!(screen.exit, Some(Exit::Code(3)));
	assert_eq!(text(&screen).trim_end(), "hola");

	let first = opened.terminal;
	trial.terminal(TerminalCommand::Again(id));
	let task = trial.task();
	trial.until("another", |seen| {
		let Stage::Open(opened) = &seen.terminals[&task][0].stage else {
			return false;
		};
		!Arc::ptr_eq(&opened.terminal, &first)
	});
	let (same, opened) = trial.until_open(1);
	assert_eq!(same, id);
	until_shown(&opened, |screen, _| screen.exit == Some(Exit::Code(3)));
}

#[test]
fn terminals_have_names_and_numbers() {
	let mut trial = Trial::new(raise_fake);
	for count in 1..=3 {
		trial.run("", &["/bin/cat"]);
		trial.until_open(count);
	}
	let ids: Vec<_> = trial.sessions().iter().map(|it| it.id).collect();
	trial.terminal(TerminalCommand::Rename(ids[0], "  servidor ".into()));
	trial.terminal(TerminalCommand::Close(ids[1]));
	let task = trial.task();
	trial.until("two", |seen| seen.terminals[&task].len() == 2);
	trial.terminal(TerminalCommand::Open);
	trial.until_open(3);
	let known: Vec<_> = trial
		.sessions()
		.iter()
		.map(|it| (it.number, it.name.as_deref().unwrap_or_default()))
		.collect();
	assert_eq!(known, [(1, "servidor"), (3, ""), (2, "")]);
}

#[test]
fn nothing_of_a_terminal_goes_on_after_its_task() {
	let mut trial = Trial::new(raise_fake);
	let mark = trial.data().join("made-to-stay").display().to_string();
	// It doesn't hear that the terminal is gone, and it leaves another one behind.
	let script = format!(
		"trap '' HUP TERM; (trap '' HUP TERM; : {mark}; sleep 500) & : {mark}; echo on; cat; sleep 500"
	);
	trial.run("servidor", &["/bin/sh", "-c", &script]);
	let (_, opened) = trial.until_open(1);
	until_shown(&opened, |_, text| text.contains("on"));
	assert!(is_running(&mark));
	let task = trial.task();
	trial.send(Command::CloseTask(task));
	trial.until("no terminals", |seen| seen.terminals[&task].is_empty());
	trial.engine = None;
	while trial.updates.recv_blocking().is_ok() {}
	assert!(!is_running(&mark));
	assert!(opened.screens.is_closed());
}

#[test]
fn a_terminal_without_a_wall_does_not_run() {
	let mut trial = Trial::new(raise_nothing);
	trial.terminal(TerminalCommand::Open);
	let task = trial.task();
	trial.until("why not", |seen| {
		let sessions = seen.terminals.get(&task);
		sessions
			.is_some_and(|it| matches!(it[0].stage, Stage::Failed(Halt::Wall(WallError::Leaks))))
	});
	// The agent was not asked for, so it has nothing to say.
	assert!(!trial.seen.desks.contains_key(&task));
}

#[test]
fn a_program_that_is_not_there_says_so() {
	let mut trial = Trial::new(raise_fake);
	trial.run("entrar", &["astreo-has-no-such-program"]);
	let task = trial.task();
	trial.until("why not", |seen| {
		let sessions = seen.terminals.get(&task);
		let missing = Halt::Terminal(std::io::ErrorKind::NotFound);
		sessions.is_some_and(|it| matches!(&it[0].stage, Stage::Failed(halt) if *halt == missing))
	});
}

#[test]
fn what_is_closed_says_whether_it_came_to_something() {
	use Closing::{ByPerson, Discarded};
	fn closed(trial: &mut Trial, task: TaskId, how: Closing) {
		trial.send(Command::CloseTask(task));
		trial.send(Command::OpenTasks(trial.project()));
		trial.until("how it ended", |seen| {
			let page = seen.tasks_page.as_ref();
			page.is_some_and(|page| {
				page.closed
					.iter()
					.any(|it| it.task == task && it.how == how)
			})
		});
	}
	let mut trial = Trial::new(raise_fake);
	// Nobody has said anything to it yet.
	let task = trial.task();
	closed(&mut trial, task, Discarded);

	let another = |trial: &mut Trial| {
		trial.send(Command::NewTask {
			project: trial.project(),
			text: "Ordena las recetas".into(),
			agent: Agent::Claude,
			model: None,
			base: Start::DefaultBranch,
		});
		trial.until_state(&REVIEW);
		trial.task()
	};
	let task = another(&mut trial);
	closed(&mut trial, task, Discarded);

	// The person does the same by hand in what they have.
	let task = another(&mut trial);
	let project = trial.folder.path().join("recetario");
	fs::write(project.join("made.txt"), "done\n").unwrap();
	for arguments in [&["add", "made.txt"][..], &["commit", "-qm", "the same"]] {
		let done = Program::new("git")
			.arg("-C")
			.arg(&project)
			.args(["-c", "user.name=Ada", "-c", "user.email=ada@example.com"])
			.args(arguments)
			.status();
		assert!(done.unwrap().success());
	}
	closed(&mut trial, task, ByPerson);
}
