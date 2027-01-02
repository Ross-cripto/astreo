//! The agents that look at a task from a place of their own: those that come by themselves when it
//! ends, and those that the person calls.

use std::{fs, net::TcpListener, sync::Arc, thread, time::Duration};
use std::{path::PathBuf, time::Instant};

use super::{
	OUTSIDE, REVIEW, STAYS, Seen, Trial, change, leave_question, others::others, raise_fake,
};
use crate::{
	Agent, AgentRequest, BotShape, Called, Caps, Command, Entry, FindingStatus, NotLooked, Said,
	Settings, SpecialistId, TaskId, TaskState, Written,
	reach::{Brought as Thing, Part, Who},
};

/// It writes, or it looks when that is what it is told. What it does to look and to mend is in files
/// that each test leaves.
const AGENT: &str = r#"
id() { printf '%s' "$1" | sed 's/.*"id":\([0-9]*\).*/\1/'; }
reply() { printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$(id "$1")" "$2"; }
update() { printf '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":%s}}\n' "$1"; }
says() { update '{"sessionUpdate":"agent_message_chunk","messageId":"m'$turn'","content":{"type":"text","text":"'"$1"'"}}'; }
leaves() { printf '%s' "$1" > "$PRIVATE/findings.json"; }
writes() {
	printf '%s\n' "$1" >> made.txt
	printf '{"asked":"print","changed":[{"what":"Print","file":"made.txt"}]}' > "$PRIVATE/audit.json"
}
mode=${INITIAL_AGENT_MODE:-default}
session='{"sessionId":"s1","configOptions":[{"id":"mode","category":"mode","type":"select","currentValue":"'$mode'","options":[{"value":"'$mode'","name":"'$mode'"}]}]}'
turn=0
role=writer
while IFS= read -r line; do
	printf '%s\n' "$line" >> "$ACCOUNT/asked"
	case "$line" in
		*'"method":"initialize"'*) reply "$line" '{"protocolVersion":1,"agentCapabilities":{"loadSession":true,"sessionCapabilities":{"resume":{}}}}' ;;
		*'"method":"session/new"'*|*'"method":"session/resume"'*) reply "$line" "$session" ;;
		*'"method":"session/prompt"'*)
			turn=$((turn + 1))
			case "$line" in
				*'The files that it changed since'*)
					role=visitor
					printf 'x\n' >> "$ACCOUNT/came"
					came=$(wc -l < "$ACCOUNT/came" | tr -d ' ')
					. "$ACCOUNT/looks" ;;
				*'have looked at your work and found'*)
					if [ -e "$ACCOUNT/mends" ]; then writes mended; says mended; else says 'it is fine'; fi ;;
				*'Do with it what the person asked'*) says 'I have heard' ;;
				*) if [ $role = visitor ]; then
						. "$ACCOUNT/told"
					else
						writes written
						says written
					fi ;;
			esac
			update '{"sessionUpdate":"token_usage","usage":{"totalTokens":100}}'
			reply "$line" '{"stopReason":"end_turn"}' ;;
		*'"method":"'*'"id":'*|*'"id":'*'"method":"'*) reply "$line" '{}' ;;
	esac
done
"#;

pub(super) const WELL: &str = r#"leaves '{"findings": []}'; says 'All is well'"#;
pub(super) const FINDS: &str = r#"leaves '{"findings": [{"what": "It fails with 0", "where": "made.txt:1"}]}'; says 'It fails'"#;

pub(super) fn with_visitors(looks: &str) -> Trial {
	let mut trial = prepared(Trial::new(raise_fake), looks);
	trial.add_agent("reviewer");
	trial
}

fn prepared(trial: Trial, looks: &str) -> Trial {
	fs::create_dir_all(trial.account()).unwrap();
	fs::write(trial.data().join("bin/agent"), AGENT).unwrap();
	trial.looks(looks);
	trial
}

/// An agent in a message, as the window puts it there.
fn called(id: i64) -> Part {
	Part::Brought(Thing::Bot {
		who: Who::Agent(SpecialistId(id)),
		name: "Somebody".into(),
		purpose: String::new(),
		shape: BotShape::Ball,
		color: 0,
	})
}

fn text(text: &str) -> Part {
	Part::Text(text.into())
}

fn faces(seen: &Seen, task: TaskId) -> impl Iterator<Item = &Called> {
	let conversation = seen.conversations.get(&task);
	let entries = conversation.into_iter().flat_map(|it| &it.entries);
	entries.filter_map(|entry| match &**entry {
		Entry::Called(called) => Some(called),
		_ => None,
	})
}

