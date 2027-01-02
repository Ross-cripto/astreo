use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{Act, BranchUse, Branches, Limit, PathUse, Watch};
use crate::{CodeText, ProjectId, audit::CheckKind};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct GuardrailId(pub String);

/// Something that a person wants to hold always, and what makes it hold.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Guardrail {
	pub id: GuardrailId,
	pub area: Area,
	pub name: Name,
	pub scope: Scope,
	pub check: Check,
	/// What its check said the last time, in a few words: «la mayor, 31».
	pub now: Option<String>,
	/// What the window can draw of it.
	pub show: Option<Show>,
	/// The person has not seen it since it was made.
	pub new: bool,
}

/// In the order they are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Area {
	Interface,
	Code,
	/// That people can read the code.
	Reading,
	Data,
	Tests,
	Security,
}

impl Area {
	pub const ALL: [Self; 6] = [
		Self::Interface,
		Self::Code,
		Self::Reading,
		Self::Data,
		Self::Tests,
		Self::Security,
	];
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Name {
	/// One that Astreo brings. The window has its words.
	Starting(Starting),
	/// One that came out of a conversation, in the person's language.
	Own(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Starting {
	/// Works in a copy, not in the person's folder.
	Copy,
	/// Does not see the person's keys.
	Keys,
	/// Nothing leaves the computer without a yes.
	Leaving,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
	Everywhere,
	Project(ProjectId),
}

impl Scope {
	pub fn holds_in(self, project: ProjectId) -> bool {
		match self {
			Self::Everywhere => true,
			Self::Project(own) => own == project,
		}
	}
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Check {
	/// Looked at before each thing the agent does.
	Limits(Vec<Limit>),
	/// A small program of the harness, which looks at the result.
	Script(Script),
	/// A task does not end until the project's own check of this kind ends well.
	Ends(CheckKind),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Script {
	pub file: String,
	pub code: Vec<CodeText>,
}

impl Script {
	/// What runs it, by the end of its name. Nothing when nobody knows.
	pub fn program(&self) -> Option<&'static str> {
		Self::runs_with(&self.file)
	}

	pub(super) fn runs_with(file: &str) -> Option<&'static str> {
		let (_, end) = file.rsplit_once('.')?;
		Some(match end {
			"sh" => "sh",
			"py" => "python3",
			"js" | "mjs" | "cjs" | "ts" | "mts" => "node",
			"rb" => "ruby",
			"php" => "php",
			_ => return None,
		})
	}

	/// The same only for the same program.
	pub(crate) fn print(&self) -> String {
		let all = format!("{}\n{}", self.file, self.text());
		let print = Sha256::digest(all);
		print[..12]
			.iter()
			.map(|byte| format!("{byte:02x}"))
			.collect()
	}

	pub fn text(&self) -> String {
		let mut text = String::new();
		for line in &self.code {
			text.push_str(&line.text);
			text.push('\n');
		}
		text
	}
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Show {
	Colors(Vec<Swatch>),
	Letter {
		font: String,
		/// In pixels.
		sizes: Vec<u16>,
	},
	/// A screen this wide, in pixels, with its title.
	Width {
		pixels: u16,
		title: String,
	},
	/// A field and a button that are reached with the keyboard.
	Keyboard {
		field: String,
		button: String,
	},
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Swatch {
	pub name: String,
	/// As 0xRRGGBB.
	pub color: u32,
}

impl Guardrail {
	pub fn limits(&self) -> &[Limit] {
		match &self.check {
			Check::Limits(limits) => limits,
			_ => &[],
		}
	}

	/// True when changing it for `new` lets through something that it does not, so the person has to
	/// say yes in the window and not only to an agent.
	pub fn is_softer(&self, new: &Self) -> bool {
		let narrower = self.scope != new.scope && new.scope != Scope::Everywhere;
		let other_check = match (&self.check, &new.check) {
			(Check::Limits(_), Check::Limits(_)) => false,
			(old, new) => old != new,
		};
		narrower
			|| other_check
			|| !self.limits().iter().all(|old| {
				new.limits()
					.iter()
					.any(|new| new.watch == old.watch && new.act >= old.act)
			})
	}

	/// The ones that hold everywhere from the first day.
	pub fn starting() -> Vec<Self> {
		Starting::ALL
			.map(|starting| Self {
				id: GuardrailId(starting.id().into()),
				area: Area::Security,
				name: Name::Starting(starting),
				scope: Scope::Everywhere,
				check: Check::Limits(starting.limits()),
				now: None,
				show: None,
				new: false,
			})
			.into()
	}
}

/// Files that hold keys and passwords.
const KEY_FILES: &[&str] = &[
	"**/.env",
	"**/.env.*",
	"**/.envrc",
	"**/.netrc",
	"**/.pgpass",
	"**/*.pem",
	"**/*.p12",
	"**/*.pfx",
	"**/*.keystore",
	"**/id_rsa",
	"**/id_ed25519",
	"**/id_ecdsa",
	"**/credentials.json",
	"**/service-account*.json",
	"~/.ssh/**",
	"~/.aws/**",
	"~/.azure/**",
	"~/.gnupg/**",
	"~/.kube/**",
	"~/.docker/config.json",
	"~/.npmrc",
	"~/.pypirc",
	"~/.git-credentials",
	"~/.cargo/credentials*",
	"~/.config/gh/**",
	"~/.config/git/credentials",
	"~/.config/gcloud/**",
	"~/.claude/.credentials.json",
	"~/.codex/auth.json",
	"~/.password-store/**",
	"~/Library/Keychains/**",
	"~/.local/share/keyrings/**",
];

const KEY_FILES_WITHOUT_KEYS: &[&str] = &[
	"**/.env.example",
	"**/.env.sample",
	"**/.env.template",
	"**/.env.dist",
	"~/.ssh/*.pub",
	"~/.ssh/known_hosts",
];

/// Commands that print or keep a key.
const KEY_COMMANDS: &[&str] = &[
	"gh auth token",
	"gh auth status --show-token",
	"security find-generic-password",
	"security find-internet-password",
	"security dump-keychain",
	"secret-tool lookup",
	"pass show",
	"op read",
	"git credential fill",
	"gcloud auth print-access-token",
	"aws configure get",
];

/// Commands that change the computer and not only the copy.
const OUTSIDE_COMMANDS: &[&str] = &[
	"sudo",
	"doas",
	"git config --global *",
	"git config --system *",
	"npm config set",
	"crontab *",
	"launchctl load",
	"launchctl bootstrap",
	"launchctl bootout",
	"systemctl enable",
	"systemctl start",
	"systemctl stop",
	"systemctl restart",
];

/// Commands that publish the project or put it where other people use it.
const PUBLISHING: &[&str] = &[
	"npm publish",
	"pnpm publish",
	"yarn publish",
	"yarn npm publish",
	"bun publish",
	"cargo publish",
	"gem push",
	"twine upload",
	"uv publish",
	"poetry publish",
	"docker push",
	"podman push",
	"vercel",
	"netlify deploy",
	"wrangler deploy",
	"wrangler publish",
	"firebase deploy",
	"fly deploy",
	"flyctl deploy",
	"heroku *",
	"railway up",
	"terraform apply",
	"terraform destroy",
	"pulumi up",
	"kubectl apply",
	"kubectl delete",
	"helm install",
	"helm upgrade",
	"cdk deploy",
	"serverless deploy",
	"eas submit",
];

impl Starting {
	const ALL: [Self; 3] = [Self::Copy, Self::Keys, Self::Leaving];

	fn id(self) -> &'static str {
		match self {
			Self::Copy => "copy",
			Self::Keys => "keys",
			Self::Leaving => "leaving",
		}
	}

	pub(crate) fn named(id: &GuardrailId) -> Option<Self> {
		Self::ALL.into_iter().find(|starting| starting.id() == id.0)
	}

	fn limits(self) -> Vec<Limit> {
		use BranchUse::{Erase, Force, Merge, Push, Write};
		let all = |words: &[&str]| {
			words
				.iter()
				.map(|word| (*word).to_owned())
				.collect::<Vec<_>>()
		};
		let limit = |act, watch| Limit { watch, act };
		let commands = |act, like| limit(act, Watch::Command { like: all(like) });
		match self {
			Self::Copy => vec![
				limit(
					Act::Stop,
					Watch::Outside {
						does: vec![PathUse::Write, PathUse::Delete],
					},
				),
				commands(Act::Stop, OUTSIDE_COMMANDS),
			],
			Self::Keys => vec![
				limit(Act::Stop, Watch::Secret),
				limit(
					Act::Stop,
					Watch::Path {
						does: vec![PathUse::Read],
						like: all(KEY_FILES),
						except: all(KEY_FILES_WITHOUT_KEYS),
					},
				),
				commands(Act::Stop, KEY_COMMANDS),
			],
			Self::Leaving => vec![
				limit(
					Act::Stop,
					Watch::Branch {
						does: vec![Write, Push, Force, Erase],
						names: Branches::Protected,
					},
				),
				limit(
					Act::Stop,
					Watch::Branch {
						does: vec![Force],
						names: Branches::Any,
					},
				),
				limit(
					Act::Ask,
					Watch::Branch {
						does: vec![Push, Erase, Merge],
						names: Branches::Any,
					},
				),
				commands(Act::Ask, PUBLISHING),
				limit(
					Act::Ask,
					Watch::Host {
						like: all(&["*"]),
						except: Vec::new(),
						sending: true,
					},
				),
			],
		}
	}
}
