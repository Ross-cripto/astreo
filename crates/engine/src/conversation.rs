use std::{borrow::Cow, collections::HashSet, path::PathBuf, sync::Arc};

use serde::{Deserialize, Serialize};

use crate::{BotShape, CodeText, Included, LineId, QuestionId, Written, limits::Area};

/// Everything said and done in a task, from the first message.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Conversation {
	pub entries: Vec<Arc<Entry>>,
	/// The name of the model, as people know it.
	pub model: String,
	pub context: Context,
	/// What there is to review, once the agent says it has finished.
	pub ready: Option<Ready>,
}

impl Conversation {
	/// The question nobody has answered yet.
	pub fn open_question(&self) -> Option<&Question> {
		self.entries.iter().rev().find_map(|entry| match &**entry {
			Entry::Question(question) if question.answer.is_none() => Some(question),
			_ => None,
		})
	}
}

/// How much the model can keep in mind and how much of it is used, in tokens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Context {
	pub used: u64,
	pub total: u64,
}

impl Context {
	pub fn share(self) -> f32 {
		if self.total == 0 {
			0.
		} else {
			self.used as f32 / self.total as f32
		}
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ready {
	pub files: usize,
	pub added: usize,
	pub removed: usize,
	/// What the audit says nobody checked.
	pub unchecked: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Entry {
	/// What the person wrote.
	Person {
		text: Written,
	},
	/// What the agent did between two messages.
	Work(Work),
	/// What the agent said.
	Agent {
		text: String,
	},
	/// Something the agent made that is easier to see than to read.
	Result {
		name: String,
		previews: Vec<Preview>,
		/// The file of each preview, from the folder of the project. Without previews, the one the
		/// name says.
		#[serde(default)]
		paths: Vec<String>,
	},
	Question(Question),
	/// What the person attached to the message that comes before.
	Files {
		paths: Vec<PathBuf>,
	},
	/// What a bot that was called into the task said.
	Called(Called),
	/// A guardrail that came out of what was said.
	Guardrail {
		area: Area,
		name: String,
		/// It was tried with something that it has to stop, and it did.
		tried: bool,
	},
	/// Something from here that may be remembered. What became of it is in
	/// [`Memory::fate`](crate::bots::Memory::fate).
	Remembered {
		line: LineId,
		text: String,
	},
}

impl Entry {
	/// What an agent said: the one of the task, or one that was called.
	pub fn said(&self) -> Option<Cow<'_, str>> {
		match self {
			Entry::Agent { text } => Some(text.into()),
			Entry::Called(called) => Some(called.text()),
			_ => None,
		}
	}

	/// The same, while it is being said.
	pub(crate) fn said_mut(&mut self) -> Option<&mut String> {
		match self {
			Entry::Agent { text } => Some(text),
			Entry::Called(called) => called.said.iter_mut().rev().find_map(|said| match said {
				Said::Text(text) => Some(text),
				_ => None,
			}),
			_ => None,
		}
	}
}

/// The last that was said in some entries by the one that writes. Those that were called look at what
/// it did, so what they said is only the last when it said nothing.
pub(crate) fn said_last<'a>(
	entries: impl DoubleEndedIterator<Item = &'a Arc<Entry>> + Clone,
) -> Option<Cow<'a, str>> {
	let is_said = |text: &Cow<'_, str>| !text.trim().is_empty();
	let own = entries
		.clone()
		.rev()
		.filter(|it| matches!(***it, Entry::Agent { .. }));
	let own = own.filter_map(|entry| entry.said()).find(is_said);
	own.or_else(|| entries.rev().filter_map(|entry| entry.said()).find(is_said))
}

/// How the bot looks is kept with what it said, because it may be gone when this is read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Called {
	pub name: String,
	/// It is one of the app, whose name is in the words of the window.
	#[serde(default)]
	pub included: Option<Included>,
	pub shape: BotShape,
	/// As 0xRRGGBB.
	pub color: u32,
	pub said: Vec<Said>,
}