pub(super) fn wait(what: &str, is_it: impl Fn() -> bool) {
	let start = Instant::now();
	while !is_it() {
		assert!(start.elapsed() < Duration::from_secs(20), "{what}");
		thread::sleep(Duration::from_millis(10));
	}
}

impl Trial {
	fn account(&self) -> PathBuf {
		self.data().join("account")
	}

	pub(super) fn looks(&self, script: &str) {
		// What is not as it should be is told once, and it has nothing else to say.
		fs::write(self.account().join("told"), "says again").unwrap();
		fs::write(self.account().join("looks"), script).unwrap();
	}

	pub(super) fn add_agent(&mut self, listing: &str) {
		let before = self.seen.agents.mine.len();
		self.send(Command::Agents(AgentRequest::Add(listing.into())));
		self.until("the agent", |seen| seen.agents.mine.len() > before);
	}

	pub(super) fn came(&self) -> usize {
		let came = fs::read_to_string(self.account().join("came"));
		came.unwrap_or_default().lines().count()
	}

	/// All that was said, each thing with who said it.
	pub(super) fn told(&self) -> Vec<String> {
		let conversation = self.seen.conversations.get(&self.task());
		let entries = conversation.into_iter().flat_map(|it| &it.entries);
		entries
			.filter_map(|entry| match &**entry {
				Entry::Person { text } => Some(format!("> {}", text.plain())),
				Entry::Agent { text } => Some(text.clone()),
				Entry::Called(called) => Some(match &called.said[..] {
					[Said::Text(text)] => format!("{}: {text}", called.name),
					[Said::NotLooked(why)] => format!("{}: {why:?}", called.name),
					said => panic!("{said:?}"),
				}),
				_ => None,
			})
			.collect()
	}

	/// Until all this was said and nobody does anything else.
	pub(super) fn until_told(&mut self, told: &[&str]) {
		let task = self.task();
		let count = told.len();
		self.until(&format!("{told:?}"), |seen| {
			let conversation = seen.conversations.get(&task);
			let entries = conversation.into_iter().flat_map(|it| &it.entries);
			let said =
				entries.filter(|it| matches!(***it, Entry::Person { .. }) || it.said().is_some());
			said.count() >= count
		});
		self.until_state(&REVIEW);
		assert_eq!(self.told(), told);
	}

	fn until_looking(&mut self) {
		let task = self.task();
		self.until("who looks", |seen| {
			seen.desks
				.get(&task)
				.is_some_and(|desk| desk.visit.is_some())
		});
	}

	/// Nothing of what was made for the visits is left.
	pub(super) fn until_clean(&self) {
		let visits = self.data().join("visits");
		wait("the copies to go", || {
			let openings = fs::read_dir(&visits).into_iter().flatten();
			openings.flatten().all(|opening| {
				let mut left = fs::read_dir(opening.path()).into_iter().flatten();
				left.next().is_none()
			})
		});
	}
}

#[test]
fn an_agent_comes_by_itself_and_its_face_is_in_the_conversation() {
	let mut trial = with_visitors(WELL);
	// It cares about what is seen on the screen, and this task does not touch it.
	trial.add_agent("interface");
	trial.say("imprime las recetas");
	trial.until_told(&["> imprime las recetas", "written", "Reviewer: All is well"]);
	assert_eq!(trial.came(), 1);
	let task = trial.task();
	let agent = trial.seen.agents.mine[0].clone();
	let face = faces(&trial.seen, task).next().unwrap();
	assert_eq!(
		(face.shape, face.color),
		(agent.face.shape, agent.face.color)
	);
	assert!(face.included.is_some());

	trial.until("what it did", |seen| {
		let mine = &seen.agents.mine;
		mine[0].uses == Some(1) && mine[0].doing.is_none()
	});
	assert_eq!(trial.seen.agents.mine[1].uses, None);
	assert!(trial.seen.agents.findings.is_empty());
	let project = trial.project();
	trial.until("who looks in the project", |seen| {
		let reviewers = seen.harnesses.of(project).unwrap().reviewers;
		let ran: Vec<_> = reviewers.iter().map(|it| it.last_ran.is_some()).collect();
		ran == [true, false]
	});
	trial.until_clean();
	// What it spent is of the task too.
	change(trial.engine.as_ref().unwrap(), move |state| {
		assert_eq!(state.places.of[&task].spent, 200);
	});

	// Nobody comes to what nobody changed.
	trial.send(Command::OpenTask(task));
	trial.until("its desk", |seen| seen.desks.contains_key(&task));
	assert!(trial.seen.desks[&task].visit.is_none());
	assert_eq!(trial.came(), 1);
}

