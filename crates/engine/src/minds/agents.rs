//! The agents for one job, in the hands of the bot that comes with Astreo: which ones the person has, and
//! the one that it proposes.

use std::fmt::Write;

use super::{
	act::Hands,
	inputs::{AgentsIn, Color, Comes, MakeAgent, Shape, read},
	look::{hide, short},
	words::language,
};
use crate::{
	BotShape, Concern, Face, Included, Language, Source, Specialist, SpecialistId, Title, When,
	agents::{Draft, catalog},
	bots::Heard,
	engine::State,
	others::is_yes,
};

const CLOSING: &str = "Astreo is closing.";

pub(super) fn act(hands: &Hands, input: serde_json::Value) -> Result<String, String> {
	if !hands.kind.helper {
		return Err("There is no such tool.".into());
	}
	let asked: AgentsIn = read(input)?;
	hands.step(&asked.step, || {
		let all = hands.voice.ask(|state, _| {
			state.know_agents();
			told(state)
		});
		all.ok_or(CLOSING.into())
	})
}

fn told(state: &State) -> String {
	let spanish = language(state.settings.language) == Language::Es;
	let called = |which: Included| which.names()[usize::from(spanish)];
	let agents = &state.data.agents;
	let mut text = String::from("## The person uses\n");
	if agents.mine.is_empty() {
		text.push_str("None yet.\n");
	}
	for agent in &agents.mine {
		let (name, line) = match &agent.title {
			Title::Included(which) => (called(*which), catalog::says(*which)),
			Title::Own { name, summary, .. } => (name.as_str(), summary.clone()),
		};
		_ = writeln!(
			text,
			"- {}, {}: {} ({}, {})",
			agent.id.0,
			short(name, 80),
			short(&line, 200),
			does(agent),
			comes(agent.when())
		);
		if agent.source == Source::Made {
			_ = writeln!(
				text,
				"  You made it. What it is told:\n<instructions>\n{}\n</instructions>",
				agent.manual.instructions
			);
		}
	}
	text.push_str("## In the market, and they do not use them\n");
	for listing in agents.market.iter().filter(|listing| !listing.added) {
		if let Title::Included(which) = listing.title {
			_ = writeln!(text, "- {}: {}", called(which), catalog::says(which));
		}
	}
	hide(&text)
}

fn does(agent: &Specialist) -> &'static str {
	match agent.manual.only_looks() {
		true => "only looks",
		false => "changes files",
	}
}

fn comes(when: When) -> &'static str {
	match when {
		When::AfterEach => "comes at the end of each task",
		When::Touches(Concern::Access) => "comes when a task touches who can get in",
		When::Touches(Concern::Seen) => "comes when a task changes what is seen",
		When::Touches(Concern::Data) => "comes when a task touches the data",
		When::Called => "comes when it is called",
	}
}

/// Asks the person about one, who sees all of it.
pub(super) fn make(hands: &Hands, asked: MakeAgent) -> Result<(), String> {
	if !hands.kind.helper {
		return Err("Only the one that comes with Astreo makes agents.".into());
	}
	hands.is_heard()?;
	hands.has_asked()?;
	let options = [&asked.yes, &asked.no].map(|option| short(option, 40));
	if is_yes(&options[0]) != Some(true) || is_yes(&options[1]) != Some(false) {
		return Err("`yes` and `no` are plain: «Yes» and «No», or «Sí» and «No».".into());
	}
	let draft = Draft {
		changes: asked.changes.map(SpecialistId),
		name: asked.name,
		line: asked.line,
		face: asked.face.map(|face| Face {
			shape: shape(face.shape),
			color: color(face.color),
		}),
		instructions: asked.instructions,
		writes: asked.writes,
		when: match asked.comes {
			Comes::Called => When::Called,
			Comes::AfterEach => When::AfterEach,
			Comes::Access => When::Touches(Concern::Access),
			Comes::Seen => When::Touches(Concern::Seen),
			Comes::Data => When::Touches(Concern::Data),
		},
	};
	let agent = hands.voice.ask(|state, _| state.hold_agent(draft));
	hands.voice.tell(Heard::Question {
		options: options.into(),
		power: None,
		job: None,
		bot: None,
		agent: Some(agent.ok_or(CLOSING)??),
	});
	Ok(())
}

fn shape(shape: Shape) -> BotShape {
	match shape {
		Shape::Ball => BotShape::Ball,
		Shape::Hexagon => BotShape::Hexagon,
		Shape::Drop => BotShape::Drop,
		Shape::Cloud => BotShape::Cloud,
		Shape::Capsule => BotShape::Capsule,
		Shape::Peak => BotShape::Peak,
		Shape::Box => BotShape::Box,
		Shape::Egg => BotShape::Egg,
	}
}

/// The ones of the market, so that all of them go together.
fn color(color: Color) -> u32 {
	match color {
		Color::Orange => 0xe8824a,
		Color::Green => 0x45b07f,
		Color::Blue => 0x5b86e0,
		Color::Purple => 0xbb5fd6,
		Color::Red => 0xd9607a,
		Color::Sky => 0x38a3ea,
		Color::Yellow => 0xe3ab2f,
		Color::Pink => 0xee5f9f,
		Color::Gray => 0x858b99,
	}
}
