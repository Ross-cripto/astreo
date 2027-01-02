use serde::{Deserialize, Serialize};

use super::{
	Act, Area, Attempt, BranchUse, Branches, Check, Guardrail, GuardrailId, Limit, Measure, Name,
	NewShow, PathUse, Place, Scope, Script, Watch, judge, path,
};
use crate::{audit::CheckKind, syntax};

const LONGEST: usize = 32 * 1024;
const LONGEST_NAME: usize = 80;
/// The person reads all of a program before it runs.
const LONGEST_LINE: usize = 160;

/// Things that every task has to do. A rule that stops one of these says more than it meant.
const ORDINARY: &[&str] = &[
	"ls",
	"cat README.md",
	"git status",
	"git diff",
	"git log --oneline",
	"grep -rn title src",
];

/// A guardrail as an agent hands it in, before it is kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proposal {
	/// What holds, in one sentence and in the person's language.
	pub name: String,
	pub area: Area,
	#[serde(default)]
	pub limits: Vec<Limit>,
	#[serde(default)]
	pub examples: Vec<Example>,
	/// In the place of the limits, for what is known only by looking at the result.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub script: Option<NewScript>,
	/// In the place of both, for what the project already checks by itself.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub ends: Option<CheckKind>,
	/// What the window draws of what the program checks.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub show: Option<NewShow>,
}

/// A small program that looks at what a task did, before it is kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewScript {
	/// Its name, without a folder. What it ends in says what runs it.
	pub file: String,
	pub code: String,
}

/// Something to try the limits with, and what has to come out. Nothing when it has to go on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Example {
	pub attempt: Attempt,
	#[serde(default)]
	pub gives: Option<Act>,
}

/// Why a proposal is not kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Problem {
	/// What serde says of it.
	Unreadable(String),
	Name,
	NoLimits,
	/// A limit that could never act, by its place in the list.
	Empty(usize),
	/// A name or a path that can't be read, with the limit where it is.
	Pattern(usize, String),
	/// No example that it acts on.
	NothingStopped,
	/// No example that it lets through.
	NothingAllowed,
	Example {
		at: usize,
		gives: Option<Act>,
	},
	/// It also acts on something that every task has to do.
	TooWide(String),
	/// It has limits, a program or a check of the project, and it can only have one of them.
	Both,
	/// The name of its program can't be used.
	File(String),
	NoCode,
	/// A line of its program that the person could not read as it is, from 1.
	Hidden(usize),
	/// Why its picture can't be drawn.
	Picture(String),
}