impl Called {
	/// All that it said, without the pictures.
	pub fn text(&self) -> Cow<'_, str> {
		let mut texts = self.said.iter().filter_map(|said| match said {
			Said::Text(text) => Some(text.as_str()),
			_ => None,
		});
		let first = texts.next().unwrap_or_default();
		texts.fold(first.into(), |all, text| format!("{all}\n\n{text}").into())
	}
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Said {
	Text(String),
	Picture(Preview),
	/// It was called, and could not look.
	NotLooked(NotLooked),
}

/// Why an agent that was called said nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotLooked {
	/// The person is not signed in to the company of its model.
	SignedOut,
	/// Its account, or the task, has nothing left to spend.
	NothingLeft,
	/// It did not end in the time it has.
	TooLong,
	/// It did not start, or broke.
	Failed,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Work {
	/// In whole ones, so also zero for what took a moment.
	pub seconds: u64,
	/// It has gone on to something else.
	#[serde(default)]
	pub ended: bool,
	/// How many files it changed.
	pub files: usize,
	pub steps: Vec<Step>,
}

impl Work {
	/// The works of a turn as one. A file changed in two of them counts once.
	pub fn together<'a>(works: impl IntoIterator<Item = &'a Work>) -> Work {
		let mut all = Work::default();
		for work in works {
			all.seconds += work.seconds;
			all.steps.extend(work.steps.iter().cloned());
		}
		all.files = Self::changed(&all.steps);
		all
	}

	pub(crate) fn changed(steps: &[Step]) -> usize {
		let paths = steps.iter().filter_map(|step| match step {
			Step::Edit { path, .. } => Some(path),
			_ => None,
		});
		paths.collect::<HashSet<_>>().len()
	}
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
	Plan {
		steps: Vec<PlanStep>,
	},
	Edit {
		path: String,
		added: usize,
		removed: usize,
		seconds: f32,
	},
	Command {
		line: String,
		/// There is none while it runs, nor when nobody told how it ended.
		outcome: Option<Outcome>,
		seconds: f32,
	},
	Search {
		query: String,
		places: usize,
		files: usize,
		seconds: f32,
	},
	/// A command that runs tests, whose results are counted.
	Tests {
		line: String,
		passed: usize,
		failed: usize,
		seconds: f32,
	},
	/// A file it is writing now.
	Writing {
		path: String,
		added: usize,
		/// The last lines written, with their numbers.
		lines: Vec<(u32, CodeText)>,
	},
	/// A limit of the harness stopped it.
	Stopped {
		line: String,
	},
	/// Files it read and things it searched for, one after another.
	Look {
		files: Vec<String>,
		searches: Vec<String>,
		seconds: f32,
	},
	/// A page or a search in the web.
	Web {
		what: String,
		seconds: f32,
	},
	/// Any other tool, with the title the agent gives it.
	Other {
		title: String,
		outcome: Option<Outcome>,
		seconds: f32,
	},
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanStep {
	pub text: String,
	pub done: bool,
}

/// How a command ended, in two words. They can be empty when there is nothing to add to `good`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outcome {
	pub text: String,
	pub good: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Preview {
	Image(PathBuf),
	/// A page drawn with lines, each as wide as its share of 100.
	Page {
		photo: bool,
		lines: Vec<u8>,
	},
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Question {
	pub id: QuestionId,
	pub text: String,
	pub options: Vec<String>,
	/// What each option means. Empty, or as long as `options`.
	#[serde(default)]
	pub details: Vec<String>,
	/// The line of code it talks about.
	pub about: Option<CodeLine>,
	/// What it asks to open, when it is that. Then `text` and `options` are only for who has no words
	/// of their own for it.
	#[serde(default)]
	pub reaching: Option<Reaching>,
	/// Empty when it was left without an answer and nobody waits for one.
	pub answer: Option<String>,
}

/// Somewhere in the network that an agent wants to get into.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reaching {
	/// What opens with a yes, and nothing else.
	pub host: String,
	/// The words of the agent, which may have been fooled.
	pub why: String,
}

/// The options there are, as the question has them and as they are answered.
impl Reaching {
	pub const YES: &str = "Yes";
	/// In every task of the project.
	pub const ALWAYS: &str = "Yes, always";
	pub const NO: &str = "No";
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeLine {
	pub path: String,
	pub number: u32,
	pub code: CodeText,
}
