use std::{collections::BTreeMap, path::PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Background, Caps, Notices, Permissions, Quiet, Roles, Welcome};

/// What the person chose for the whole app.
///
/// Every field has a default, so what was saved before a field existed still reads.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
	pub appearance: Appearance,
	pub language: Language,
	/// In pixels, as the two after it.
	pub text_size: f32,
	pub code_size: f32,
	/// The name of a font of the computer. Without it, Astreo's own.
	pub code_font: Option<String>,
	pub motion: Motion,
	pub roles: Roles,
	pub opens: Opens,
	/// How long a finished task stays in the list.
	pub close_after_days: u32,
	pub notices: Notices,
	pub quiet: Quiet,
	pub sound: bool,
	/// The computer does not go to sleep while an agent works.
	pub keep_awake: bool,
	/// Newer versions of Astreo are brought without asking.
	pub update_alone: bool,
	/// The keys the person changed: the name of an action and its keys.
	pub keys: BTreeMap<String, String>,
	pub tasks_at_once: crate::TasksAtOnce,
	/// What holds in all the projects. Each one can ask for more.
	pub permissions: Permissions,
	pub caps: Caps,
	pub welcome: Welcome,
	pub background: Background,
	/// The copy of the last photo put behind the window. Only the engine changes it.
	pub photo: Option<PathBuf>,
}

impl Settings {
	/// These, with what is different between `was` and `to`.
	pub(crate) fn changed(&self, was: &Self, to: Self) -> Self {
		let values = || {
			let [now, was, to] = [self, was, &to].map(serde_json::to_value);
			serde_json::from_value(change(now.ok()?, &was.ok()?, to.ok()?)).ok()
		};
		values().unwrap_or(to)
	}

	/// Puts in a field what was stored of it. Of one that this version can't read whole it takes what it
	/// can, over the default, or over the strictest when it says what is let through.
	pub(super) fn take(&mut self, name: &str, stored: &str) -> serde_json::Result<()> {
		if serde_json::to_value(&*self)?.get(name).is_none() {
			return Ok(());
		}
		let at = format!("/{name}");
		let stored = serde_json::from_str::<Value>(stored);
		let whole = stored
			.as_ref()
			.map_err(|error| serde::de::Error::custom(error))
			.and_then(|stored| self.with(&at, stored.clone()));
		match whole {
			Ok(whole) => *self = whole,
			Err(error) => {
				match name {
					"permissions" => self.permissions = Permissions::strictest(),
					"caps" => self.caps.goes_on = false,
					_ => {}
				}
				if let Ok(stored) = stored {
					self.take_parts(&at, stored);
				}
				return Err(error);
			}
		}
		Ok(())
	}

	fn take_parts(&mut self, at: &str, stored: Value) {
		if let Ok(whole) = self.with(at, stored.clone()) {
			*self = whole;
			return;
		}
		match stored {
			Value::Object(parts) => {
				for (name, part) in parts {
					self.take_parts(&format!("{at}/{name}"), part);
				}
			}
			Value::Array(parts) => {
				let mut kept = Vec::new();
				for part in parts {
					kept.push(part);
					match self.with(at, kept.clone().into()) {
						Ok(more) => *self = more,
						Err(_) => _ = kept.pop(),
					}
				}
			}
			_ => {}
		}
	}

	fn with(&self, at: &str, value: Value) -> serde_json::Result<Self> {
		let mut all = serde_json::to_value(self)?;
		if let Some(field) = all.pointer_mut(at) {
			*field = value;
		}
		serde_json::from_value(all)
	}
}

/// What `now` is after a change from `was` to `to`. What only `now` has stays there.
pub(super) fn change(now: Value, was: &Value, to: Value) -> Value {
	match (now, was, to) {
		(now, was, to) if *was == to => now,
		(Value::Object(mut now), Value::Object(was), Value::Object(to)) => {
			now.retain(|name, _| to.contains_key(name) || !was.contains_key(name));
			for (name, to) in to {
				let value = match (now.remove(&name), was.get(&name)) {
					(Some(now), Some(was)) => change(now, was, to),
					(None, Some(was)) if *was == to => continue,
					_ => to,
				};
				now.insert(name, value);
			}
			Value::Object(now)
		}
		// Their items are pairs of a name and a value.
		(Value::Array(now), Value::Array(was), Value::Array(mut to)) => {
			let is_known = |item: &Value| was.iter().chain(&to).any(|known| known[0] == item[0]);
			let mut others = now;
			others.retain(|item| !is_known(item));
			to.append(&mut others);
			Value::Array(to)
		}
		(_, _, to) => to,
	}
}

impl Default for Settings {
	fn default() -> Self {
		Self {
			appearance: Appearance::default(),
			language: Language::default(),
			text_size: 13.,
			code_size: 12.5,
			code_font: None,
			motion: Motion::default(),
			roles: Roles::default(),
			opens: Opens::default(),
			close_after_days: 3,
			notices: Notices::default(),
			quiet: Quiet::default(),
			sound: false,
			keep_awake: true,
			update_alone: true,
			keys: BTreeMap::new(),
			tasks_at_once: Default::default(),
			permissions: Permissions::default(),
			caps: Caps::default(),
			welcome: Welcome::default(),
			background: Background::default(),
			photo: None,
		}
	}
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Appearance {
	/// As the computer is.
	#[default]
	System,
	Dark,
	Light,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
	/// As the computer is.
	#[default]
	System,
	Es,
	En,
}

/// Whether things move.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Motion {
	/// As the computer is.
	#[default]
	System,
	Always,
	Never,
}

/// What is there when Astreo opens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Opens {
	#[default]
	LastPlace,
	Home,
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn two_changes_from_the_same_settings_are_both_kept() {
		let mut was = Settings::default();
		was.keys.insert("close".into(), "ctrl-w".into());
		was.keys.insert("open".into(), "ctrl-o".into());
		let (mut one, mut other) = (was.clone(), was.clone());
		one.caps.bots_at_once += 1;
		one.code_font = Some("Menlo".into());
		one.keys.remove("close");
		other.caps.task_tokens = None;
		other.language = Language::En;
		other.keys.insert("find".into(), "ctrl-f".into());

		let both = was.changed(&was, one.clone()).changed(&was, other.clone());
		assert_eq!(both.caps.bots_at_once, one.caps.bots_at_once);
		assert_eq!(both.caps.task_tokens, None);
		assert_eq!(both.code_font, one.code_font);
		assert_eq!(both.language, Language::En);
		assert!(both.keys.keys().eq(["find", "open"]));
	}
}