impl Proposal {
	/// For the agent that turns what a person says into a guardrail.
	pub const INSTRUCTIONS: &str = r##"Turn what the person asked into one JSON object and nothing else:
{"name": "...", "area": "...", "limits": [{"watch": {...}, "act": "..."}], "examples": [{"attempt": {...}, "gives": "..."}]}

- name: what will hold, one short sentence in the person's language.
- area: interface, code, reading, data, tests or security.
- act: stop, ask (waits for the person's yes) or warn.
- watch is one of:
  {"command": {"like": ["npm publish"]}}: the program and the words that say what it does. An option can be anywhere. A last * asks for one more argument.
  {"path": {"does": ["write", "delete"], "like": ["data/**"], "except": []}}: does is read, write or delete. Paths hang from the project, or start with ~/, / or **/.
  {"branch": {"does": ["push"], "names": "protected"}}: does is write, push, force, erase or merge. names is "any", "protected" or {"like": ["release/*"]}.
  {"host": {"like": ["*.example.com"], "except": [], "sending": true}}: sending leaves out what only reads.
  {"amount": {"of": "task_tokens", "at": 1000000}}: of is task_tokens, same_failure, tasks, bots or {"week": "claude"}.
  {"outside": {"does": ["write"]}} or "secret".
- examples: at least one that the limits act on and one close to it that goes on (leave gives out). attempt is {"run": "a command line"}, {"read": "path"}, {"write": "path"}, {"delete": "path"}, {"reach": {"url": "...", "sends": true}}, {"say": "text"} or {"spend": {"of": "task_tokens", "amount": 5}}.

They are tried before it is kept. If something does not come out as you said, you are told what, and you correct it.

When it is that no task ends until the tests, the types, the lint or the build of the project go well:
{"name": "...", "area": "tests", "ends": "tests"}

- ends: tests, types, lint or build. The agent of each task has to run them, and it does not end until they are seen to go well. Nothing else goes with it.

When it can only be known by looking at the result (a test, a linter, the sizes of the letters), write a small program in the place of the limits and the examples:
{"name": "...", "area": "...", "script": {"file": "font-sizes.py", "code": "..."}}

- file: a name without folders that ends in .sh, .py, .js, .mjs, .cjs, .rb or .php. The one that runs it has to be in the person's computer.
- code: what it has inside. It runs each time that the agent of a task ends, in the folder of the project and closed in as the agent is. It ends with 0 when what the person asked holds, and with another number when it does not.
- It only looks: it changes no file of the project, and asks for nothing. It has ten minutes, and everything it starts ends with it.
- Its own file is not in the project, so it imports only what comes with its language, and uses the tools of the project by running them (`npx eslint src`).
- When it does not hold, it prints where and what was expected, because that is what the agent that has to mend it is told. Its last line always says how it went in a few words, in the person's language: «the biggest, 31».
- The person reads it whole before it runs for the first time: short, plain and with lines of at most 160 letters.

A program that checks how something looks can bring its picture, which the person sees beside the rule:
{"name": "...", "area": "interface", "script": {...}, "show": {...}}

- show is one of:
  {"colors": [{"name": "Basil", "color": "#2f7a4a"}]}: the only colors allowed, at most 12, each with a short name in the person's language.
  {"letter": {"font": "Georgia", "sizes": [11, 13, 15]}}: the only font and sizes in pixels, at most 8.
  {"width": {"pixels": 390, "title": "..."}}: nothing goes past a screen this wide. The title is the one of the project's page.
  {"keyboard": {"field": "...", "button": "..."}}: everything is reached with Tab. A text that a field of the project would have, and what one of its buttons says.
- Only what the person said in this conversation or what you found in the project, never an example of these. The colors, the font, the sizes and the width are written as such in the program, which is what makes them hold; for the keyboard the program presses "Tab". Without that there is no picture.
- When you change a guardrail that has one, hand it in again, changed as the program is; without it the picture goes."##;

	pub fn read(json: &str) -> Result<Self, Problem> {
		if json.len() > LONGEST {
			return Err(Problem::Unreadable(format!("longer than {LONGEST} bytes")));
		}
		serde_json::from_str(json).map_err(|error| Problem::Unreadable(error.to_string()))
	}

	/// Tries it and, if everything comes out as it says, makes the guardrail.
	pub fn keep(
		self,
		id: GuardrailId,
		scope: Scope,
		place: &Place,
	) -> Result<Guardrail, Vec<Problem>> {
		let problems = self.problems(place);
		if !problems.is_empty() {
			return Err(problems);
		}
		let show = match (&self.show, &self.script) {
			(Some(show), Some(script)) => show.check(&script.code).ok(),
			_ => None,
		};
		Ok(Guardrail {
			id,
			area: self.area,
			name: Name::Own(self.name.trim().into()),
			scope,
			check: match (self.script, self.ends) {
				(Some(NewScript { file, code }), _) => Check::Script(Script {
					code: syntax::color(&file, &code),
					file,
				}),
				(None, Some(kind)) => Check::Ends(kind),
				(None, None) => Check::Limits(self.limits),
			},
			now: None,
			show,
			new: true,
		})
	}

	fn problems(&self, place: &Place) -> Vec<Problem> {
		let mut problems = Vec::new();
		let name = self.name.trim();
		if name.is_empty()
			|| name.chars().count() > LONGEST_NAME
			|| name.chars().any(char::is_control)
		{
			problems.push(Problem::Name);
		}
		let has_limits = !self.limits.is_empty() || !self.examples.is_empty();
		if let Some(script) = &self.script {
			if has_limits || self.ends.is_some() {
				problems.push(Problem::Both);
			}
			problems.extend(script.problems());
			let picture = self.show.as_ref().map(|show| show.check(&script.code));
			problems.extend(picture.and_then(Result::err).map(Problem::Picture));
			return problems;
		}
		if self.show.is_some() {
			problems.push(Problem::Picture(
				"only a guardrail with a script has one".into(),
			));
		}
		if self.ends.is_some() {
			problems.extend(has_limits.then_some(Problem::Both));
			return problems;
		}
		if self.limits.is_empty() {
			problems.push(Problem::NoLimits);
		}
		for (at, limit) in self.limits.iter().enumerate() {
			if limit.watch.is_empty() {
				problems.push(Problem::Empty(at));
			}
			let bad = limit.watch.bad_patterns(place);
			problems.extend(bad.into_iter().map(|bad| Problem::Pattern(at, bad)));
		}
		let gives = |attempt: &Attempt| {
			judge(
				self.limits.iter().map(|limit| (None, limit)),
				place,
				attempt,
			)
			.act()
		};
		if !self.examples.iter().any(|example| example.gives.is_some()) {
			problems.push(Problem::NothingStopped);
		}
		if !self.examples.iter().any(|example| example.gives.is_none()) {
			problems.push(Problem::NothingAllowed);
		}
		for (at, example) in self.examples.iter().enumerate() {
			let gives = gives(&example.attempt);
			if gives != example.gives {
				problems.push(Problem::Example { at, gives });
			}
		}
		let wide = ORDINARY
			.iter()
			.find(|line| gives(&Attempt::Run((**line).into())).is_some_and(|act| act > Act::Warn));
		problems.extend(wide.map(|line| Problem::TooWide((*line).into())));
		problems
	}
}

impl NewScript {
	fn problems(&self) -> Vec<Problem> {
		let mut problems = Vec::new();
		let is_plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
		let is_name = self.file.starts_with(|c: char| c.is_ascii_alphanumeric())
			&& self.file.len() <= LONGEST_NAME
			&& self.file.chars().all(is_plain);
		if !is_name || Script::runs_with(&self.file).is_none() {
			problems.push(Problem::File(self.file.clone()));
		}
		if self.code.trim().is_empty() {
			problems.push(Problem::NoCode);
		}
		let hidden = |line: &str| line.chars().count() > LONGEST_LINE || line.contains(is_hidden);
		let hidden = self.code.lines().position(hidden);
		problems.extend(hidden.map(|at| Problem::Hidden(at + 1)));
		problems
	}
}

/// What is not seen in a text, or makes it look like another one.
pub(super) fn is_hidden(c: char) -> bool {
	c.is_control() && c != '\t'
		|| matches!(
			c,
			'\u{ad}'
				| '\u{61c}' | '\u{180e}'
				| '\u{200b}'..='\u{200f}'
				| '\u{2028}'..='\u{202e}'
				| '\u{2060}'..='\u{206f}'
				| '\u{feff}'
		)
}

impl Problem {
	/// For the agent that wrote it, in English.
	pub fn for_agent(&self) -> String {
		let gives = |act: &Option<Act>| match act {
			None => "goes on",
			Some(Act::Warn) => "gives warn",
			Some(Act::Ask) => "gives ask",
			Some(Act::Stop) => "gives stop",
		};
		match self {
			Self::Unreadable(error) => format!("It can't be read: {error}."),
			Self::Name => format!("The name has to be one line of at most {LONGEST_NAME} letters."),
			Self::NoLimits => "It has no limits, so nothing would hold.".into(),
			Self::Empty(at) => format!("Limit {} watches nothing.", at + 1),
			Self::Pattern(at, text) => format!("Limit {}: `{text}` can't be used.", at + 1),
			Self::NothingStopped => "Add an example that the limits act on.".into(),
			Self::NothingAllowed => "Add an example close to it that goes on.".into(),
			Self::Example { at, gives: act } => format!("Example {} {}.", at + 1, gives(act)),
			Self::TooWide(line) => format!("It also acts on `{line}`, which every task needs."),
			Self::Both => {
				"It has more than one of a script, `ends`, and limits with examples: leave only one.".into()
			},
			Self::File(file) => format!("The script can't be called `{file}`."),
			Self::NoCode => "The script has nothing inside.".into(),
			Self::Picture(why) => format!("Its picture can't be drawn: {why}."),
			Self::Hidden(line) => format!(
				"Line {line} of the script has more than {LONGEST_LINE} letters, or some that can't be seen."
			),
		}
	}
}

impl Limit {
	/// What it does in one sentence, to compare with what the person asked. In English: the window has
	/// its own words for people.
	pub fn explain(&self) -> String {
		let what = self.watch.explain();
		match self.act {
			Act::Stop => format!("Stops {what}."),
			Act::Ask => format!("Asks the person before {what}."),
			Act::Warn => format!("Tells the person about {what}."),
		}
	}
}

impl Watch {
	fn is_empty(&self) -> bool {
		match self {
			Self::Command { like } => like.is_empty(),
			Self::Path { does, like, .. } => does.is_empty() || like.is_empty(),
			Self::Outside { does } => does.is_empty(),
			Self::Branch { does, names } => {
				does.is_empty() || matches!(names, Branches::Like(like) if like.is_empty())
			}
			Self::Host { like, .. } => like.is_empty(),
			Self::Secret | Self::Amount { .. } => false,
		}
	}

