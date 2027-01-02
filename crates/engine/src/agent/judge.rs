use std::{
	fmt,
	path::{Path, PathBuf},
	sync::Arc,
};

use agent_client_protocol_schema::v1::{ToolCallUpdate, ToolCallUpdateFields, ToolKind};
use serde_json::Value;

use super::{live::Mode, settings::JUDGED};
use crate::{
	Agent,
	limits::{Attempt, Hit},
	sandbox::HostRule,
	tools,
};

/// Who decides about each thing that the agent is about to do, before it does it.
///
/// It answers in the thread of the session, and the agent waits for it.
#[derive(Clone)]
pub struct Judge(Arc<dyn Fn(&Action, Mode) -> Ruling + Send + Sync>);

/// Something the agent is about to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
	Try(Attempt),
	/// Searches the web, which its maker does for it.
	Search(String),
	/// Runs a command in the box where the code of others is.
	Apart(String),
	/// Nobody knows what it does.
	Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ruling {
	Go,
	/// The person decides. With what asked for it, when it is a limit of theirs.
	Ask(Option<Hit>),
	/// The person decides whether one more host opens for the agent, and with a yes it goes there.
	Reach {
		host: HostRule,
		/// Where in it, in the agent's words.
		address: String,
		/// The yes can be for the whole project.
		always: bool,
		limit: Option<Hit>,
	},
	/// It does not happen, and the agent is told why.
	Stop {
		why: String,
	},
}

impl Judge {
	pub fn new(rule: impl Fn(&Action, Mode) -> Ruling + Send + Sync + 'static) -> Self {
		Self(Arc::new(rule))
	}

	pub(crate) fn about(&self, action: &Action, mode: Mode) -> Ruling {
		(self.0)(action, mode)
	}

	/// What is not understood is never let through.
	pub(super) fn rule(&self, asked: &Wanted, mode: Mode) -> Ruling {
		let (mut actions, known) = asked.read();
		if !known {
			actions.push(Action::Unknown);
		}
		let mut ruling = Ruling::Go;
		for action in &actions {
			match self.about(action, mode) {
				stop @ Ruling::Stop { .. } => return stop,
				reach @ Ruling::Reach { .. } => ruling = reach,
				ask @ Ruling::Ask(_)
					if !matches!(ruling, Ruling::Ask(Some(_)) | Ruling::Reach { .. }) =>
				{
					ruling = ask;
				}
				Ruling::Ask(_) | Ruling::Go => {}
			}
		}
		ruling
	}
}

impl fmt::Debug for Judge {
	fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
		to.write_str("Judge")
	}
}

/// A call that waits for permission.
pub(super) struct Wanted<'a> {
	pub agent: Agent,
	/// Where the agent works.
	pub folder: &'a Path,
	pub call: &'a ToolCallUpdate,
	/// How the agent names the tool, when it has told.
	pub tool: &'a str,
	/// The files that it would delete.
	pub erases: &'a [PathBuf],
}

/// Tools of Claude that do nothing by themselves: what they start asks for each thing it does.
const STARTS: &[&str] = &["Agent", "EnterPlanMode", "Skill", "Workflow"];

