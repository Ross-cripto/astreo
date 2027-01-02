//! What stops a task before it spends more than the person wants, and how it goes on.

use crate::testing::PATIENCE;
use std::{
	fs,
	sync::Arc,
	thread,
	time::{Duration, SystemTime},
};

use super::{Seen, Trial, change, raise_fake};
use crate::{
	Agent, Cap, Caps, Command, Entry, Halt, Mark, Quiet, Settings, TaskId, TaskState, Update,
	WeekCaps,
	agent::{Now, Quota, Window},
	project::Period,
};

/// It works until it is told to stop, except with what it is told to do in capitals.
const AGENT: &str = r#"
id() { printf '%s' "$1" | sed 's/.*"id":\([0-9]*\).*/\1/'; }
reply() { printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$(id "$1")" "$2"; }
update() { printf '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":%s}}\n' "$1"; }
says() { update '{"sessionUpdate":"agent_message_chunk","messageId":"'$1'","content":{"type":"text","text":"'$2'"}}'; }
spends() { update '{"sessionUpdate":"token_usage","usage":{"totalTokens":'$1'}}'; }
fails() { update '{"sessionUpdate":"tool_call","toolCallId":"'$1'","title":"make","kind":"execute","status":"failed","rawInput":{"command":"make"},"content":[{"type":"content","content":{"type":"text","text":"no rule"}}]}'; }
session='{"sessionId":"s1","configOptions":[{"id":"mode","category":"mode","type":"select","currentValue":"default","options":[{"value":"default","name":"default"}]}]}'
turn=0
while IFS= read -r line; do
	printf '%s\n' "$line" >> "$ACCOUNT/asked"
	case "$line" in
		*'"method":"initialize"'*) reply "$line" '{"protocolVersion":1,"agentCapabilities":{"loadSession":true,"sessionCapabilities":{"resume":{}}}}' ;;
		*'"method":"session/new"'*|*'"method":"session/resume"'*) reply "$line" "$session" ;;
		*'"method":"session/cancel"'*) reply "$prompt" '{"stopReason":"cancelled"}' ;;
		*'"method":"session/prompt"'*)
			prompt=$line
			turn=$((turn + 1))
			says "m$turn" "turn$turn"
			case "$line" in
				*'left off'*) says "n$turn" continued; reply "$line" '{"stopReason":"end_turn"}' ;;
				*'SPEND and FAIL'*) spends 600; spends 600; fails a; fails b; fails c ;;
				*SPEND*) spends 600; spends 600 ;;
				*FAIL*) fails "a$turn"; fails "b$turn"; fails "c$turn" ;;
				*QUOTA*) printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32003,"message":"Quota exceeded"}}\n' "$(id "$line")" ;;
				*EDIT*) printf "$turn" > made.txt ;;
				*'not take your work'*) printf 'done' > mended.txt; reply "$line" '{"stopReason":"end_turn"}' ;;
				*CHANGE*) printf "$turn" > made.txt; reply "$line" '{"stopReason":"end_turn"}' ;;
				*WORK*) ;;
				*) reply "$line" '{"stopReason":"end_turn"}' ;;
			esac ;;
		*'"method":"'*'"id":'*|*'"id":'*'"method":"'*) reply "$line" '{}' ;;
	esac
done
"#;

fn trial(caps: Caps) -> Trial {
	let trial = Trial::new(raise_fake);
	fs::write(trial.data().join("bin/agent"), AGENT).unwrap();
	trial.send(Command::ChangeSettings {
		was: Arc::default(),
		to: Settings {
			caps,
			// What is told at night waits for the morning.
			quiet: Quiet {
				on: false,
				..Quiet::default()
			},
			..Settings::default()
		},
	});
	trial
}

fn week(used: f32, renews_in: u64) -> Quota {
	let now = SystemTime::now();
	Quota {
		hours: None,
		week: Some(Window {
			used,
			renews_at: Some(now + Duration::from_secs(renews_in)),
			seen_at: now,
		}),
	}
}

