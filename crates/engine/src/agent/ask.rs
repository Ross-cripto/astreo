use std::collections::VecDeque;

use agent_client_protocol_schema::v1::{
	PermissionOption, PermissionOptionKind, RequestPermissionRequest, ToolCallContent,
	ToolCallUpdate, ToolKind,
};
use serde_json::{Map, Value, json};

use super::{
	hosts::{Host, cancelled},
	live::Choice,
	story::one_line,
};
use crate::{QuestionId, Reaching, limits::Hit};

/// Something the agent asked the person, from when it arrives until it is answered.
pub(super) struct Asked {
	/// The id of the message to answer. A host has one for each that waits for it.
	pub request: Value,
	/// The one of the conversation, once it is shown.
	pub question: Option<QuestionId>,
	/// The agent waits for the answer to go on.
	pub stops: bool,
	/// The limit of the person that asks for it.
	pub limit: Option<Hit>,
	pub what: What,
}

pub(super) enum What {
	Permission(Permission),
	Form(Form),
	Host(Host),
}

pub(super) struct Permission {
	pub call: Box<ToolCallUpdate>,
	pub text: String,
	/// The text of the plan, when what it asks is whether to start with it.
	pub plan: Option<String>,
	options: Vec<(PermissionOption, Choice)>,
}

/// Questions that are made one by one and answered all at once.
pub(super) struct Form {
	fields: VecDeque<Field>,
	content: Map<String, Value>,
	/// What it says when there is nothing to fill, only to accept.
	confirm: Option<String>,
}

struct Field {
	key: String,
	text: String,
	options: Vec<FieldOption>,
	several: bool,
	/// Where the person's own words go when there are options.
	own: Option<String>,
	/// What to choose, besides, when the answer is in own words.
	other: Option<Value>,
	number: bool,
}

struct FieldOption {
	value: Value,
	label: String,
	detail: String,
}

/// How a question is shown.
pub(super) struct Shown {
	pub text: String,
	pub options: Vec<String>,
	pub details: Vec<String>,
	pub several: bool,
	/// What each option does, when it is a permission.
	pub choices: Option<Vec<Choice>>,
	pub reaching: Option<Reaching>,
}

/// What an answer makes.
#[derive(Default)]
pub(super) struct Answered {
	/// What to send. There is none when the form has more questions.
	pub reply: Option<Value>,
	/// What the person wrote that has no place in the reply.
	pub say: Option<String>,
	pub yes: bool,
}

impl Asked {
	pub fn permission(request: Value, params: Value, free: bool) -> Option<Self> {
		let asked: RequestPermissionRequest = serde_json::from_value(params).ok()?;
		let meta = |key: &str| {
			let text = asked.meta.as_ref()?.get("permission")?.get(key)?.as_str()?;
			Some(text.to_owned())
		};
		let fields = &asked.tool_call.fields;
		let plan = fields
			.raw_input
			.as_ref()
			.and_then(|input| input["plan"].as_str());
		let is_plan = fields.kind == Some(ToolKind::SwitchMode) && plan.is_some();
		let title = one_line(fields.title.as_deref().unwrap_or_default());
		let text = match meta("title") {
			// The title of the call says nothing then, and the reason is apart.
			Some(title) => {
				let content = fields
					.content
					.iter()
					.flatten()
					.find_map(|content| match content {
						ToolCallContent::Content(content) => serde_json::to_value(&content.content)
							.ok()?["text"]
							.as_str()
							.map(str::to_owned),
						_ => None,
					});
				let parts = [Some(title), content, meta("description")];
				parts.into_iter().flatten().collect::<Vec<_>>().join("\n")
			}
			None => title,
		};
		let options = if is_plan {
			plan_options(asked.options, free)
		} else {
			options(asked.options)
		};
		let what = What::Permission(Permission {
			text,
			plan: plan.filter(|_| is_plan).map(str::to_owned),
			options,
			call: asked.tool_call.into(),
		});
		Some(Self {
			request,
			question: None,
			stops: true,
			limit: None,
			what,
		})
	}

