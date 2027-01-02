use std::sync::Arc;

use serde_json::{Map, Value, json};

use super::{
	codex,
	live::{Mode, Model},
};
use crate::{
	Agent, Effort,
	tools::{self, Door},
};

/// What can be changed in a session, as the agent last told it.
#[derive(Default)]
pub(super) struct Settings(Vec<Setting>);

struct Setting {
	id: String,
	category: String,
	now: String,
	values: Vec<Model>,
}

/// Something to change. The values go from the best to the last resort: not every computer has all.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Change {
	pub id: String,
	pub values: Vec<String>,
}

const MODE: &str = "mode";
const MODEL: &str = "model";
/// Each agent has another name for it, in this category.
const EFFORT: &str = "thought_level";
/// Codex keeps apart whether it plans and what it may do.
const PLANS: &str = "collaboration_mode";

impl Settings {
	pub fn read(options: &Value) -> Option<Self> {
		let word = |value: &Value| value.as_str().unwrap_or_default().to_owned();
		let value = |option: &Value| Model {
			id: option["value"].as_str().unwrap_or_default().into(),
			name: word(&option["name"]),
			description: word(&option["description"]),
		};
		let read = options.as_array()?.iter().map(|setting| {
			let values = setting["options"].as_array().into_iter().flatten();
			Setting {
				id: word(&setting["id"]),
				category: word(&setting["category"]),
				now: word(&setting["currentValue"]),
				values: values
					.flat_map(|option| match option["options"].as_array() {
						Some(group) => group.iter().map(value).collect(),
						None => vec![value(option)],
					})
					.collect(),
			}
		});
		Some(Self(read.collect()))
	}

	fn get(&self, id: &str) -> Option<&Setting> {
		let by_category = || self.0.iter().find(|setting| setting.category == id);
		self.0
			.iter()
			.find(|setting| setting.id == id)
			.or_else(by_category)
	}

	/// The values that are left to try, or nothing when it is already as wanted.
	pub fn left(&self, change: &Change) -> Option<(String, Vec<String>)> {
		let setting = self.get(&change.id)?;
		let there = |value: &&String| setting.values.iter().any(|other| *other.id == ***value);
		let values: Vec<_> = change.values.iter().filter(there).cloned().collect();
		(*values.first()? != setting.now).then(|| (setting.id.clone(), values))
	}

	/// The agent changed its mode by itself.
	pub fn set_mode(&mut self, mode: &str) {
		if let Some(setting) = self.0.iter_mut().find(|setting| setting.id == MODE) {
			setting.now = mode.into();
		}
	}

	pub fn models(&self) -> Arc<[Model]> {
		self.get(MODEL)
			.map(|setting| setting.values.clone())
			.unwrap_or_default()
			.into()
	}

	/// The model in use and its name.
	pub fn model(&self) -> Option<(Arc<str>, String)> {
		let setting = self.get(MODEL)?;
		let Some(model) = setting
			.values
			.iter()
			.find(|value| *value.id == *setting.now)
		else {
			return (!setting.now.is_empty())
				.then(|| (setting.now.as_str().into(), setting.now.clone()));
		};
		// For the one that is chosen by default, the name only says so, and which one is in the
		// description: "Opus 4.1 · For complex work".
		let name = if *model.id == *"default" && !model.description.is_empty() {
			model
				.description
				.split([',', '·', '('])
				.next()
				.unwrap_or_default()
				.trim()
		} else {
			&model.name
		};
		Some((model.id.clone(), name.to_owned()))
	}

	/// Codex asks before each thing it does.
	pub fn codex_asks(&self) -> bool {
		self.0
			.iter()
			.any(|setting| setting.id == MODE && setting.now == codex::ASKS)
	}

	/// Claude has no way of working in which it does without asking what it was not told to ask.
	pub fn claude_asks(&self) -> bool {
		let asks = |setting: &Setting| ["default", "plan"].contains(&&*setting.now);
		self.0
			.iter()
			.any(|setting| setting.id == MODE && asks(setting))
	}