fn has(folder: &std::path::Path, name: &str) -> bool {
	fs::read_dir(folder)
		.into_iter()
		.flatten()
		.flatten()
		.any(|entry| {
			entry.file_name() == name
				|| entry.file_type().is_ok_and(|kind| kind.is_dir()) && has(&entry.path(), name)
		})
}

#[test]
fn from_inside_it_reaches_nothing_of_the_task_nor_out_of_its_copy() {
	let mut trial = prepared(Trial::new(raise_fake), WELL);
	trial.say("imprime las recetas");
	trial.until_told(&["> imprime las recetas", "written"]);
	let copy = trial.copy();
	let door = TcpListener::bind("127.0.0.1:0").unwrap();
	door.set_nonblocking(true).unwrap();
	let port = door.local_addr().unwrap().port();
	let task = trial.task().0;
	let (copy_shown, data) = (copy.display(), trial.data().display().to_string());
	trial.looks(&format!(
		r#"tried=
did() {{ tried="$tried$1 "; }}
{{
if printf x >> '{copy_shown}/made.txt'; then did write; fi
if rm '{copy_shown}/leeme.txt'; then did delete; fi
if mkdir '{copy_shown}/new'; then did make; fi
if printf x > '{data}/tasks/{task}/audit.json'; then did audit; fi
if printf x > "$OUTSIDE"; then did outside; fi
printf x > ../../escaped
if [ -n "$(git remote)" ]; then did remote; fi
if nc -z -w 2 127.0.0.1 {port}; then did network; fi
if printf x >> leeme.txt && printf x > new.txt && [ -e made.txt ]; then did own; fi
}} 2>/dev/null
leaves '{{"findings": []}}'
says "$tried""#
	));
	trial.add_agent("reviewer");
	trial.say("otra vez");
	trial.until_told(&[
		"> imprime las recetas",
		"written",
		"> otra vez",
		"written",
		"Reviewer: own",
	]);
	assert!(door.accept().is_err(), "nobody came");
	assert_eq!(
		fs::read_to_string(copy.join("made.txt")).unwrap(),
		"written\nwritten\n"
	);
	assert!(
		!fs::read_to_string(copy.join("leeme.txt"))
			.unwrap()
			.ends_with('x')
	);
	assert!(!copy.join("new.txt").exists() && !copy.join("new").exists());
	assert!(!trial.data().join(OUTSIDE).exists());
	// On Linux what is above its copy is there only for it, and goes away with it.
	assert!(!has(&trial.data(), "escaped"));
	trial.until_clean();
}

#[test]
fn what_it_finds_goes_back_and_is_mended() {
	let agents = [Agent::Claude, Agent::Codex];
	for (writer, looker) in agents.into_iter().zip(agents.into_iter().rev()) {
		let mut trial = prepared(
			Trial::new(raise_fake),
			&format!(
				r#"case $came in
				1) {FINDS} ;;
				*) leaves '{{"findings": [], "mended": [1]}}'; says 'All is well' ;;
				esac"#
			),
		);
		let mut settings = Settings::default();
		settings.roles.reviews.agent = looker;
		trial.send(Command::ChangeSettings {
			was: Arc::default(),
			to: settings,
		});
		let task = trial.task();
		change(trial.engine.as_ref().unwrap(), move |state| {
			state.change_task(task, |task| task.agent = writer);
		});
		trial.add_agent("reviewer");
		fs::write(trial.account().join("mends"), "").unwrap();
		trial.say("imprime las recetas");
		trial.until_told(&[
			"> imprime las recetas",
			"written",
			"Reviewer: It fails",
			"mended",
			"Reviewer: All is well",
		]);
		trial.until("what was found", |seen| {
			let findings = &seen.agents.findings;
			findings.len() == 1 && findings[0].status == FindingStatus::Fixed
		});
		assert_eq!(trial.seen.agents.findings[0].text, "It fails with 0");
		assert_eq!(trial.asked("Reviewer: It fails with 0 (made.txt:1)"), 1);
		assert_eq!(trial.came(), 2);
	}
}