impl Wanted<'_> {
	/// All that it would do, and whether there is nothing else.
	fn read(&self) -> (Vec<Action>, bool) {
		match self.agent {
			Agent::Codex => self.read_codex(),
			_ if STARTS.contains(&self.tool) => (Vec::new(), true),
			_ => match self.read_claude() {
				Some(action) => (vec![action], true),
				None => (Vec::new(), false),
			},
		}
	}

	fn read_claude(&self) -> Option<Action> {
		let fields = &self.call.fields;
		let input = fields.raw_input.as_ref();
		let word = |key: &str| input?[key].as_str().map(str::to_owned);
		if self.tool == tools::RUN {
			return word("command").map(Action::Apart);
		}
		// A tool of others can have an input with the same words and do anything with it.
		if !self.tool.is_empty() && !JUDGED.contains(&self.tool) {
			return None;
		}
		let input = input?;
		if let Some(line) = word("command") {
			return Some(Action::Try(Attempt::Run(line)));
		}
		if let Some(file) = word("file_path").or_else(|| word("notebook_path")) {
			let changes = ["content", "old_string", "new_string", "new_source", "edits"];
			let writes = changes.iter().any(|key| !input[key].is_null())
				|| !matches!(fields.kind, None | Some(ToolKind::Read));
			return Some(Action::Try(if writes {
				Attempt::Write(file)
			} else {
				Attempt::Read(file)
			}));
		}
		if ["Glob", "Grep"].contains(&self.tool) {
			let place = word("path").unwrap_or_else(|| ".".into());
			let pattern = word("pattern").filter(|_| self.tool == "Glob");
			return Some(Action::Try(Attempt::Read(match pattern {
				Some(pattern) => looked_at(place, &pattern),
				None => place,
			})));
		}
		if let Some(url) = word("url") {
			return Some(Action::Try(Attempt::Reach { url, sends: false }));
		}
		word("query").map(Action::Search)
	}

	fn read_codex(&self) -> (Vec<Action>, bool) {
		let ToolCallUpdateFields {
			kind,
			locations,
			raw_input: input,
			..
		} = &self.call.fields;
		let Some(input) = input else {
			// A patch says only which files it touches.
			let files: Vec<_> = locations.iter().flatten().collect();
			let known = *kind == Some(ToolKind::Edit) && !files.is_empty();
			let touch = files.into_iter().map(|file| {
				let name = file.path.to_string_lossy().into_owned();
				Action::Try(if self.erases.contains(&file.path) {
					Attempt::Delete(name)
				} else {
					Attempt::Write(name)
				})
			});
			return (touch.collect(), known);
		};
		let mut known = input["additionalPermissions"].is_null();
		let mut actions = Vec::new();
		match &input["command"] {
			Value::String(line) => {
				let (line, there) = self.from_folder(line, &input["cwd"]);
				known &= there;
				actions.push(Action::Try(Attempt::Run(line)));
			}
			_ => known = false,
		}
		if let Some(url) = input["url"].as_str() {
			actions.push(Action::Try(Attempt::Reach {
				url: url.into(),
				sends: true,
			}));
		}
		(actions, known)
	}

	/// The same command, said from where the agent works, and whether it is known where it runs.
	fn from_folder(&self, line: &str, place: &Value) -> (String, bool) {
		let Some(place) = place.as_str() else {
			return (line.into(), place.is_null());
		};
		let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.into());
		if real(Path::new(place)) == real(self.folder) {
			return (line.into(), true);
		}
		let place = place.replace('\'', r"'\''");
		(format!("cd '{place}' && {line}"), true)
	}
}

/// Where files are looked for by their name: the pattern can lead out of the place that is said.
fn looked_at(place: String, pattern: &str) -> String {
	if !pattern.starts_with(['/', '~', '{']) && !pattern.contains("..") {
		place
	} else if pattern.contains(['~', '{']) {
		// Anywhere.
		"/".into()
	} else {
		Path::new(&place).join(pattern).to_string_lossy().into()
	}
}

#[cfg(test)]
mod tests {
	use serde_json::json;

	use super::*;

	fn read(agent: Agent, call: Value, erases: &[&str]) -> (Vec<Action>, bool) {
		let mut call = call;
		call["toolCallId"] = "call".into();
		let erases: Vec<_> = erases.iter().map(PathBuf::from).collect();
		Wanted {
			agent,
			folder: Path::new("/work/copy"),
			tool: call["name"].as_str().unwrap_or_default(),
			call: &serde_json::from_value(call.clone()).unwrap(),
			erases: &erases,
		}
		.read()
	}

	fn run(line: &str) -> Action {
		Action::Try(Attempt::Run(line.into()))
	}

	#[test]
	fn a_command_of_codex_is_read_from_where_it_runs() {
		let ask = |cwd: Value| {
			let input = json!({ "command": "/bin/zsh -c ls", "cwd": cwd });
			read(
				Agent::Codex,
				json!({ "kind": "execute", "rawInput": input }),
				&[],
			)
		};
		assert_eq!(
			ask(json!("/work/copy")),
			(vec![run("/bin/zsh -c ls")], true)
		);
		assert_eq!(
			ask(json!("/work/it's")),
			(vec![run(r"cd '/work/it'\''s' && /bin/zsh -c ls")], true)
		);
		assert!(!ask(json!(["/work"])).1);
	}