const DAY: u64 = 24 * 3600;

impl Trial {
	/// As if one of its tasks had told it.
	fn hears(&self, quota: Quota) {
		change(self.engine.as_ref().unwrap(), move |state| {
			state.hear_quota(Agent::Claude, quota);
		});
	}

	fn days_pass(&self, days: u64) {
		let then = SystemTime::now() + Duration::from_secs(days * DAY);
		change(self.engine.as_ref().unwrap(), move |state| {
			state.settle_accounts(then);
		});
	}

	#[track_caller]
	fn until_said(&mut self, text: &str) {
		let task = self.task();
		self.until(text, |seen| {
			let talk = seen.conversations.get(&task);
			talk.is_some_and(|talk| {
				let said = |entry: &std::sync::Arc<Entry>| matches!(&**entry, Entry::Agent { text: said } if &**said == text);
				talk.entries.iter().any(said)
			})
		});
	}

	/// It is stopped, and says why.
	#[track_caller]
	fn until_capped(&mut self, what: impl Fn(&Cap) -> bool) {
		let task = self.task();
		self.until("the cap", |seen| {
			let desk = seen.desks.get(&task);
			let is_it = desk.is_some_and(|desk| {
				matches!(&desk.halt, Some(Halt::Cap(cap)) if what(cap))
					&& matches!(desk.now, Now::Idle { .. } | Now::Gone { .. })
			});
			let state = &seen.world.task(task).unwrap().state;
			is_it && *state == TaskState::Paused
		});
	}

	#[track_caller]
	fn until_free(&mut self) {
		let task = self.task();
		self.until("no cap", |seen| {
			seen.desks
				.get(&task)
				.is_some_and(|desk| desk.halt.is_none())
		});
	}

	fn prompts(&self) -> usize {
		let asked = fs::read_to_string(self.data().join("account/asked")).unwrap_or_default();
		asked.matches("\"session/prompt\"").count()
	}
}

fn is_account(cap: &Cap) -> bool {
	matches!(cap, Cap::Account { used_up: false, .. })
}

#[test]
fn at_the_stop_of_its_account_a_task_is_cut_and_goes_on_when_it_renews() {
	let mut trial = trial(Caps::default());
	trial.say("WORK");
	trial.until_said("turn1");
	trial.hears(week(81., 3 * DAY));
	trial.hears(week(96., 3 * DAY));
	trial.until_capped(is_account);
	let marks: Vec<_> = trial.seen.marks.iter().map(|(_, mark)| *mark).collect();
	assert_eq!(marks, [Mark::Warning, Mark::Stop]);
	assert!(trial.seen.accounts[0].stopped);

	// Neither the person nor the clock make it go on before, and what is said is not lost.
	trial.say("and this");
	trial.send(Command::Retry(trial.task()));
	trial.days_pass(2);
	assert!(trial.place(|place| place.cap.is_some()));
	trial.until_capped(is_account);
	assert_eq!(trial.prompts(), 1);

	trial.days_pass(4);
	trial.until_said("continued");
	trial.until_free();
	assert_eq!(trial.prompts(), 2);
	assert!(trial.seen.accounts.is_empty(), "its week is over");
	// The marks came once.
	assert_eq!(trial.seen.marks.len(), 2);
}

#[test]
fn what_the_person_stopped_does_not_go_on_when_its_account_renews() {
	let mut trial = trial(Caps::default());
	trial.say("WORK");
	trial.until_said("turn1");
	trial.say("and this");
	trial.send(Command::Stop(trial.task()));
	trial.until_state(&TaskState::Paused);
	trial.hears(week(96., 3 * DAY));
	trial.until_capped(is_account);
	trial.days_pass(4);
	thread::sleep(Duration::from_millis(150));
	assert_eq!(trial.prompts(), 1);
	trial.send(Command::Retry(trial.task()));
	trial.until_said("turn2");
	trial.until_free();
}