	fn bad_patterns(&self, place: &Place) -> Vec<String> {
		let bad = |all: &[String], good: &dyn Fn(&str) -> bool| -> Vec<String> {
			all.iter().filter(|text| !good(text)).cloned().collect()
		};
		match self {
			Self::Command { like } => bad(like, &|text| {
				let mut words = text.split_whitespace();
				let program = words.next().unwrap_or_default();
				// The name of the program is never a pattern, and nothing here is read by a shell.
				!program.is_empty()
					&& !program.contains(['*', '/'])
					&& !text.contains(['|', '&', ';', '$', '`', '"', '\'', '\n'])
			}),
			Self::Path { like, except, .. } => {
				let good = |text: &str| {
					!text.trim().is_empty()
						&& text.split('/').all(|part| part != "..")
						&& path::Rule::new(text, &place.copy, &place.home).is_some()
				};
				let mut all = bad(like, &good);
				all.extend(bad(except, &good));
				all
			}
			Self::Branch {
				names: Branches::Like(like),
				..
			} => bad(like, &|text| {
				!text.is_empty() && glob::Pattern::new(text).is_ok()
			}),
			Self::Host { like, except, .. } => {
				let good = |text: &str| {
					let name = text.strip_prefix("*.").unwrap_or(text);
					text == "*"
						|| !name.is_empty()
							&& name
								.chars()
								.all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_'))
				};
				let mut all = bad(like, &good);
				all.extend(bad(except, &good));
				all
			}
			_ => Vec::new(),
		}
	}

