use serde::{Deserialize, Serialize};

use crate::Agent;

/// Who does each part of the work.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Roles {
	pub plans: Role,
	pub writes: Role,
	pub reviews: Role,
	pub bots: Role,
}

impl Default for Roles {
	fn default() -> Self {
		let claude = |model: &str, effort| Role {
			agent: Agent::Claude,
			model: Some(model.into()),
			effort,
		};
		Self {
			plans: claude("opus", Effort::VeryHigh),
			writes: claude("sonnet", Effort::High),
			reviews: claude("opus", Effort::VeryHigh),
			bots: claude("sonnet", Effort::Medium),
		}
	}
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Role {
	pub agent: Agent,
	/// The id its agent gives the model. Without it, the one the person uses outside Astreo.
	pub model: Option<String>,
	pub effort: Effort,
}

/// How much a model thinks before it answers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effort {
	Low,
	Medium,
	#[default]
	High,
	VeryHigh,
	Most,
}

impl Effort {
	pub const ALL: [Self; 5] = [
		Self::Low,
		Self::Medium,
		Self::High,
		Self::VeryHigh,
		Self::Most,
	];
}
