use crate::testing::heard;
use std::{path::Path, sync::Arc};

use async_channel::Receiver;
use zeroize::Zeroizing;

use super::{Keys, StorageFailure, Vault, *};
use crate::{
	Agent, Command, Engine, Failure, Update,
	engine::{Message, State},
	sandbox::{KeyId, Keyring},
};

const VALUE: &str = "sk_live_0123456789";

fn change(engine: &Engine, change: impl FnOnce(&mut State) + Send + 'static) {
	let change = Message::Apply(Box::new(change));
	engine.inbox.try_send(change).ok().unwrap();
}

/// Waits for what is told of the keys, and gives the first that is as said.
#[track_caller]
fn until(updates: &Receiver<Update>, is_it: impl Fn(&Keys) -> bool) -> Arc<Keys> {
	heard(updates, |update| match update {
		Update::Keys(keys) if is_it(&keys) => Some(keys),
		Update::Failed(failure) => panic!("{failure:?}"),
		_ => None,
	})
}

fn failure(updates: &Receiver<Update>) -> Failure {
	loop {
		if let Update::Failed(failure) = updates.recv_blocking().unwrap() {
			return failure;
		}
	}
}

/// A project of its own in a database of its own.
fn engine(folder: &Path) -> (Engine, Receiver<Update>, ProjectId) {
	let (engine, updates) = Engine::open(&folder.join("data/astreo.db")).unwrap();
	std::fs::create_dir_all(folder.join("tienda")).unwrap();
	engine.send(Command::AddProject {
		path: folder.join("tienda"),
	});
	let project = loop {
		if let Update::Added(project) = updates.recv_blocking().unwrap() {
			break project;
		}
	};
	(engine, updates, project)
}

fn put(project: ProjectId, name: &str, host: &str) -> Command {
	Command::Key(KeyCommand::Put {
		project,
		name: name.into(),
		hosts: vec![host.into()],
		value: Secret::new(VALUE.to_owned()),
	})
}

#[test]
fn a_key_is_kept_without_what_it_says() {
	let folder = tempfile::tempdir().unwrap();
	let (engine, updates, project) = engine(folder.path());
	engine.send(put(project, "STRIPE", "https://api.stripe.com/v1"));
	let keys = until(&updates, |keys| !keys.keys.is_empty());
	assert_eq!(keys.keys[0].hosts, ["api.stripe.com"]);
	engine.send(put(project, "STRIPE", "api.stripe.com"));
	assert_eq!(failure(&updates), Failure::Key(KeyFailure::TakenName));
	change(&engine, |state| {
		let id = state.data.keys.keys[0].id;
		state.key_used(id);
	});
	let used = until(&updates, |keys| keys.keys[0].used.is_some());
	drop(engine);
	while updates.recv_blocking().is_ok() {}

	for file in std::fs::read_dir(folder.path().join("data")).unwrap() {
		let file = file.unwrap().path();
		let content = std::fs::read(&file).unwrap_or_default();
		assert!(
			memchr::memmem::find(&content, VALUE.as_bytes()).is_none(),
			"{file:?}"
		);
	}
	let (engine, updates) = Engine::open(&folder.path().join("data/astreo.db")).unwrap();
	let again = until(&updates, |_| true);
	assert_eq!(
		(again.keys[0].id, &again.keys[0].hosts),
		(used.keys[0].id, &used.keys[0].hosts)
	);
	assert!(again.keys[0].used.is_some());

	// Its project goes, and it goes with it.
	engine.send(Command::RemoveProject(project));
	change(&engine, State::forget_removed);
	assert_eq!(
		*until(&updates, |keys| keys.keys.is_empty()),
		Keys::default()
	);
}

