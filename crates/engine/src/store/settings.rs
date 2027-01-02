use std::{collections::BTreeMap, path::PathBuf};

use serde::{Deserialize, Serialize};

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