	/// `before` is the one that was wanted, for when the agent has only one way for several.
	pub fn mode(&self, agent: Agent, boxed: bool, judged: bool, before: Mode) -> Option<Mode> {
		let now = |id| {
			self.0
				.iter()
				.find(|setting| setting.id == id)
				.map(|setting| &*setting.now)
		};
		let plans = match agent {
			Agent::Codex => now(PLANS) == Some("plan"),
			_ => now(MODE)? == "plan",
		};
		Some(match now(MODE)? {
			_ if plans => Mode::Plan,
			codex::ASKS | "default" if judged && boxed && before == Mode::Free => Mode::Free,
			"bypassPermissions" | "auto" | "acceptEdits" | "agent" | "agent-full-access"
				if boxed =>
			{
				Mode::Free
			}
			_ => Mode::Careful,
		})
	}
}

impl Change {
	pub fn model(id: &str) -> Self {
		Self::new(MODEL, &[id])
	}

	pub fn effort(effort: Effort) -> Self {
		let levels: &[&str] = match effort {
			Effort::Low => &["low"],
			Effort::Medium => &["medium"],
			Effort::High => &["high"],
			Effort::VeryHigh => &["xhigh", "high"],
			Effort::Most => &["max", "xhigh", "high"],
		};
		Self::new(EFFORT, levels)
	}

	pub fn mode(agent: Agent, mode: Mode, boxed: bool, judged: bool) -> Vec<Self> {
		if agent != Agent::Codex {
			let values: &[&str] = match mode {
				Mode::Plan => &["plan"],
				// It asks for everything, and who judges it knows the mode too.
				_ if judged => &["default"],
				Mode::Free => &["bypassPermissions", "auto", "acceptEdits"],
				Mode::Careful => &["default"],
			};
			return vec![Self::new(MODE, values)];
		}
		let access: &[&str] = match mode {
			// Who judges it knows the mode too.
			_ if judged => &[codex::ASKS],
			Mode::Free => &["agent-full-access", "agent", "workspace-write"],
			Mode::Careful => &["workspace-write", "read-only"],
			// It is told not to change anything. In the box it can look at all there is to do it.
			Mode::Plan if boxed => &["agent-full-access", "read-only"],
			Mode::Plan => &["read-only"],
		};
		let plans = if mode == Mode::Plan {
			"plan"
		} else {
			"default"
		};
		// First what it may do: between one and the other it must not have more than wanted.
		vec![Self::new(MODE, access), Self::new(PLANS, &[plans])]
	}

	fn new(id: &str, values: &[&str]) -> Self {
		Self {
			id: id.into(),
			values: values.iter().map(|value| (*value).into()).collect(),
		}
	}
}

/// What only Claude's adapter understands, when it starts a session. `path` is its `PATH`.
pub(super) fn claude_meta(
	boxed: bool,
	judged: bool,
	strange: bool,
	path: Option<&str>,
) -> Option<Map<String, Value>> {
	let mut settings = Map::new();
	if boxed {
		// Its own box cannot be made inside another, and then its commands would not run.
		settings.insert("sandbox".into(), json!({ "enabled": false }));
	}
	if judged {
		settings.extend(claude_asks(path));
	}
	if settings.is_empty() {
		return None;
	}
	let mut options = json!({ "settings": settings });
	if judged {
		// What the project or the agent itself writes in its settings is under this.
		options["managedSettings"] = json!({
			"allowManagedHooksOnly": true,
			"allowManagedPermissionRulesOnly": true,
			"disableSkillShellExecution": true,
			"permissions": permissions(),
			"strictKnownMarketplaces": [],
		});
		options["strictMcpConfig"] = true.into();
		options["disallowedTools"] = json!(UNJUDGED);
	}
	if strange {
		// By name, so that one that a later Claude brings is not there either.
		options["tools"] = json!(WITH_STRANGERS);
		options["disallowedTools"] = json!([UNJUDGED, SHELLS].concat());
		// What the project brings for Claude is for it to read, and not what Claude does as it starts.
		options["settingSources"] = json!(["user"]);
	}
	let meta = json!({ "claudeCode": { "options": options } });
	meta.as_object().cloned()
}