	pub fn form(request: Value, params: &Value) -> Option<Self> {
		if params["mode"].as_str().is_some_and(|mode| mode != "form") {
			return None;
		}
		let properties = params["requestedSchema"]["properties"].as_object()?;
		let message = params["message"].as_str().unwrap_or_default();
		let is_own = |key: &str, field: &Value| {
			let of = |end: &str| {
				key.strip_suffix(end)
					.is_some_and(|key| properties.contains_key(key))
			};
			of("_custom") || field["_meta"]["codex"]["role"] == "user_note"
		};
		let asked = properties.iter().filter(|(key, field)| !is_own(key, field));
		let alone = asked.clone().count() == 1;
		let fields: VecDeque<_> = asked
			.map(|(key, field)| {
				let own = properties.iter().find(|(own, field)| {
					**own == format!("{key}_custom")
						|| field["_meta"]["codex"]["questionId"] == **key
				});
				Field::read(key, field, own.map(|(own, _)| own.clone()), message, alone)
			})
			.collect();
		let confirm = fields.is_empty().then(|| message.to_owned());
		let stops = params["_meta"]["codex"]["delivery"] != "async";
		let what = What::Form(Form {
			fields,
			content: Map::new(),
			confirm,
		});
		Some(Self {
			request,
			question: None,
			stops,
			limit: None,
			what,
		})
	}

	pub fn host(host: Host, limit: Option<Hit>) -> Self {
		Self {
			request: Value::Null,
			question: None,
			stops: true,
			limit,
			what: What::Host(host),
		}
	}

	pub fn shown(&self) -> Shown {
		match &self.what {
			What::Host(host) => host.shown(),
			What::Permission(permission) => {
				let labels = permission
					.options
					.iter()
					.map(|(option, _)| option.name.clone());
				Shown {
					text: permission.text.clone(),
					options: labels.collect(),
					details: Vec::new(),
					several: false,
					choices: Some(
						permission
							.options
							.iter()
							.map(|(_, choice)| *choice)
							.collect(),
					),
					reaching: None,
				}
			}
			What::Form(form) => match form.fields.front() {
				Some(field) => {
					let says = field.options.iter().any(|option| !option.detail.is_empty());
					let details = field.options.iter().filter(|_| says);
					Shown {
						text: field.text.clone(),
						options: field
							.options
							.iter()
							.map(|option| option.label.clone())
							.collect(),
						details: details.map(|option| option.detail.clone()).collect(),
						several: field.several,
						choices: None,
						reaching: None,
					}
				}
				None => Shown {
					text: form.confirm.clone().unwrap_or_default(),
					options: vec!["Yes".into(), "No".into()],
					details: Vec::new(),
					several: false,
					choices: Some(vec![Choice::Yes, Choice::No]),
					reaching: None,
				},
			},
		}
	}

	/// With the texts of the options that were chosen, or something else the person wrote.
	/// A host is not answered here: who opens it is in the session.
	pub fn answer(&mut self, answers: &[String]) -> Answered {
		match &mut self.what {
			What::Permission(permission) => permission.answer(answers),
			What::Form(form) => form.answer(answers),
			What::Host(_) => Answered::default(),
		}
	}

	/// What to send when nobody will answer.
	pub fn nobody(&self) -> Value {
		match &self.what {
			What::Permission(_) | What::Host(_) => cancelled(),
			What::Form(_) => json!({ "action": "cancel" }),
		}
	}

	pub fn is_plan(&self) -> bool {
		matches!(&self.what, What::Permission(permission) if permission.plan.is_some())
	}

	/// Leaves out the answers that hold for the next times: each of those is judged too.
	pub fn only_once(&mut self) {
		if let What::Permission(permission) = &mut self.what {
			permission
				.options
				.retain(|(_, choice)| matches!(choice, Choice::Yes | Choice::No));
		}
	}

	pub fn is_permission(&self) -> bool {
		matches!(&self.what, What::Permission(_) | What::Host(_))
	}
}

impl Permission {
	/// The answer that somebody else gives for the person, when the agent offers it.
	pub fn reply(&self, yes: bool) -> Option<Value> {
		let wanted = if yes { Choice::Yes } else { Choice::No };
		let (option, _) = self.options.iter().find(|(_, choice)| *choice == wanted)?;
		Some(json!({ "outcome": { "outcome": "selected", "optionId": option.option_id } }))
	}

