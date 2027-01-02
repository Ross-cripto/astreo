//! The keys of each action, which the person can change.

use std::{
	cell::RefCell,
	collections::{BTreeMap, HashMap},
};

use astreo_ui::field_actions;
use gpui::{
	Action, App, Global, KeyBinding, KeyBindingContextPredicate, Keystroke, SharedString,
	is_no_action,
};

use crate::actions;

/// Where the fields answer to their keys.
const FIELD: &str = "Field";
const ENTER: &str = "enter";

#[derive(Default)]
pub struct Keys {
	/// What the person chose, by the name of the action.
	chosen: BTreeMap<String, String>,
	original: RefCell<HashMap<&'static str, String>>,
}

impl Global for Keys {}

/// Call it once, before any window.
pub fn init(cx: &mut App) {
	cx.set_global(Keys::default());
	bind(cx);
}

/// Uses the keys the person chose, at once.
pub fn follow(chosen: &BTreeMap<String, String>, cx: &mut App) {
	if cx.global::<Keys>().chosen == *chosen {
		return;
	}
	cx.global_mut::<Keys>().chosen = chosen.clone();
	cx.clear_key_bindings();
	astreo_ui::bind_keys(cx);
	bind(cx);
	// The keys are beside the name of what they do all over the window.
	cx.refresh_windows();
}

fn bind(cx: &mut App) {
	actions::bind(cx);
	// The fields come with these two, and here they only get the keys they don't have.
	let in_field = |action: Box<dyn Action>, cx: &App| {
		let keys = cx.global::<Keys>().chosen.get(action.name())?;
		KeyBinding::load(keys, action, place(Some(FIELD)), false, None, cx).ok()
	};
	let known = cx.global::<Keys>();
	known.original.borrow_mut().extend([
		(field_actions::Send.name(), ENTER.to_owned()),
		(field_actions::Newline.name(), format!("shift-{ENTER}")),
		// Typing it in a writer already brings things, so nothing is bound until it is changed.
		(actions::Bring.name(), "@".to_owned()),
	]);
	let bring = known.chosen.get(actions::Bring.name()).and_then(|keys| {
		KeyBinding::load(keys, Box::new(actions::Bring), None, false, None, cx).ok()
	});
	let send = in_field(Box::new(field_actions::Send), cx);
	let newline = in_field(Box::new(field_actions::Newline), cx);
	astreo_ui::set_enter_sends(send.is_none(), cx);
	cx.bind_keys(send.into_iter().chain(newline).chain(bring));
}

/// Ties an action to the keys the person chose, or else to the ones it comes with.
pub fn binding(keys: &str, action: impl Action, place_name: Option<&str>, cx: &App) -> KeyBinding {
	let known = cx.global::<Keys>();
	let name = action.name();
	known.original.borrow_mut().insert(name, keys.to_owned());
	let load = |keys: &str| {
		let action = action.boxed_clone();
		KeyBinding::load(keys, action, place(place_name), false, None, cx)
	};
	// What was saved could be of a version that had other names for the keys.
	let chosen = known.chosen.get(name).and_then(|keys| load(keys).ok());
	chosen.unwrap_or_else(|| load(keys).expect("the keys are written right"))
}

fn place(name: Option<&str>) -> Option<std::rc::Rc<KeyBindingContextPredicate>> {
	name.map(|name| {
		KeyBindingContextPredicate::parse(name)
			.expect("the place is a name")
			.into()
	})
}

pub fn read(keys: &str, cx: &App) -> Option<Keystroke> {
	Keystroke::parse_with_os(keys, cx.platform_info().os).ok()
}

/// The keys an action has now. There are none for one that nothing binds.
pub fn of(action: &str, cx: &App) -> Option<Keystroke> {
	let known = cx.global::<Keys>();
	let chosen = known.chosen.get(action).and_then(|keys| read(keys, cx));
	chosen.or_else(|| original(action, cx))
}

fn original(action: &str, cx: &App) -> Option<Keystroke> {
	read(cx.global::<Keys>().original.borrow().get(action)?, cx)
}

/// Why some keys can't be for an action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
	/// Another action has them in the same place.
	Taken(&'static str),
	/// They write something, and the action works while the person writes.
	Writes,
}

/// What to keep in the settings so that an action has these keys: nothing when it came with them.
pub fn choose(action: &str, keys: &Keystroke, cx: &App) -> Result<Option<String>, Refusal> {
	if original(action, cx).is_some_and(|original| same(&original, keys)) {
		return Ok(None);
	}
	let map = cx.key_bindings();
	let map = map.borrow();
	let predicate = if action.starts_with("field::") {
		place(Some(FIELD))
	} else {
		map.bindings()
			.find(|binding| binding.action().name() == action)
			.and_then(KeyBinding::predicate)
	};
	let in_field = predicate == place(Some(FIELD));
	if (predicate.is_none() || in_field) && writes(keys) {
		return Err(Refusal::Writes);
	}
	let taken = map.bindings().find(|other| {
		let here =
			predicate.is_none() || other.predicate().is_none() || other.predicate() == predicate;
		here && !is_no_action(other.action())
			&& other.action().name() != action
			&& matches!(other.keystrokes(), [one] if same(one.inner(), keys))
	});
	match taken {
		Some(other) => Err(Refusal::Taken(other.action().name())),
		None => Ok(Some(keys.unparse(cx.platform_info().os))),
	}
}

/// Whether two ways of writing some keys are the same keys: «secondary-k» is «cmd-k» on a Mac.
pub fn alike(one: &str, other: &str, cx: &App) -> bool {
	matches!((read(one, cx), read(other, cx)), (Some(one), Some(other)) if same(&one, &other))
}