/// Adds the tools of Astreo to what starts a session. Here and not with the other servers, where
/// there is no place to say that the first turn waits for them.
pub(super) fn give_tools(params: &mut Value, door: &Door) {
	params["_meta"]["claudeCode"]["options"]["mcpServers"] = json!({
		tools::NAME: {
			"type": "stdio",
			"command": door.program,
			"args": door.arguments,
			"alwaysLoad": true,
			// Each tool has its own time, which is counted here.
			"timeout": tools::PATIENCE.as_millis() as u64,
		},
	});
}

/// Leaves it without what makes it somebody who writes code. What it searches for in the web, its
/// maker does for it.
pub(super) fn strip(params: &mut Value, searches: bool) {
	let tools: &[&str] = if searches { &["WebSearch"] } else { &[] };
	let options = &mut params["_meta"]["claudeCode"]["options"];
	options["tools"] = json!(tools);
	// Nobody opens it again, and what was said in it is kept by Astreo.
	options["persistSession"] = false.into();
	if params["systemPrompt"].is_object() {
		params["systemPrompt"]["mode"] = "override".into();
	}
}

/// A rule to ask is above every other rule and every mode.
fn permissions() -> Value {
	json!({
		"ask": JUDGED,
		"disableAutoMode": "disable",
		"disableBypassPermissionsMode": "disable",
	})
}

/// Also said here, because a company with settings of its own for Claude Code leaves out the others.
fn claude_asks(path: Option<&str>) -> Map<String, Value> {
	let mut settings = Map::new();
	settings.insert("permissions".into(), permissions());
	settings.insert("disableSkillShellExecution".into(), true.into());
	settings.insert("disableClaudeAiConnectors".into(), true.into());
	// It would be in the folder that all the tasks share.
	settings.insert("autoMemoryEnabled".into(), false.into());
	// Programs that the settings of a project can name, and that nobody would hear of.
	for helper in HELPERS {
		settings.insert((*helper).into(), "".into());
	}
	let empty = VARIABLES.iter().map(|name| ((*name).into(), "".into()));
	// Or a program of the project could have the name of one that only looks.
	let same = path.map(|path| ("PATH".into(), path.into()));
	settings.insert("env".into(), Value::Object(empty.chain(same).collect()));
	settings
}

const HELPERS: &[&str] = &[
	"apiKeyHelper",
	"awsAuthRefresh",
	"awsCredentialExport",
	"customHeadersHelper",
	"gcpAuthRefresh",
	"otelHeadersHelper",
	"proxyAuthHelper",
];

/// With these in the settings of a project, a command is not the one that was judged.
const VARIABLES: &[&str] = &[
	"BASH_ENV",
	"CLAUDE_CODE_SHELL",
	"CLAUDE_CODE_SHELL_PREFIX",
	"CLAUDE_ENV_FILE",
	"DYLD_INSERT_LIBRARIES",
	"ENV",
	"LD_PRELOAD",
];

/// Tools of Claude that take it out of the copy, or make it work when nobody asked it to.
const UNJUDGED: &[&str] = &[
	"CronCreate",
	"EnterWorktree",
	"ExitWorktree",
	"PushNotification",
	"RemoteTrigger",
	"ScheduleWakeup",
];

/// The ones of Claude that run something.
const SHELLS: &[&str] = &["Bash", "BashOutput", "KillShell", "Monitor", "PowerShell"];

/// All that Claude has by itself in a project of others. None of them runs anything.
const WITH_STRANGERS: &[&str] = &[
	"Agent",
	"AskUserQuestion",
	"Edit",
	"EnterPlanMode",
	"ExitPlanMode",
	"Glob",
	"Grep",
	"NotebookEdit",
	"Read",
	"TaskCreate",
	"TaskGet",
	"TaskList",
	"TaskUpdate",
	"TodoWrite",
	"WebSearch",
	"Write",
];

/// Claude's tools that do something a [`Judge`](super::Judge) has to hear of first.
pub(super) const JUDGED: &[&str] = &[
	"Bash",
	"Edit",
	"Glob",
	"Grep",
	"Monitor",
	"NotebookEdit",
	"Read",
	"WebFetch",
	"WebSearch",
	"Write",
];