	fn answer(&self, answers: &[String]) -> Answered {
		let chosen = answers.first().and_then(|answer| {
			self.options
				.iter()
				.find(|(option, _)| option.name == *answer)
		});
		// What is not one of the options is a no with its reason.
		let say = (chosen.is_none() && !answers.is_empty()).then(|| answers.join("\n"));
		let chosen = chosen.or_else(|| {
			self.options
				.iter()
				.find(|(_, choice)| *choice == Choice::No)
		});
		let Some((option, choice)) = chosen else {
			let reply = Some(cancelled());
			return Answered {
				reply,
				say,
				yes: false,
			};
		};
		let reply = json!({ "outcome": { "outcome": "selected", "optionId": option.option_id } });
		let yes = matches!(choice, Choice::Yes | Choice::YesAlways);
		Answered {
			reply: Some(reply),
			say,
			yes,
		}
	}
}

fn choice(option: &PermissionOption) -> Option<Choice> {
	match option.kind {
		PermissionOptionKind::AllowOnce => Some(Choice::Yes),
		PermissionOptionKind::AllowAlways => Some(Choice::YesAlways),
		PermissionOptionKind::RejectOnce => Some(Choice::No),
		PermissionOptionKind::RejectAlways => Some(Choice::NoNever),
		_ => None,
	}
}

/// One of each: agents offer several ways of the same, which to the person is one question more.
fn options(all: Vec<PermissionOption>) -> Vec<(PermissionOption, Choice)> {
	let mut options: Vec<(PermissionOption, Choice)> = Vec::new();
	for option in all {
		if let Some(choice) = choice(&option)
			&& !options.iter().any(|(_, other)| *other == choice)
		{
			options.push((option, choice));
		}
	}
	options
}

/// Claude offers each of its modes to work on the plan. Which one it is, is already decided.
fn plan_options(all: Vec<PermissionOption>, free: bool) -> Vec<(PermissionOption, Choice)> {
	let wanted: &[&str] = if free {
		&[
			"exit-plan-bypass",
			"exit-plan-auto",
			"exit-plan-accept-edits",
		]
	} else {
		&["exit-plan-default"]
	};
	let of = |choices: &[Choice]| {
		all.iter()
			.find(|option| choice(option).is_some_and(|choice| choices.contains(&choice)))
	};
	let yes = wanted
		.iter()
		.find_map(|id| all.iter().find(|option| *option.option_id.0 == **id))
		.or_else(|| of(&[Choice::Yes]))
		.or_else(|| of(&[Choice::YesAlways]));
	let no = of(&[Choice::No, Choice::NoNever]);
	let yes = yes.map(|option| (option.clone(), Choice::Yes));
	yes.into_iter()
		.chain(no.map(|option| (option.clone(), Choice::No)))
		.collect()
}

impl Form {
	fn answer(&mut self, answers: &[String]) -> Answered {
		if self.confirm.is_some() {
			let yes = answers.first().is_some_and(|answer| answer == "Yes");
			let say = answers
				.first()
				.filter(|answer| !yes && *answer != "No")
				.cloned();
			let reply = if yes {
				json!({ "action": "accept", "content": {} })
			} else {
				json!({ "action": "decline" })
			};
			return Answered {
				reply: Some(reply),
				say,
				yes,
			};
		}
		let mut say = None;
		if let Some(field) = self.fields.pop_front() {
			say = field.fill(answers, &mut self.content);
		}
		if say.is_none() && !self.fields.is_empty() {
			return Answered::default();
		}
		let yes = say.is_none() && !self.content.is_empty();
		let reply = if yes {
			json!({ "action": "accept", "content": self.content })
		} else {
			json!({ "action": "decline" })
		};
		Answered {
			reply: Some(reply),
			say,
			yes,
		}
	}
}

