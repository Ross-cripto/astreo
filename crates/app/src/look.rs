//! From what the engine says to how the design system draws it.

use std::ops::Range;

use astreo_engine::{Agent, BotState, CodeText, Drawing};
use astreo_ui::{AgentMark, BotColor, BotMood, BotShape, TileLook, TileName, Token};
use gpui::SharedString;

pub fn tile(look: astreo_engine::Look) -> TileLook {
	let name = match look.drawing {
		Drawing::Pot => TileName::Pot,
		Drawing::Bag => TileName::Bag,
		Drawing::Calendar => TileName::Calendar,
		Drawing::Picture => TileName::Picture,
		Drawing::Stroke => TileName::Stroke,
		Drawing::Plant => TileName::Plant,
		Drawing::Notebook => TileName::Notebook,
		Drawing::Clock => TileName::Clock,
	};
	TileLook {
		name,
		top: look.top,
		bottom: look.bottom,
	}
}

pub fn mark(agent: Agent) -> AgentMark {
	match agent {
		Agent::Claude => AgentMark::Claude,
		Agent::Codex => AgentMark::Codex,
		Agent::Cursor => AgentMark::Cursor,
	}
}

pub fn agent_name(agent: Agent) -> &'static str {
	match agent {
		Agent::Claude => "Claude",
		Agent::Codex => "Codex",
		Agent::Cursor => "Cursor",
	}
}

/// The bot as it is drawn at a size. `read` is for the one that is open, whose news are seen.
pub fn bot(bot: &astreo_engine::Bot, size: f32, read: bool) -> astreo_ui::Bot {
	let shape = bot_shape(bot.shape);
	let mood = match bot.state {
		BotState::News if !read => BotMood::News,
		BotState::Calm | BotState::News | BotState::Waiting => BotMood::Calm,
		BotState::Working => BotMood::Working,
		BotState::Paused => BotMood::Paused,
	};
	let id = ("bot", bot.id.0 as u64);
	astreo_ui::bot(id, shape, BotColor(bot.color), size).mood(mood)
}

/// A line of code as the design system takes it.
pub fn code(code: &CodeText) -> (SharedString, Vec<(Range<usize>, Token)>) {
	let tokens = code.spans.iter().map(|span| {
		let token = match span.token {
			astreo_engine::Token::Attribute => Token::Attribute,
			astreo_engine::Token::Punctuation => Token::Punctuation,
			astreo_engine::Token::Comment => Token::Comment,
			astreo_engine::Token::Keyword => Token::Keyword,
			astreo_engine::Token::Function => Token::Function,
			astreo_engine::Token::Type => Token::Type,
			astreo_engine::Token::String => Token::String,
			astreo_engine::Token::Number => Token::Number,
		};
		(span.start as usize..span.end as usize, token)
	});
	(SharedString::from(code.text.clone()), tokens.collect())
}

/// The colours of some code of an answer, in its bytes. Long code takes its time.
pub fn answer_colors(language: &str, text: &str) -> Vec<(Range<usize>, Token)> {
	// What comes after the name is for who shows it, as in "rust,ignore" or "ts title=…".
	let language = language.split([' ', ',', '{']).next().unwrap_or_default();
	let lines = astreo_engine::color(language, text);
	let mut start = 0;
	let mut tokens = Vec::new();
	for (line, as_it_is) in lines.iter().zip(text.split_inclusive('\n')) {
		let own = code(line).1.into_iter();
		tokens.extend(own.map(|(at, token)| (start + at.start..start + at.end, token)));
		start += as_it_is.len();
	}
	tokens
}

pub fn bot_shape(shape: astreo_engine::BotShape) -> BotShape {
	match shape {
		astreo_engine::BotShape::Ball => BotShape::Ball,
		astreo_engine::BotShape::Hexagon => BotShape::Hexagon,
		astreo_engine::BotShape::Drop => BotShape::Drop,
		astreo_engine::BotShape::Cloud => BotShape::Cloud,
		astreo_engine::BotShape::Capsule => BotShape::Capsule,
		astreo_engine::BotShape::Peak => BotShape::Peak,
		astreo_engine::BotShape::Box => BotShape::Box,
		astreo_engine::BotShape::Egg => BotShape::Egg,
	}
}

/// The bot of an agent for one job.
pub fn face(
	id: impl Into<gpui::ElementId>,
	face: astreo_engine::Face,
	size: f32,
) -> astreo_ui::Bot {
	astreo_ui::bot(id, bot_shape(face.shape), BotColor(face.color), size)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_colours_of_an_answer_are_in_the_bytes_of_all_its_code() {
		let text = "// él\r\nfn a() {}";
		let colors = answer_colors("rust,ignore", text);
		let of = |token| {
			let first = colors.iter().find(|(_, one)| *one == token);
			first.map(|(at, _)| &text[at.clone()])
		};
		assert_eq!(of(Token::Comment), Some("// él"));
		assert_eq!(of(Token::Keyword), Some("fn"));
		assert!(answer_colors("", "fn a() {}").is_empty());
	}
}