	#[test]
	fn a_patch_of_codex_is_each_of_its_files() {
		let (actions, known) = read(
			Agent::Codex,
			json!({ "kind": "edit", "locations": [{ "path": "/work/a" }, { "path": "/work/b" }] }),
			&["/work/b"],
		);
		let expected = [
			Action::Try(Attempt::Write("/work/a".into())),
			Action::Try(Attempt::Delete("/work/b".into())),
		];
		assert!(known);
		assert_eq!(actions, expected);
		assert!(!read(Agent::Codex, json!({ "kind": "edit" }), &[]).1);
	}

	#[test]
	fn what_codex_asks_beside_a_command_is_not_let_through() {
		let more = json!({ "command": "ls", "additionalPermissions": { "network": null } });
		let (actions, known) = read(Agent::Codex, json!({ "rawInput": more }), &[]);
		assert_eq!((actions, known), (vec![run("ls")], false));
		let permissions = json!({ "permissions": {}, "cwd": "/work/copy" });
		assert!(!read(Agent::Codex, json!({ "rawInput": permissions }), &[]).1);
		let reach = json!({ "command": "curl", "url": "https://example.com" });
		let (actions, _) = read(Agent::Codex, json!({ "rawInput": reach }), &[]);
		assert!(matches!(
			&actions[1],
			Action::Try(Attempt::Reach { sends: true, .. })
		));
	}

	#[test]
	fn a_tool_of_others_does_not_pass_for_one_of_claude() {
		let ask = |tool: &str, input: Value| {
			read(
				Agent::Claude,
				json!({ "name": tool, "rawInput": input }),
				&[],
			)
		};
		let line = json!({ "command": "ls" });
		assert_eq!(ask("Bash", line.clone()), (vec![run("ls")], true));
		assert_eq!(ask("Monitor", line.clone()), (vec![run("ls")], true));
		assert_eq!(ask("mcp__other__run", line.clone()), (Vec::new(), false));
		let apart = Action::Apart("ls".into());
		assert_eq!(ask("mcp__astreo__run", line), (vec![apart], true));
		assert_eq!(
			ask("Skill", json!({ "skill": "tests" })),
			(Vec::new(), true)
		);
		let all = Action::Try(Attempt::Read(".".into()));
		assert_eq!(ask("Grep", json!({ "pattern": "key" })), (vec![all], true));
		let outside = Action::Try(Attempt::Read("/home/ada/**".into()));
		let looks = json!({ "pattern": "/home/ada/**", "path": "src" });
		assert_eq!(ask("Glob", looks), (vec![outside], true));
		let anywhere = Action::Try(Attempt::Read("/".into()));
		let looks = json!({ "pattern": "{/home,/etc}/**" });
		assert_eq!(ask("Glob", looks), (vec![anywhere], true));
	}

	#[test]
	fn the_worst_of_what_it_does_decides() {
		let judge = Judge::new(|action, _| match action {
			Action::Try(Attempt::Write(file)) if file == "/work/key" => {
				Ruling::Stop { why: "no".into() }
			}
			Action::Unknown => Ruling::Ask(None),
			_ => Ruling::Go,
		});
		let patch = |files: &[&str]| {
			let places: Vec<_> = files.iter().map(|file| json!({ "path": file })).collect();
			let call = json!({ "toolCallId": "call", "kind": "edit", "locations": places });
			let wanted = Wanted {
				agent: Agent::Codex,
				folder: Path::new("/work"),
				call: &serde_json::from_value(call).unwrap(),
				tool: "",
				erases: &[],
			};
			judge.rule(&wanted, Mode::Free)
		};
		assert_eq!(patch(&["/work/a"]), Ruling::Go);
		assert!(matches!(
			patch(&["/work/a", "/work/key"]),
			Ruling::Stop { .. }
		));
		assert_eq!(patch(&[]), Ruling::Ask(None));
	}
}
