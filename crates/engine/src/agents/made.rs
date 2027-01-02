//! The agents that the bot of Astreo makes for the person by talking. A model writes what it proposes,
//! so it is held here: how long it is, who else is called like that and what it may do. The person sees
//! all of it, and nothing is kept before they say yes.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::{Face, Included, Manual, Source, Specialist, SpecialistId, Title, When, parse, read};
use crate::{Agent, Update, engine::State};

const MOST_NAME: usize = 24;
const MOST_LINE: usize = 80;
const MOST_INSTRUCTIONS: usize = 3000;

/// Who is called like this already, in the computer of anybody.
const KNOWN: [&str; 5] = ["Astreo", "Claude", "Claude Code", "Codex", "Cursor"];

/// An agent as it is proposed, which is all that a yes makes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NewAgent {
	/// The one it takes the place of, when the person wants one changed.
	pub changes: Option<SpecialistId>,
	pub name: String,
	/// What it does, in a few words.
	pub line: String,
	pub face: Face,
	/// What it is told.
	pub instructions: String,
	/// It changes files. Any other only looks.
	pub writes: bool,
	pub when: When,
}

/// What a model wrote of one.
pub(crate) struct Draft {
	pub changes: Option<SpecialistId>,
	pub name: String,
	pub line: String,
	pub face: Option<Face>,
	pub instructions: String,
	pub writes: bool,
	pub when: When,
}

/// Text of a model as the person can read all of it, or why it has to be written again.
fn held(what: &str, text: &str, most: usize) -> Result<String, String> {
	let letters = text.chars().count();
	if letters == 0 {
		return Err(format!("Write its `{what}`."));
	}
	if letters > most {
		return Err(format!(
			"Its `{what}` has {letters} letters, and it can have {most}. Write it shorter."
		));
	}
	Ok(text.to_owned())
}

/// Without the empty lines that would push something out of sight.
fn together(text: &str) -> String {
	let mut lines: Vec<&str> = text.lines().map(str::trim_end).collect();
	lines.dedup_by(|line, before| line.is_empty() && before.is_empty());
	lines.join("\n")
}

impl State {
	/// What a model wrote, as the person is asked about it. What is wrong is told to the model.
	pub(crate) fn hold_agent(&mut self, draft: Draft) -> Result<NewAgent, String> {
		self.know_agents();
		let before = draft.changes.map(|id| {
			let mine = self.data.agents.mine.iter();
			let mut made = mine.filter(|agent| agent.source == Source::Made);
			made.find(|agent| agent.id == id).ok_or_else(|| {
				format!(
					"You did not make an agent {}. `agents` says which ones you made.",
					id.0
				)
			})
		});
		let before = before.transpose()?;
		let name = held(
			"name",
			&parse::clean_line(&draft.name, usize::MAX),
			MOST_NAME,
		)?;
		let line = held(
			"line",
			&parse::clean_line(&draft.line, usize::MAX),
			MOST_LINE,
		)?;
		let instructions = together(&parse::clean_text(&draft.instructions));
		let instructions = held("instructions", &instructions, MOST_INSTRUCTIONS)?;
		if draft.writes && draft.when != When::Called {
			return Err(
				"One that changes files comes only when it is called. Leave `comes` out, or have it only look."
					.into(),
			);
		}
		if self.is_called(&name, draft.changes) {
			return Err(format!(
				"There is already one called {name}. Ask the person if it is the one they want, or what to \
				 call this one."
			));
		}
		let kept = before.map(|agent| agent.face);
		Ok(NewAgent {
			changes: draft.changes,
			face: draft.face.or(kept).unwrap_or_else(|| read::face(&name)),
			name,
			line,
			instructions,
			writes: draft.writes,
			when: draft.when,
		})
	}

	/// Whether somebody is called like this, without counting one of them.
	fn is_called(&self, name: &str, besides: Option<SpecialistId>) -> bool {
		let name = name.to_lowercase();
		let same = |known: &str| known.to_lowercase() == name;
		let mut mine = self.data.agents.mine.iter();
		let mut bots = self.data.world.bots.iter();
		KNOWN.into_iter().any(same)
			|| Included::ALL
				.into_iter()
				.flat_map(Included::names)
				.any(same)
			|| mine.any(|agent| Some(agent.id) != besides && same(agent.name()))
			|| bots.any(|bot| same(&bot.name))
	}

	/// Keeps one as it was proposed, once the person has said yes.
	pub(crate) fn keep_agent(&mut self, new: NewAgent) {
		self.know_agents();
		let mut mine = self.data.agents.mine.iter();
		let before =
			mine.position(|agent| Some(agent.id) == new.changes && agent.source == Source::Made);
		let agent = Specialist {
			id: SpecialistId::default(),
			title: Title::Own {
				name: new.name,
				summary: new.line,
				pitch: None,
			},
			face: new.face,
			manual: Manual {
				instructions: new.instructions,
				model: None,
				tools: None,
				read_only: !new.writes,
			},
			source: Source::Made,
			listing: None,
			when: Some(new.when),
			uses: None,
			doing: None,
		};
		match before {
			Some(place) => {
				let before = &self.data.agents.mine[place];
				let agent = Specialist {
					id: before.id,
					uses: before.uses,
					doing: before.doing.clone(),
					..agent
				};
				match self.keep_changed(&agent) {
					Ok(()) => self.data.agents.mine[place] = Arc::new(agent),
					Err(error) => self.tell(Update::Failed(error.into())),
				}
			}
			// If the one to change is gone, this is what they said yes to all the same.
			None => self.add_agent(agent, None),
		}
		self.tell_agents();
	}

	/// Whether there is who makes one: what thinks for the bots, with an agent that could do it.
	pub(super) fn can_make_agents(&self) -> bool {
		// The sample, where nothing thinks, says it by itself.
		if self.store.is_none() {
			return self.data.agents.helper_makes;
		}
		self.bots.mind().is_some()
			&& [Agent::Claude, Agent::Codex]
				.into_iter()
				.any(|it| self.could_think(it))
	}

	/// Says it again when it is not as it was.
	pub(crate) fn see_who_makes_agents(&mut self) {
		let agents = &self.data.agents;
		if agents.ready && agents.helper_makes != self.can_make_agents() {
			self.tell_agents();
		}
	}
}