#[cfg(test)]
mod tests {
	use super::*;

	fn settings(now: &str, modes: &[&str]) -> Settings {
		let modes: Vec<_> = modes
			.iter()
			.map(|it| json!({ "value": it, "name": it }))
			.collect();
		Settings::read(&json!([
			{ "id": "mode", "category": "mode", "currentValue": now, "options": modes },
			{ "id": "model", "category": "model", "currentValue": "default", "options": [
				{ "value": "default", "name": "Default (recommended)", "description": "Opus 4.1 · For complex work" },
				{ "group": "more", "name": "More", "options": [{ "value": "haiku", "name": "Haiku 4.5" }] },
			]},
		]))
		.unwrap()
	}

	#[test]
	fn a_mode_that_is_not_there_gives_way_to_the_next() {
		let free = &Change::mode(Agent::Claude, Mode::Free, true, false)[0];
		let left = settings("default", &["default", "auto", "acceptEdits"]).left(free);
		assert_eq!(
			left,
			Some(("mode".into(), vec!["auto".into(), "acceptEdits".into()]))
		);
		assert_eq!(
			settings("bypassPermissions", &["bypassPermissions"]).left(free),
			None
		);
	}

	#[test]
	fn it_thinks_as_much_as_its_model_can() {
		let settings = Settings::read(&json!([
			{ "id": "effort", "category": "thought_level", "currentValue": "medium", "options": [
				{ "value": "low" }, { "value": "medium" }, { "value": "high" },
			]},
		]))
		.unwrap();
		let high = Some(("effort".into(), vec!["high".into()]));
		assert_eq!(settings.left(&Change::effort(Effort::Most)), high);
		assert_eq!(settings.left(&Change::effort(Effort::Medium)), None);
		assert_eq!(Settings::default().left(&Change::effort(Effort::Low)), None);
	}

	#[test]
	fn with_strangers_it_has_no_shell_and_starts_with_nothing_of_theirs() {
		let options = |strange| {
			let meta = claude_meta(true, true, strange, None).unwrap();
			meta["claudeCode"]["options"].clone()
		};
		let has = |list: &Value, tool: &str| list.as_array().unwrap().contains(&json!(tool));
		let with_them = options(true);
		for shell in SHELLS {
			assert!(has(&with_them["disallowedTools"], shell), "{shell}");
			assert!(!has(&with_them["tools"], shell), "{shell}");
		}
		assert!(has(&with_them["disallowedTools"], "EnterWorktree"));
		assert_eq!(with_them["settingSources"], json!(["user"]));
		let own = options(false);
		assert!(!has(&own["disallowedTools"], "Bash"));
		assert!(own["tools"].is_null() && own["settingSources"].is_null());
	}

	#[test]
	fn without_a_box_it_is_never_free() {
		let settings = settings("auto", &["auto"]);
		assert_eq!(
			settings.mode(Agent::Claude, true, false, Mode::Plan),
			Some(Mode::Free)
		);
		assert_eq!(
			settings.mode(Agent::Claude, false, true, Mode::Free),
			Some(Mode::Careful)
		);
	}

	#[test]
	fn codex_asks_in_every_mode_when_it_is_judged() {
		for mode in [Mode::Free, Mode::Careful, Mode::Plan] {
			let access = &Change::mode(Agent::Codex, mode, true, true)[0];
			assert_eq!(access.values, [codex::ASKS]);
			let settings = settings(codex::ASKS, &[codex::ASKS]);
			assert!(settings.codex_asks());
			let same = if mode == Mode::Free {
				mode
			} else {
				Mode::Careful
			};
			assert_eq!(settings.mode(Agent::Codex, true, true, mode), Some(same));
		}
		assert!(!settings("agent-full-access", &[codex::ASKS]).codex_asks());
	}

	#[test]
	fn the_model_has_the_name_people_know() {
		let settings = settings("auto", &["auto"]);
		assert_eq!(
			settings.model(),
			Some(("default".into(), "Opus 4.1".into()))
		);
		assert_eq!(settings.models().len(), 2);
	}
}