#[test]
fn another_day_it_is_still_stopped_and_goes_on_by_itself() {
	let mut trial = trial(Caps::default());
	trial.say("WORK");
	trial.until_said("turn1");
	trial.hears(week(96., 3 * DAY));
	trial.until_capped(is_account);
	trial.another_day(raise_fake);
	trial.send(Command::OpenTask(trial.task()));
	trial.until_capped(is_account);
	assert!(trial.seen.marks.is_empty(), "it was told another day");
	assert_eq!(trial.prompts(), 1);
	trial.days_pass(4);
	trial.until_said("continued");
	trial.until_free();
}

#[test]
fn a_new_task_of_a_stopped_account_says_so_before_it_starts() {
	let mut trial = trial(Caps::default());
	trial.hears(week(95., DAY));
	trial.say("hello");
	trial.until_capped(is_account);
	let desk = &trial.seen.desks[&trial.task()];
	assert_eq!(desk.unsent, 1);
	assert!(!trial.data().join("copies").exists(), "nothing was brought");

	// With more room it starts.
	let mut caps = Caps::default();
	caps.set_week(
		Agent::Claude,
		WeekCaps {
			warn: 80,
			stop: 100,
		},
	);
	trial.send(Command::ChangeSettings {
		was: Arc::default(),
		to: Settings {
			caps,
			// What is told at night waits for the morning.
			quiet: Quiet {
				on: false,
				..Quiet::default()
			},
			..Settings::default()
		},
	});
	trial.until_said("turn1");
	assert_eq!(trial.said(), ["> hello", "turn1"]);
}

#[test]
fn without_going_on_by_itself_it_waits_for_the_person() {
	let mut trial = trial(Caps {
		goes_on: false,
		..Caps::default()
	});
	trial.say("WORK");
	trial.until_said("turn1");
	trial.hears(week(96., DAY));
	trial.until_capped(is_account);
	trial.days_pass(2);
	assert!(trial.place(|place| place.cap.is_some()));
	assert_eq!(trial.prompts(), 1);
	trial.send(Command::Retry(trial.task()));
	trial.until_said("continued");
	trial.until_free();
}

#[test]
fn a_task_stops_at_its_tokens_and_the_person_lets_it_go_on() {
	let mut trial = trial(Caps {
		task_tokens: Some(1000),
		..Caps::default()
	});
	trial.say("SPEND");
	trial.until_capped(|cap| *cap == Cap::Tokens { most: 1000 });
	trial.another_day(raise_fake);
	trial.send(Command::OpenTask(trial.task()));
	trial.until_capped(|cap| *cap == Cap::Tokens { most: 1000 });
	trial.send(Command::Retry(trial.task()));
	trial.until_said("continued");
	trial.until_free();
	// It has as much again, and no more.
	trial.say("SPEND");
	trial.until_capped(|cap| *cap == Cap::Tokens { most: 1000 });
	// To say something is also to let it go on.
	trial.say("enough");
	trial.until_free();

	let (task, project) = (trial.task(), trial.project());
	trial.send(Command::OpenUsage(Period::Week));
	let usage = loop {
		if let Update::Usage(usage) = trial.updates.recv_blocking().unwrap() {
			break usage;
		}
	};
	assert_eq!(usage.total(), 2400);
	assert_eq!(usage.spenders[0].spender, crate::Spender::Project(project));
	assert_eq!((usage.recent[0].task, usage.recent[0].tokens), (task, 2400));
}

#[test]
fn the_same_failure_again_and_again_stops_it() {
	let mut trial = trial(Caps::default());
	trial.say("FAIL");
	trial.until_capped(|cap| {
		*cap == Cap::Failures {
			what: "make".into(),
			times: 3,
		}
	});
	trial.send(Command::Retry(trial.task()));
	trial.until_said("continued");
	trial.until_free();
}