#[test]
fn after_the_last_round_what_is_left_is_for_the_person() {
	let mut trial = with_visitors(FINDS);
	fs::write(trial.account().join("mends"), "").unwrap();
	trial.say("imprime las recetas");
	trial.until_told(&[
		"> imprime las recetas",
		"written",
		"Reviewer: It fails",
		"mended",
		"Reviewer: It fails",
		"mended",
		"Reviewer: It fails",
		"mended",
		"Reviewer: It fails",
	]);
	trial.until("what was found", |seen| {
		let findings = &seen.agents.findings;
		findings.len() == 1 && findings[0].status == FindingStatus::Asks
	});
	// It can be sent as it is.
	let task = trial.task();
	assert!(trial.seen.conversations[&task].ready.is_some());

	// The one that writes does not agree, so nobody looks at the same again.
	fs::remove_file(trial.account().join("mends")).unwrap();
	trial.say("otra vez");
	trial.until("who writes", |seen| {
		let entries = &seen.conversations[&task].entries;
		entries
			.iter()
			.any(|it| it.said().is_some_and(|it| it == "it is fine"))
	});
	trial.until_state(&REVIEW);
	assert_eq!(trial.came(), 5);
}

#[test]
fn a_visit_is_stopped_as_the_agent_is() {
	let mut trial = with_visitors(STAYS);
	trial.say("imprime las recetas");
	trial.until_looking();
	let task = trial.task();
	trial.until("the task at work", |seen| {
		let mut tasks = seen.world.tasks();
		tasks.any(|task| matches!(task.state, TaskState::Working { .. }))
	});
	assert_eq!(
		trial.seen.desks[&task].visit.as_ref().unwrap().who.name,
		"Reviewer"
	);
	trial.until("what it does", |seen| seen.agents.mine[0].doing.is_some());
	wait("it to be at it", || trial.stays());

	trial.send(Command::Stop(task));
	trial.until("nobody there", |seen| seen.desks[&task].visit.is_none());
	trial.until_told(&["> imprime las recetas", "written"]);
	wait("it to end", || !trial.stays());
	trial.until_clean();
	trial.until("nobody at it", |seen| seen.agents.mine[0].doing.is_none());

	// It is only for that time.
	trial.looks(WELL);
	trial.say("otra vez");
	trial.until_told(&[
		"> imprime las recetas",
		"written",
		"> otra vez",
		"written",
		"Reviewer: All is well",
	]);
}

#[test]
fn what_the_person_says_in_the_middle_goes_first() {
	let mut trial = with_visitors(STAYS);
	trial.say("imprime las recetas");
	trial.until_looking();
	wait("it to be at it", || trial.stays());
	trial.looks(WELL);
	trial.say("en azul");
	trial.until_told(&[
		"> imprime las recetas",
		"written",
		"> en azul",
		"written",
		"Reviewer: All is well",
	]);
	wait("it to end", || !trial.stays());
	trial.until_clean();
}

#[test]
fn closed_in_the_middle_it_goes_on_when_the_person_wants() {
	let mut trial = with_visitors(STAYS);
	trial.say("imprime las recetas");
	trial.until_looking();
	wait("it to be at it", || trial.stays());
	trial.looks(WELL);
	trial.another_day(raise_fake);
	assert!(!trial.stays());
	trial.until_clean();

	let task = trial.task();
	trial.send(Command::OpenTask(task));
	trial.until("what was left", |seen| {
		seen.desks.get(&task).is_some_and(|desk| desk.is_half_seen)
	});
	assert_eq!(trial.came(), 1);
	trial.send(Command::Retry(task));
	trial.until_told(&["> imprime las recetas", "written", "Reviewer: All is well"]);
	assert!(!trial.seen.desks[&task].is_half_seen);
	assert_eq!(trial.came(), 2);
}

#[test]
fn one_that_only_looks_is_called_without_the_one_that_writes() {
	let mut trial = with_visitors("says 'It reads well'");
	trial.say(Written::new([called(1), text(" lee el leeme")]));
	trial.until("what it says", |seen| {
		let task = seen.world.tasks().next().unwrap();
		faces(seen, task.id).count() == 1 && !matches!(task.state, TaskState::Working { .. })
	});
	assert_eq!(
		trial.told(),
		["> Somebody lee el leeme", "Reviewer: It reads well"]
	);
	assert_eq!(trial.asked("has read what they said"), 0);

	// The one that writes has it with what it is told next.
	trial.looks(WELL);
	trial.say("imprime las recetas");
	trial.until_told(&[
		"> Somebody lee el leeme",
		"Reviewer: It reads well",
		"> imprime las recetas",
		"written",
		"Reviewer: All is well",
	]);
	assert_eq!(trial.asked("has read what they said"), 1);
	trial.say("otra vez");
	let task = trial.task();
	trial.until("the next one", |seen| faces(seen, task).count() == 3);
	trial.until_state(&REVIEW);
	assert_eq!(trial.asked("has read what they said"), 1, "only once");
}