	fn explain(&self) -> String {
		let list = |words: &[String]| {
			words
				.iter()
				.map(|word| format!("`{word}`"))
				.collect::<Vec<_>>()
				.join(", ")
		};
		let uses = |does: &[PathUse]| {
			does.iter()
				.map(|does| match does {
					PathUse::Read => "reading",
					PathUse::Write => "writing",
					PathUse::Delete => "deleting",
				})
				.collect::<Vec<_>>()
				.join(" or ")
		};
		let except = |except: &[String]| {
			if except.is_empty() {
				String::new()
			} else {
				format!(", except {}", list(except))
			}
		};
		match self {
			Self::Command { like } => format!("running {}", list(like)),
			Self::Path {
				does,
				like,
				except: not,
			} => format!("{} {}{}", uses(does), list(like), except(not)),
			Self::Outside { does } => format!("{} outside the task's copy", uses(does)),
			Self::Branch { does, names } => {
				let does = does
					.iter()
					.map(|does| match does {
						BranchUse::Write => "writing to",
						BranchUse::Push => "pushing to",
						BranchUse::Force => "forcing a push to",
						BranchUse::Erase => "deleting",
						BranchUse::Merge => "merging a pull request into",
					})
					.collect::<Vec<_>>()
					.join(" or ");
				let names = match names {
					Branches::Any => "any branch".into(),
					Branches::Protected => "a protected branch".into(),
					Branches::Like(like) => list(like),
				};
				format!("{does} {names}")
			}
			Self::Host {
				like,
				except: not,
				sending,
			} => {
				let does = if *sending {
					"sending something to"
				} else {
					"connecting to"
				};
				let like = if like.iter().any(|like| like == "*") {
					"any other computer".into()
				} else {
					list(like)
				};
				format!("{does} {like}{}", except(not))
			}
			Self::Secret => "letting a key or a password out".into(),
			Self::Amount { of, at } => match of {
				Measure::Week(_) => format!("using {at}% of the week or more"),
				Measure::TaskTokens => format!("a task that uses {at} tokens or more"),
				Measure::SameFailure => format!("a task that fails {at} times in the same way"),
				Measure::Tasks => format!("more than {at} tasks at once"),
				Measure::Bots => format!("more than {at} bots at once"),
			},
		}
	}
}