impl Field {
	fn read(key: &str, field: &Value, own: Option<String>, message: &str, alone: bool) -> Self {
		let word = |from: &Value, key: &str| from[key].as_str().unwrap_or_default().to_owned();
		let several = field["type"] == "array";
		let from = if several { &field["items"] } else { field };
		let mut options: Vec<_> = ["oneOf", "anyOf"]
			.iter()
			.find_map(|key| from[*key].as_array())
			.into_iter()
			.flatten()
			.map(|option| {
				let value = option["const"].clone();
				let label = match option["title"].as_str() {
					Some(title) => title.to_owned(),
					None => plain(&value),
				};
				FieldOption {
					value,
					label,
					detail: word(option, "description"),
				}
			})
			.collect();
		let bare = from["enum"].as_array().into_iter().flatten();
		options.extend(bare.map(|value| FieldOption {
			value: value.clone(),
			label: plain(value),
			detail: String::new(),
		}));
		if field["type"] == "boolean" {
			options.extend(
				[("Yes", true), ("No", false)].map(|(label, value)| FieldOption {
					value: value.into(),
					label: label.into(),
					detail: String::new(),
				}),
			);
		}
		// Codex adds an option that only says that the answer is in the other field.
		let other = own.as_ref().and_then(|_| {
			let at = options
				.iter()
				.position(|option| option.label == "None of the above")?;
			Some(options.remove(at).value)
		});
		let (title, description) = (word(field, "title"), word(field, "description"));
		let text = match () {
			() if field["_meta"]["codex"].is_object() && !title.is_empty() => title,
			() if alone && !message.is_empty() => message.to_owned(),
			() if !description.is_empty() => description,
			() if !title.is_empty() => title,
			() => key.to_owned(),
		};
		let number = field["type"] == "number" || field["type"] == "integer";
		Self {
			key: key.into(),
			text,
			options,
			several,
			own,
			other,
			number,
		}
	}

	/// Gives back what has no place in the form.
	fn fill(self, answers: &[String], content: &mut Map<String, Value>) -> Option<String> {
		let (mut chosen, mut own) = (Vec::new(), Vec::new());
		for answer in answers.iter().filter(|answer| !answer.trim().is_empty()) {
			match self.options.iter().find(|option| option.label == *answer) {
				Some(option) => chosen.push(option.value.clone()),
				None => own.push(answer.trim()),
			}
		}
		let own = own.join("\n");
		if self.several {
			if !chosen.is_empty() {
				content.insert(self.key, chosen.into());
			}
		} else if let Some(chosen) = chosen.into_iter().next() {
			content.insert(self.key, chosen);
		} else if !own.is_empty() && self.options.is_empty() {
			let number = serde_json::from_str(&own).ok().filter(Value::is_number);
			if self.number && number.is_none() {
				return Some(own);
			}
			let value = number.filter(|_| self.number).unwrap_or_else(|| own.into());
			content.insert(self.key, value);
			return None;
		} else if let Some(other) = self.other.filter(|_| !own.is_empty()) {
			content.insert(self.key, other);
		}
		match self.own {
			_ if own.is_empty() => None,
			Some(place) => {
				content.insert(place, own.into());
				None
			}
			None => Some(own),
		}
	}
}

fn plain(value: &Value) -> String {
	value
		.as_str()
		.map_or_else(|| value.to_string(), str::to_owned)
}

#[cfg(test)]
mod tests {
	use super::*;

	fn claude(questions: Value) -> Asked {
		let params = json!({
			"mode": "form",
			"message": "Which one?",
			"requestedSchema": { "type": "object", "properties": questions },
		});
		Asked::form(json!(7), &params).unwrap()
	}

	fn answer(asked: &mut Asked, answers: &[&str]) -> Answered {
		asked.answer(
			&answers
				.iter()
				.map(|it| (*it).to_owned())
				.collect::<Vec<_>>(),
		)
	}

	#[test]
	fn a_question_is_answered_with_an_option_or_with_own_words() {
		let question = || {
			claude(json!({
				"question_0": { "type": "string", "title": "Store", "oneOf": [
					{ "const": "SQLite", "title": "SQLite", "description": "One file" },
					{ "const": "Postgres", "title": "Postgres" },
				]},
				"question_0_custom": { "type": "string", "title": "Other" },
			}))
		};
		let shown = question().shown();
		assert_eq!(shown.text, "Which one?");
		assert_eq!(shown.options, ["SQLite", "Postgres"]);
		assert_eq!(shown.details, ["One file", ""]);

		let chosen = answer(&mut question(), &["SQLite"]);
		let expected = json!({ "action": "accept", "content": { "question_0": "SQLite" } });
		assert_eq!(chosen.reply, Some(expected));
		let own = answer(&mut question(), &["neither, a file"]);
		let expected =
			json!({ "action": "accept", "content": { "question_0_custom": "neither, a file" } });
		assert_eq!(own.reply, Some(expected));
		assert_eq!(
			answer(&mut question(), &[]).reply,
			Some(json!({ "action": "decline" }))
		);
	}