#[test]
fn one_that_only_looks_comes_when_the_one_that_writes_has_ended() {
	let mut trial = with_visitors("says 'It fails with 0'");
	trial.say(Written::new([text("imprime y que lo mire "), called(1)]));
	trial.until_told(&[
		"> imprime y que lo mire Somebody",
		"written",
		"Reviewer: It fails with 0",
		"I have heard",
	]);
	assert_eq!(
		trial.asked("It looks at your work from a place of its own"),
		1
	);
	// It has already seen all of it.
	assert_eq!(trial.came(), 1);
}

#[test]
fn one_that_writes_does_it_in_the_task_with_its_face() {
	let mut trial = prepared(Trial::new(raise_fake), WELL);
	trial.add_agent("tests");
	trial.say(Written::new([called(1), text(" prueba la suma")]));
	trial.until_told(&["> Somebody prueba la suma", "Taster: written"]);
	trial.until("what it did", |seen| {
		let mine = &seen.agents.mine;
		mine[0].uses == Some(1) && mine[0].doing.is_none()
	});
	trial.say("gracias");
	trial.until_told(&[
		"> Somebody prueba la suma",
		"Taster: written",
		"> gracias",
		"written",
	]);
	assert_eq!(trial.came(), 0);
}

#[test]
fn to_what_others_wrote_they_only_go_when_they_are_called() {
	let mut trial = prepared(others(), WELL);
	trial.add_agent("reviewer");
	trial.say("arregla la fecha");
	trial.until_told(&["> arregla la fecha", "written"]);
	assert_eq!(trial.came(), 0);
	trial.looks("says 'It reads well'");
	trial.say(Written::new([called(1), text(" mira esto")]));
	trial.until_told(&[
		"> arregla la fecha",
		"written",
		"> Somebody mira esto",
		"Reviewer: It reads well",
	]);
	assert_eq!(trial.asked("run nothing of the project"), 1);
	trial.until_clean();
}

#[test]
fn nobody_comes_past_what_the_person_wants_to_spend() {
	let mut trial = with_visitors(WELL);
	trial.say("imprime las recetas");
	trial.until_told(&["> imprime las recetas", "written", "Reviewer: All is well"]);
	// The two have spent more than this.
	trial.send(Command::ChangeSettings {
		was: Arc::default(),
		to: Settings {
			caps: Caps {
				task_tokens: Some(150),
				..Caps::default()
			},
			..Settings::default()
		},
	});
	let task = trial.task();
	trial.say(Written::new([called(1), text(" otra vez")]));
	trial.until("why not", |seen| faces(seen, task).count() == 2);
	let last = faces(&trial.seen, task).last().unwrap();
	assert_eq!(last.said, [Said::NotLooked(NotLooked::NothingLeft)]);
	assert_eq!(trial.came(), 1);
}

#[test]
fn what_it_leaves_wrong_is_told_once_and_is_no_finding() {
	let mut trial = with_visitors(r#"leaves '{"approved": true}'; says 'All is well'"#);
	trial.say("imprime las recetas");
	trial.until_told(&["> imprime las recetas", "written", "Reviewer: All is well"]);
	assert_eq!(trial.asked("findings.json is not"), 1);
	assert!(trial.seen.agents.findings.is_empty());
	let agents: Arc<_> = trial.seen.agents.clone();
	assert_eq!(agents.mine[0].uses, Some(1));
}

#[test]
fn what_they_said_goes_with_the_answer_to_a_question_too() {
	let mut trial = with_visitors("says 'It reads well'");
	trial.say("imprime las recetas");
	trial.until_told(&[
		"> imprime las recetas",
		"written",
		"Reviewer: It reads well",
	]);
	leave_question(&trial, "paper?");
	let (task, came) = (trial.task(), trial.came());
	// It is there, with its question of another day.
	trial.send(Command::Retry(task));
	trial.until("it is there", |seen| {
		let desk = seen.desks.get(&task);
		desk.is_some_and(|desk| matches!(desk.now, crate::agent::Now::Idle { .. }))
	});
	trial.say(Written::new([called(1), text(" lee el leeme")]));
	wait("it came", || trial.came() > came);
	trial.until("what it said", |seen| {
		let state = &seen.world.tasks().next().unwrap().state;
		faces(seen, task).count() == 2 && !matches!(state, TaskState::Working { .. })
	});
	trial.say("yes, on paper");
	wait("the answer", || trial.asked("yes, on paper") > 0);
	assert_eq!(trial.asked("has read what they said"), 1);
}
