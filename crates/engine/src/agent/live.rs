use std::{
	path::PathBuf,
	sync::Arc,
	time::{Duration, SystemTime},
};

use serde::{Deserialize, Serialize};

use super::{Attachment, Hosts, Judge, Quota, Trouble};
use crate::{
	Agent, Called, Conversation, Duty, Effort, QuestionId, Written, limits::Hit, reach::Source,
	tools::Door,
};

/// A session as it is now. It is told whole each time something changes.
#[derive(Clone, Debug, PartialEq)]
pub struct Live {
	pub conversation: Arc<Conversation>,
	pub now: Now,
	/// When it last came to rest. A short turn can begin and end between two pictures, and this is
	/// what tells it.
	pub rested: Option<SystemTime>,
	/// How to draw the open question of the conversation, while the agent waits for its answer. A
	/// question can also be left open from another day: then there is none, and it can be answered.
	pub ask: Option<Ask>,
	/// What to keep to come back to this session another day. There is none until something is said.
	pub session: Option<Arc<str>>,
	pub mode: Mode,
	/// What it is doing it all for, as it was last told.
	pub duty: Duty,
	/// The id of the one in use. Its name is in the conversation.
	pub model: Option<Arc<str>>,
	pub models: Arc<[Model]>,
	/// What the person said and the agent has not received, in the order it goes.
	pub unsent: Vec<Unsent>,
	pub spent: Spent,
	/// The last its agent said of the account, if it has said anything.
	pub quota: Option<Quota>,
	/// What has failed more times in the same way since the person last said something.
	pub failing: Option<Failing>,
	/// The commands that came to their end since the last picture.
	pub ran: Vec<Ran>,
	/// The results and the pages of the task that it looked at since the last picture, with when.
	pub opened: Vec<(SystemTime, String)>,
	/// When its last turn started.
	pub began: Option<SystemTime>,
	/// A turn has not got to its end: one that was cut goes on with
	/// [`Session::go_on`](super::Session::go_on).
	pub unfinished: bool,
}

/// A command that the agent ran, from its beginning to its end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ran {
	pub line: String,
	pub started: SystemTime,
	pub ended: SystemTime,
	/// Nothing if it was cut before its end.
	pub exit: Option<i32>,
	/// Its end, when it wrote a lot.
	pub output: String,
}

/// Something that fails again and again in the same way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failing {
	/// The command, or what the tool was going to touch.
	pub what: String,
	pub times: u32,
}

/// What a session has spent since it was opened.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Spent {
	/// All that went in and out of the model, also what it had already read.
	pub tokens: u64,
	/// Without the time it waited for the person.
	pub worked: Duration,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Now {
	/// The program is starting. It ends by itself, well or not.
	Starting,
	/// It waits for the person. `trouble` says why the last turn did not end well.
	Idle { trouble: Option<Trouble> },
	Working {
		doing: Doing,
		/// The step of its plan it is in, in its own words.
		step: Option<String>,
	},
	/// It cannot go on without the answer to [`Live::ask`].
	Asking,
	/// The person stopped it and it has not finished stopping.
	Stopping,
	/// There is no program running. Saying something starts it again, where it was.
	Gone { trouble: Option<Trouble> },
}

/// What it is doing in this moment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Doing {
	/// `about` is the last thing it thought, in its own words. It can be empty.
	Thinking {
		about: String,
	},
	/// The answer, which can be read while it grows.
	Writing,
	Editing {
		path: String,
	},
	Running {
		line: String,
	},
	/// Reading or searching.
	Looking {
		at: String,
	},
	/// Something in the web.
	Browsing {
		what: String,
	},
	/// Any other tool, with the title the agent gives it.
	Using {
		what: String,
	},
	/// Making room in what it can keep in mind.
	Compacting,
}

/// What a question of the conversation does not say by itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ask {
	pub question: QuestionId,
	pub kind: AskKind,
	/// What each option means, in the agent's words. Empty when it says nothing of any.
	pub details: Vec<String>,
	/// More than one option can be chosen.
	pub several: bool,
	/// The limit of the person that asks for it.
	pub limit: Option<Hit>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AskKind {
	Question,
	/// It wants to do something and cannot without a yes. There is a choice for each option.
	Permission {
		wants: Doing,
		choices: Vec<Choice>,
	},
	/// It made a plan, which is the message before the question, and waits for a yes to start.
	Plan {
		choices: Vec<Choice>,
	},
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Choice {
	Yes,
	/// Without asking again for the same.
	YesAlways,
	No,
	NoNever,
}

/// How much it does without asking.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
	/// Everything: what it cannot do is what the box does not let it. Without a box it is
	/// [`Mode::Careful`].
	#[default]
	Free,
	/// It asks before what can do harm.
	Careful,
	/// It looks and thinks, changes nothing and ends with a plan.
	Plan,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Model {
	pub id: Arc<str>,
	pub name: String,
	pub description: String,
}

/// What a session starts with.
#[derive(Clone, Debug)]
pub struct Start {
	pub agent: Agent,
	/// Where it works.
	pub folder: PathBuf,
	/// Whether the command closes the agent in. Only then it works without asking.
	pub boxed: bool,
	pub mode: Mode,
	/// With it, whatever the mode, nothing is done before it says so.
	pub judge: Option<Judge>,
	/// What it is told once, besides what its maker tells it.
	pub instructions: Option<String>,
	/// The tools of Astreo that it has besides its own. The judge is not asked about them.
	pub tools: Option<Door>,
	/// Who opens more hosts for it. Without one it can't ask for any.
	pub hosts: Option<Arc<dyn Hosts>>,
	/// Of the tools of its maker it only has the one to search in the web, and it is told nothing but
	/// the instructions.
	pub bare: bool,
	/// It works on code of people that nobody knows: it has no shell, and what the project says to the
	/// agents that open it does nothing by itself.
	pub strange: bool,
	pub duty: Duty,
	/// The id of a model, or the one the person uses outside Astreo.
	pub model: Option<Arc<str>>,
	/// How much it thinks, if it is not for the agent to say.
	pub effort: Option<Effort>,
	/// [`Live::session`] of the last time, to go on with it.
	pub session: Option<Arc<str>>,
	/// What was said the last time.
	pub conversation: Arc<Conversation>,
	/// What the person answered since then to questions of the conversation.
	pub answered: Vec<(QuestionId, String)>,
	/// What the person said since then, which is not in the conversation. It gets it first.
	pub said: Vec<Told>,
	/// [`Live::unfinished`] of the last time: it goes on with that first.
	pub unfinished: bool,
}

/// Something the person said, as what it takes to say it again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unsent {
	Said(Written),
	/// To a question of the conversation, which already shows it.
	Answer(QuestionId, String),
}

/// What the person says to an agent.
#[derive(Clone, Debug, Default)]
pub struct Told {
	pub written: Written,
	/// Where what they brought into it is. It is read when it is said.
	pub source: Source,
	pub attachments: Vec<Attachment>,
	/// Who the agent speaks as from here on, when the person calls another one. Nothing when it is
	/// itself.
	pub voice: Option<Called>,
	/// What goes with it and is not of the person, who is not shown it.
	pub aside: Option<String>,
}

impl From<&str> for Told {
	fn from(text: &str) -> Self {
		Self {
			written: text.into(),
			..Self::default()
		}
	}
}