fn same(one: &Keystroke, other: &Keystroke) -> bool {
	one.key == other.key && one.modifiers == other.modifiers
}

/// Whether the keys, without an action, would put something in a field or move in it.
fn writes(keys: &Keystroke) -> bool {
	let held = keys.modifiers;
	let function =
		keys.key.len() > 1 && keys.key.starts_with('f') && keys.key[1..].parse::<u8>().is_ok();
	!(held.platform || held.control || held.alt || function)
}

/// Each key as it is on the keyboard: «⌘», «N».
pub fn caps(keys: &Keystroke) -> Vec<SharedString> {
	let held = keys.modifiers;
	let mac = cfg!(target_os = "macos");
	let names = if mac {
		["⌃", "⌥", "⇧", "⌘"]
	} else {
		["Ctrl", "Alt", "⇧", "Super"]
	};
	let held = [held.control, held.alt, held.shift, held.platform];
	let key = match keys.key.as_str() {
		"enter" => "⏎".into(),
		"escape" => "esc".into(),
		"tab" => "⇥".into(),
		"space" => "␣".into(),
		"backspace" => "⌫".into(),
		"delete" => "⌦".into(),
		"up" => "↑".into(),
		"down" => "↓".into(),
		"left" => "←".into(),
		"right" => "→".into(),
		other => SharedString::from(other.to_uppercase()),
	};
	let held = names
		.into_iter()
		.zip(held)
		.filter_map(|(name, held)| held.then(|| name.into()));
	held.chain([key]).collect()
}

/// The keys in one piece, for the name of a button: «⌘N» or «Ctrl+N».
pub fn joined(keys: &Keystroke) -> String {
	caps(keys).join(if cfg!(target_os = "macos") { "" } else { "+" })
}

/// The keys an action has now, to put beside its name.
pub fn name(action: &impl Action, cx: &App) -> SharedString {
	of(action.name(), cx).map_or_else(SharedString::default, |keys| joined(&keys).into())
}

/// The key that makes another a shortcut: «⌘» or «Ctrl».
pub fn held() -> &'static str {
	if cfg!(target_os = "macos") {
		"⌘"
	} else {
		"Ctrl"
	}
}

#[cfg(test)]
mod tests {
	use gpui::TestAppContext;

	use super::*;
	use crate::actions::{NewTask, NextFile, Search, TogglePanel};

	fn pressed(keys: &str, cx: &App) -> Keystroke {
		read(keys, cx).unwrap()
	}

	fn prepare(cx: &mut App) {
		astreo_ui::bind_keys(cx);
		init(cx);
	}

	fn bound(action: &impl Action, cx: &App) -> Vec<Keystroke> {
		let map = cx.key_bindings();
		let map = map.borrow();
		map.bindings_for_action(action)
			.flat_map(|binding| binding.keystrokes().iter().map(|keys| keys.inner().clone()))
			.collect()
	}

	#[gpui::test]
	fn the_keys_that_are_chosen_work_at_once_and_can_go_back(cx: &mut TestAppContext) {
		cx.update(|cx| {
			prepare(cx);
			let original = bound(&Search, cx);
			let keys = pressed("secondary-shift-p", cx);
			let kept = choose(Search.name(), &keys, cx).unwrap().unwrap();
			follow(&BTreeMap::from([(Search.name().into(), kept)]), cx);
			assert_eq!(bound(&Search, cx), std::slice::from_ref(&keys));
			assert_eq!(of(Search.name(), cx), Some(keys));
			// Nobody has the old ones now.
			assert_eq!(bound(&NewTask, cx).len(), 1);
			let old = pressed("secondary-k", cx);
			assert!(choose(NewTask.name(), &old, cx).is_ok());
			// The ones it came with are not something to keep.
			assert_eq!(choose(Search.name(), &old, cx), Ok(None));
			follow(&BTreeMap::new(), cx);
			assert_eq!(bound(&Search, cx), original);
		});
	}

	#[gpui::test]
	fn keys_are_for_one_action_in_each_place(cx: &mut TestAppContext) {
		cx.update(|cx| {
			prepare(cx);
			let try_it = |action: &str, keys: &str| choose(action, &pressed(keys, cx), cx);
			assert_eq!(
				try_it(Search.name(), "secondary-n"),
				Err(Refusal::Taken(NewTask.name()))
			);
			// A letter alone would stop the person from writing it, but not where nobody writes.
			assert_eq!(try_it(TogglePanel.name(), "p"), Err(Refusal::Writes));
			assert_eq!(try_it("field::Send", "a"), Err(Refusal::Writes));
			assert!(matches!(try_it(NextFile.name(), "n"), Ok(Some(_))));
			assert!(matches!(
				try_it(NextFile.name(), "k"),
				Err(Refusal::Taken(_))
			));
			assert!(matches!(
				try_it("field::Send", "secondary-enter"),
				Ok(Some(_))
			));
		});
	}

	#[gpui::test]
	fn keys_that_no_longer_read_are_as_if_they_were_not_there(cx: &mut TestAppContext) {
		cx.update(|cx| {
			prepare(cx);
			let broken = BTreeMap::from([
				(Search.name().to_owned(), "hyper-nothing-x".to_owned()),
				("astreo::Gone".to_owned(), "secondary-g".to_owned()),
			]);
			follow(&broken, cx);
			assert_eq!(bound(&Search, cx), [pressed("secondary-k", cx)]);
			assert_eq!(of(Search.name(), cx), Some(pressed("secondary-k", cx)));
			assert!(alike(
				"secondary-k",
				&pressed("secondary-k", cx).unparse(cx.platform_info().os),
				cx
			));
		});
	}
}
