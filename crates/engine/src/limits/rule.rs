use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::{Agent, ProjectId};

/// One thing that is watched, and what happens when an agent is about to do it.
///
/// It is only data, so it can be written by talking, checked before it is kept and read by the
/// window. None of it is advice for a model: [`Limits::judge`](super::Limits::judge) applies it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limit {
	pub watch: Watch,
	pub act: Act,
}

/// From the softest to the hardest: when several limits see the same thing, the hardest wins.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Act {
	/// It goes on, and the person is told.
	Warn,
	/// It waits for the person to say yes.
	Ask,
	Stop,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Watch {
	/// Programs, with the words that say what they do: `npm publish`, `terraform destroy`. An option
	/// (`git reset --hard`) can be anywhere, and a last `*` asks for something more after it.
	Command { like: Vec<String> },
	/// Files and folders: `data/recipes/**` from the project, `~/…` from the person's folder, `/…`, or
	/// `**/.env` for anywhere.
	Path {
		does: Vec<PathUse>,
		like: Vec<String>,
		#[serde(default, skip_serializing_if = "Vec::is_empty")]
		except: Vec<String>,
	},
	/// Anything that is not in the task's own copy of the project.
	Outside { does: Vec<PathUse> },
	Branch {
		does: Vec<BranchUse>,
		names: Branches,
	},
	/// Other computers, by name: `api.example.com`, `*.example.com` or `*`. This one is never watched.
	Host {
		like: Vec<String>,
		#[serde(default, skip_serializing_if = "Vec::is_empty")]
		except: Vec<String>,
		/// Only when it sends something, not when it only reads.
		#[serde(default)]
		sending: bool,
	},
	/// A key or a password in a command, a commit or a message.
	Secret,
	/// See [`Measure::reaches`] for when an amount gets to `at`.
	Amount { of: Measure, at: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PathUse {
	Read,
	Write,
	Delete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BranchUse {
	/// A commit, a merge, a reset or a deletion, in this computer.
	Write,
	Push,
	/// A push that throws away what was there.
	Force,
	/// Deletes it where the project is published.
	Erase,
	/// Merges a pull request.
	Merge,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Branches {
	Any,
	/// The ones that the project protects: see [`Place::protected`].
	Protected,
	/// By name, with `*`.
	Like(Vec<String>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Measure {
	/// The share of the week of a plan that is used, out of 100.
	Week(Agent),
	TaskTokens,
	/// Times in a row that a task ends with the same failure.
	SameFailure,
	/// Tasks that would be working at once, with the one that wants to start.
	Tasks,
	Bots,
}

impl Measure {
	/// Of what is spent, `at` is where it acts. Of what works at once, `at` still fits.
	pub fn reaches(self, amount: u64, at: u64) -> bool {
		match self {
			Self::Week(_) | Self::TaskTokens | Self::SameFailure => amount >= at,
			Self::Tasks | Self::Bots => amount > at,
		}
	}
}

/// Something an agent is about to do.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Attempt {
	/// A command line, in the folder of the [`Place`].
	Run(String),
	Read(String),
	Write(String),
	Delete(String),
	/// Talks to another computer without a command, such as a page that a tool reads.
	Reach {
		url: String,
		#[serde(default)]
		sends: bool,
	},
	/// A text that is about to leave: what a commit adds, a pull request, a comment, a message.
	Say(String),
	Spend {
		of: Measure,
		amount: u64,
	},
}

/// What is needed to know what an attempt really touches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
	pub project: ProjectId,
	/// The task's own copy of the project.
	pub copy: PathBuf,
	/// Where a command starts, and what the paths of a tool hang from.
	pub folder: PathBuf,
	pub home: PathBuf,
	/// Other folders where it can write: the private one of the task and the temporary one.
	pub writable: Vec<PathBuf>,
	/// The branch of the copy. Nothing when it is in none.
	pub branch: Option<String>,
	/// The branches that nobody writes directly, by name.
	pub protected: Vec<String>,
}

/// What a limit saw, for the window to put into words.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Deed {
	/// The words of the limit: `npm publish`.
	Command(String),
	/// From the project's folder if it is inside, from `~/` if it is in the person's.
	Path {
		does: PathUse,
		path: String,
	},
	/// Without a name when the command does not let it be known.
	Branch {
		does: BranchUse,
		name: Option<String>,
	},
	Host {
		name: Option<String>,
		sends: bool,
	},
	Secret(SecretKind),
	Amount {
		of: Measure,
		amount: u64,
	},
	/// The command can't be followed, so it could be anything.
	Unclear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecretKind {
	PrivateKey,
	/// A key of a service whose keys have a shape of their own.
	Token(Service),
	/// A password inside an address, such as the one of a database.
	Address,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Service {
	Anthropic,
	Aws,
	GitHub,
	GitLab,
	Google,
	HuggingFace,
	Npm,
	OpenAi,
	PyPi,
	SendGrid,
	Slack,
	Stripe,
	Telegram,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Hit {
	/// The guardrail that has the limit. Nothing for the amounts of the settings.
	pub guardrail: Option<super::GuardrailId>,
	pub act: Act,
	pub deed: Deed,
}