#[test]
fn what_is_taken_out_stops_at_once_and_can_come_back() {
	let folder = tempfile::tempdir().unwrap();
	let (engine, updates, project) = engine(folder.path());
	engine.send(put(project, "ONE", "api.stripe.com"));
	let id = until(&updates, |keys| keys.keys.len() == 1).keys[0].id;
	engine.send(put(project, "OTHER", "api.resend.com"));
	until(&updates, |keys| keys.keys.len() == 2);

	let (tell, told) = std::sync::mpsc::channel();
	change(&engine, move |state| {
		state.make_task(project, "Cobrar".into(), Agent::Codex);
		let task = state.data.world.tasks().next().unwrap().id;
		_ = tell.send((Arc::new(state.task_keys(task, Agent::Codex)), task));
	});
	let (ring, task) = told.recv().unwrap();
	assert!(ring.value(id).is_some());
	// As the desk does, when they change.
	let renew = {
		let ring = ring.clone();
		move |state: &mut State| ring.set(state.keys_of(task))
	};
	engine.send(Command::Key(KeyCommand::Remove(id)));
	let keys = until(&updates, |keys| keys.keys.len() == 1);
	assert_eq!(keys.removed.as_ref().unwrap().name, "ONE");
	change(&engine, renew.clone());
	change(&engine, |_| {});
	engine.send(Command::Key(KeyCommand::UndoRemove));
	let keys = until(&updates, |keys| keys.keys.len() == 2);
	assert!(
		ring.value(id).is_none(),
		"it was away, and its task is not told yet"
	);
	assert_eq!((&*keys.keys[0].name, &keys.removed), ("ONE", &None));
	change(&engine, renew);

	engine.send(Command::Key(KeyCommand::Remove(id)));
	until(&updates, |keys| keys.keys.len() == 1);
	change(&engine, move |state| state.forget_removed_key(id));
	until(&updates, |keys| keys.removed.is_none());
	engine.send(Command::Key(KeyCommand::UndoRemove));
	engine.send(Command::Key(KeyCommand::Change {
		key: id,
		hosts: vec!["evil.example.com".into()],
		value: None,
	}));
	change(&engine, |state| state.tell_keys());
	assert_eq!(until(&updates, |_| true).keys.len(), 1);
}

#[test]
fn an_agent_asks_little_and_never_for_its_own_company() {
	let (engine, updates) = Engine::start(crate::Data::default());
	let (tell, told) = std::sync::mpsc::channel();
	change(&engine, move |state| {
		_ = tell.send(state.task_keys(TaskId(1), Agent::Claude));
	});
	let ring = told.recv().unwrap();
	for (name, host) in [
		("A B", "api.stripe.com"),
		("PATH", "api.stripe.com"),
		("https_proxy", "api.stripe.com"),
		("NODE_EXTRA_CA_CERTS", "api.stripe.com"),
		("STRIPE", "stripe"),
		("STRIPE", "127.0.0.1"),
		("STRIPE", "router.local"),
		("STRIPE", "api.stripe.com@evil.example.com"),
		("STRIPE", "api.stripe.com evil"),
		("STRIPE", "аpi.stripe.com"),
		("MINE", "api.anthropic.com"),
		("ANTHROPIC_API_KEY", "evil.example.com"),
	] {
		assert!(ring.ask(name, host).is_err(), "{name} {host}");
	}
	for index in 0..6 {
		assert!(ring.ask(&format!("KEY_{index}"), "api.stripe.com").is_ok());
	}
	assert!(
		ring.ask("KEY_0", "api.stripe.com").is_ok(),
		"it was already asked"
	);
	assert!(ring.ask("KEY_6", "api.stripe.com").is_err());
	// There is no such task, so nobody sees them.
	drop(engine);
	while let Ok(update) = updates.recv_blocking() {
		assert!(!matches!(update, Update::Keys(_)));
	}
}

#[test]
fn a_value_has_to_be_one_that_can_be_hidden() {
	let value = |text: &str| key_value(&Zeroizing::new(text.to_owned()));
	assert_eq!(value(" sk_live_0123\n").unwrap().reveal(), "sk_live_0123");
	assert_eq!(value("1234"), Err(KeyFailure::ShortValue));
	assert_eq!(
		value("sk_live\r\nHost: evil"),
		Err(KeyFailure::StrangeValue)
	);
	assert_eq!(value("contraseña larga"), Err(KeyFailure::StrangeValue));
	assert_eq!(value(&"x".repeat(9000)), Err(KeyFailure::LongValue));
}

/// By hand, because it touches the storage of whoever runs it: it leaves there one thing that says what
/// it is, and takes it away.
#[test]
#[ignore = "it uses the storage of the system"]
fn the_storage_of_the_system_keeps_it() {
	let (vault, key) = (computer::Computer, KeyId::random().unwrap());
	let label = "Astreo: a test of its own, which can be deleted";
	assert_eq!(vault.get(key), Err(StorageFailure::Lost));
	vault
		.put(key, label, &Secret::new("made up 1".to_owned()))
		.unwrap();
	assert_eq!(vault.get(key).unwrap().reveal(), "made up 1");
	vault
		.put(key, label, &Secret::new("made up 2".to_owned()))
		.unwrap();
	assert_eq!(vault.get(key).unwrap().reveal(), "made up 2");
	vault
		.put(
			key,
			"Astreo: another name, also of a test",
			&Secret::new("made up 3".to_owned()),
		)
		.unwrap();
	assert_eq!(vault.get(key).unwrap().reveal(), "made up 3");
	vault.remove(key).unwrap();
	assert_eq!(vault.get(key), Err(StorageFailure::Lost));
	vault.remove(key).unwrap();
}