#[test]
fn without_caps_nothing_stops_it() {
	let mut trial = trial(Caps {
		task_tokens: None,
		same_failure: None,
		..Caps::default()
	});
	trial.say("SPEND and FAIL");
	let task: TaskId = trial.task();
	trial.until("all that failed", |seen| {
		let talk = seen.conversations.get(&task);
		let entries = talk.into_iter().flat_map(|talk| &talk.entries);
		let works = entries.filter_map(|entry| match &**entry {
			Entry::Work(work) => Some(work.steps.len()),
			_ => None,
		});
		works.sum::<usize>() == 3 && matches!(seen.desks[&task].now, Now::Working { .. })
	});
	assert_eq!(trial.seen.desks[&task].halt, None);
}

#[test]
fn what_the_agent_has_no_more_of_is_a_cap_too() {
	let mut trial = trial(Caps::default());
	trial.say("QUOTA");
	let used_up = |cap: &Cap| {
		*cap == Cap::Account {
			renews_at: None,
			used_up: true,
		}
	};
	trial.until_capped(used_up);
	trial.send(Command::Retry(trial.task()));
	trial.until("it was tried again", |_| true);
	let start = std::time::Instant::now();
	while trial.prompts() < 2 {
		assert!(start.elapsed() < PATIENCE, "the second prompt did not come");
		thread::sleep(Duration::from_millis(10));
	}
	trial.until_capped(used_up);
}

#[test]
fn another_person_signing_in_starts_from_nothing() {
	let mut trial = trial(Caps::default());
	trial.say("WORK");
	trial.until_said("turn1");
	trial.hears(week(96., 3 * DAY));
	trial.until_capped(is_account);
	change(trial.engine.as_ref().unwrap(), |state| {
		state.start_signed_out(Agent::Claude);
	});
	trial.until_said("continued");
	trial.until_free();
}

/// It takes its time, and fails until there is a file.
const LOOKS: &str = "sleep 1\n[ -e mended.txt ] || { echo 'mended.txt is not there'; exit 1; }\n";

fn has_mended(seen: &Seen) -> bool {
	let changes = seen.changes.values().next();
	changes.is_some_and(|changes| changes.files.iter().any(|it| it.path == "mended.txt"))
}

#[test]
fn what_is_cut_in_the_middle_is_not_looked_at_until_it_ends() {
	let mut trial = trial(Caps::default());
	trial.add_program("All is mended", LOOKS);
	trial.say("EDIT");
	trial.until_said("turn1");
	trial.until("the change", |seen| {
		let changes = seen.changes.values().next();
		changes.is_some_and(|changes| !changes.files.is_empty())
	});
	trial.hears(week(96., 3 * DAY));
	trial.until_capped(is_account);
	assert!(!trial.place(|place| place.finish.is_busy()));
	assert_eq!(
		trial.prompts(),
		1,
		"nothing is asked of what it left half done"
	);
	assert_eq!(trial.asked("does not take your work"), 0);

	trial.days_pass(4);
	trial.until_said("continued");
	trial.until_free();
	trial.until("what it mended", has_mended);
}

#[test]
fn what_a_program_says_to_a_stopped_task_waits_with_it() {
	let mut trial = trial(Caps::default());
	trial.add_program("All is mended", LOOKS);
	trial.say("CHANGE");
	let task = trial.task();
	trial.until("the program", |seen| {
		let state = &seen.world.task(task).unwrap().state;
		matches!(state, TaskState::Working { doing } if doing == "All is mended")
	});
	trial.hears(week(96., 3 * DAY));
	trial.until_capped(is_account);
	assert_eq!(trial.asked("does not take your work"), 0);
	trial.days_pass(4);
	trial.until_free();
	trial.until("what it mended", has_mended);
	assert_eq!(trial.asked("does not take your work"), 1);
}
