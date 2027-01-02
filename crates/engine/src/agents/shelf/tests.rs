use crate::testing::heard;
use std::{fs, time::Duration};

use async_channel::Receiver;

use super::*;
use crate::{Command, Concern, Engine, engine::Message, project::testing::Folder};

const AGENT: &str = "---\nname: mine\ndescription: d\n---\nbody";

fn start(folder: &Folder) -> (Engine, Receiver<Update>) {
	let (engine, updates) = Engine::open(&folder.path().join("data/astreo.db")).unwrap();
	let home = folder.path().join("home");
	// Before anything is asked, so the real home is never read.
	let set = Message::Apply(Box::new(move |state| {
		state.know_agents();
		state.data.agents.home = Some(home);
	}));
	engine.inbox.try_send(set).unwrap();
	(engine, updates)
}

#[track_caller]
fn until(updates: &Receiver<Update>, done: impl Fn(&Agents) -> bool) -> Arc<Agents> {
	heard(updates, |update| match update {
		Update::Agents(agents) if done(&agents) => Some(agents),
		_ => None,
	})
}

fn settled(path: &Path, content: Option<&str>) {
	for _ in 0..500 {
		// It is there before all of it is written.
		if fs::read_to_string(path).ok().as_deref() == content {
			return;
		}
		std::thread::sleep(Duration::from_millis(10));
	}
	panic!("{} should have {content:?}", path.display());
}

#[test]
fn nothing_is_read_until_allowed_and_using_one_keeps_a_copy() {
	let folder = Folder::new();
	let original = folder.path().join("home/.claude/agents/mine.md");
	folder.write("home/.claude/agents/mine.md", AGENT);
	let (engine, updates) = start(&folder);
	let ask = |request| engine.send(Command::Agents(request));

	ask(AgentRequest::Open);
	let before = until(&updates, |agents| {
		!agents.looking && !agents.installed.is_empty()
	});
	assert!(before.found.is_empty());
	assert_eq!(before.installed.len(), 1);
	assert!(!before.installed[0].allowed);

	ask(AgentRequest::Allow(vec![Agent::Claude]));
	let found = until(&updates, |agents| !agents.found.is_empty());
	ask(AgentRequest::AddFound(found.found[0].path.clone()));
	let used = until(&updates, |agents| !agents.mine.is_empty());
	assert!(used.found[0].in_use);
	let copy = folder
		.path()
		.join(format!("data/agents/{}.md", used.mine[0].id.0));
	settled(&copy, Some(AGENT));

	// It and the permission are still there the next time.
	drop(engine);
	while updates.recv_blocking().is_ok() {}
	let (engine, updates) = start(&folder);
	let ask = |request| engine.send(Command::Agents(request));
	ask(AgentRequest::Open);
	let again = until(&updates, |agents| !agents.found.is_empty());
	assert_eq!(again.mine.len(), 1);

	ask(AgentRequest::Remove(again.mine[0].id));
	let gone = until(&updates, |agents| agents.mine.is_empty());
	assert!(gone.removed.is_some());
	assert_eq!(fs::read_to_string(&copy).unwrap(), AGENT);

	// Closed meanwhile, it does not come back.
	drop(engine);
	while updates.recv_blocking().is_ok() {}
	let (engine, updates) = start(&folder);
	engine.send(Command::Agents(AgentRequest::Open));
	until(&updates, |agents| agents.ready && agents.mine.is_empty());
	settled(&copy, None);
	assert_eq!(fs::read_to_string(original).unwrap(), AGENT);
}

#[test]
fn an_agent_of_the_app_is_added_once_and_can_be_replaced() {
	let folder = Folder::new();
	let (engine, updates) = start(&folder);
	let ask = |request| engine.send(Command::Agents(request));
	ask(AgentRequest::Add("reviewer".into()));
	ask(AgentRequest::Add("reviewer".into()));
	let one = until(&updates, |agents| !agents.mine.is_empty());
	assert!(one.market.iter().any(|listing| listing.added));

	ask(AgentRequest::Replace {
		old: one.mine[0].id,
		with: "tests".into(),
	});
	let has = |agents: &Agents, key: &str| {
		(agents.mine.iter()).any(|mine| mine.listing.as_deref() == Some(key))
	};
	let replaced = until(&updates, |agents| has(agents, "tests"));
	assert_eq!(replaced.mine.len(), 1);

	// One that is not there takes nothing away.
	ask(AgentRequest::Replace {
		old: replaced.mine[0].id,
		with: "nothing".into(),
	});
	ask(AgentRequest::Add("reviewer".into()));
	let both = until(&updates, |agents| has(agents, "reviewer"));
	assert!(has(&both, "tests"));
	assert_eq!(both.mine.len(), 2);
}

#[test]
fn when_an_agent_comes_is_what_the_person_says() {
	let folder = Folder::new();
	let (engine, updates) = start(&folder);
	engine.send(Command::Agents(AgentRequest::Add("security".into())));
	let one = until(&updates, |agents| !agents.mine.is_empty());
	let when = |agents: &Agents| agents.mine.first().map(|agent| agent.when());
	assert_eq!(when(&one), Some(When::Touches(Concern::Access)));

	let each = AgentRequest::When(one.mine[0].id, When::AfterEach);
	engine.send(Command::Agents(each));
	until(&updates, |agents| when(agents) == Some(When::AfterEach));
	drop(engine);
	while updates.recv_blocking().is_ok() {}
	let (engine, updates) = start(&folder);
	engine.send(Command::Agents(AgentRequest::Open));
	until(&updates, |agents| when(agents) == Some(When::AfterEach));
}

#[test]
fn an_agent_that_was_taken_out_comes_back_with_what_it_had() {
	let folder = Folder::new();
	let (engine, updates) = start(&folder);
	let ask = |request| engine.send(Command::Agents(request));
	ask(AgentRequest::Add("reviewer".into()));
	ask(AgentRequest::Add("tests".into()));
	let both = until(&updates, |agents| agents.mine.len() == 2);
	let first = both.mine[0].id;
	ask(AgentRequest::When(first, When::AfterEach));

	ask(AgentRequest::Remove(first));
	until(&updates, |agents| agents.mine.len() == 1);
	ask(AgentRequest::UndoRemove);
	let back = until(&updates, |agents| agents.mine.len() == 2);
	assert!(back.removed.is_none());
	assert_eq!(back.mine[0].id, first);

	// Another one that goes leaves no way back for the one before.
	ask(AgentRequest::Remove(first));
	ask(AgentRequest::Remove(both.mine[1].id));
	until(&updates, |agents| agents.mine.is_empty());
	ask(AgentRequest::UndoRemove);
	let back = until(&updates, |agents| !agents.mine.is_empty());
	assert_eq!(back.mine[0].id, both.mine[1].id);

	drop(engine);
	while updates.recv_blocking().is_ok() {}
	let (engine, updates) = start(&folder);
	engine.send(Command::Agents(AgentRequest::Open));
	let again = until(&updates, |agents| agents.ready);
	assert_eq!(again.mine.len(), 1);
}
