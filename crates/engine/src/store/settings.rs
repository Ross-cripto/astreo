use serde::{Deserialize, Serialize};

/// What the person chose for the whole app.
///
/// Every field has a default, so what was saved before a field existed still reads.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
	pub appearance: Appearance,
	pub language: Language,
	pub tasks_at_once: crate::TasksAtOnce,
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