	#[test]
	fn a_form_with_several_questions_is_made_one_by_one() {
		let mut asked = claude(json!({
			"question_0": { "type": "string", "description": "First?", "oneOf": [{ "const": "a", "title": "A" }] },
			"question_0_custom": { "type": "string" },
			"question_1": { "type": "array", "description": "Second?", "items": { "anyOf": [
				{ "const": "x", "title": "X" }, { "const": "y", "title": "Y" },
			]}},
			"question_1_custom": { "type": "string" },
		}));
		assert_eq!(asked.shown().text, "First?");
		assert!(answer(&mut asked, &["A"]).reply.is_none());
		let shown = asked.shown();
		assert_eq!((shown.text.as_str(), shown.several), ("Second?", true));
		let content =
			json!({ "question_0": "a", "question_1": ["y", "x"], "question_1_custom": "z" });
		let reply = json!({ "action": "accept", "content": content });
		assert_eq!(answer(&mut asked, &["Y", "X", "z"]).reply, Some(reply));
	}

	#[test]
	fn the_words_of_codex_go_to_its_note() {
		let codex = json!({ "codex": { "isOther": true } });
		let params = json!({
			"mode": "form",
			"message": "Codex needs your input to continue.",
			"requestedSchema": { "properties": {
				"db": { "type": "string", "title": "Which database?", "description": "Store", "_meta": codex,
					"oneOf": [{ "const": "SQLite", "title": "SQLite" }, { "const": "None of the above", "title": "None of the above" }] },
				"db_note": { "type": "string", "_meta": { "codex": { "questionId": "db", "role": "user_note" } } },
			}},
			"_meta": { "codex": { "delivery": "async" } },
		});
		let mut asked = Asked::form(json!("a"), &params).unwrap();
		assert!(!asked.stops);
		let shown = asked.shown();
		assert_eq!(
			(shown.text.as_str(), shown.options),
			("Which database?", vec!["SQLite".to_owned()])
		);
		let content = json!({ "db": "None of the above", "db_note": "a file" });
		let reply = json!({ "action": "accept", "content": content });
		assert_eq!(answer(&mut asked, &["a file"]).reply, Some(reply));
	}

	#[test]
	fn what_does_not_fit_in_a_form_is_said_apart() {
		let mut asked = claude(json!({ "color": { "type": "string", "enum": ["red", "blue"] } }));
		let answered = answer(&mut asked, &["green"]);
		assert_eq!(answered.reply, Some(json!({ "action": "decline" })));
		assert_eq!(answered.say.as_deref(), Some("green"));
		let mut asked = claude(json!({ "port": { "type": "integer" } }));
		let reply = json!({ "action": "accept", "content": { "port": 8080 } });
		assert_eq!(answer(&mut asked, &["8080"]).reply, Some(reply));
	}

	#[test]
	fn a_plan_is_a_yes_or_a_no_in_the_mode_that_was_decided() {
		let option = |id: &str, kind: &str| json!({ "optionId": id, "name": id, "kind": kind });
		let params = json!({
			"sessionId": "s",
			"toolCall": { "toolCallId": "p", "kind": "switch_mode", "title": "Ready to code?", "rawInput": { "plan": "# Plan" } },
			"options": [
				option("exit-plan-auto", "allow_always"),
				option("exit-plan-bypass", "allow_always"),
				option("exit-plan-default", "allow_once"),
				option("reject", "reject_once"),
			],
		});
		let asked = |free| Asked::permission(json!(1), params.clone(), free).unwrap();
		assert_eq!(asked(true).shown().options, ["exit-plan-bypass", "reject"]);
		assert_eq!(
			asked(false).shown().options,
			["exit-plan-default", "reject"]
		);
		let no = answer(&mut asked(false), &["smaller, please"]);
		let reply = json!({ "outcome": { "outcome": "selected", "optionId": "reject" } });
		assert_eq!(no.reply, Some(reply));
		assert_eq!(
			(no.say.as_deref(), no.yes),
			(Some("smaller, please"), false)
		);
	}
}
