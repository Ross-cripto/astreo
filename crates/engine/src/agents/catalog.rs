//! The agents that come inside the app.

use std::sync::Arc;

use super::{Face, Included, Listing, Section, Title, parse};
use crate::BotShape;

const FILES: [(&str, Included, Section, BotShape, u32, &str); 6] = [
	(
		"reviewer",
		Included::Reviewer,
		Section::Unbroken,
		BotShape::Egg,
		0xe8824a,
		include_str!("../../assets/agents/reviewer.md"),
	),
	(
		"tests",
		Included::Tests,
		Section::Unbroken,
		BotShape::Egg,
		0x45b07f,
		include_str!("../../assets/agents/tests.md"),
	),
	(
		"performance",
		Included::Performance,
		Section::Unbroken,
		BotShape::Hexagon,
		0xe8824a,
		include_str!("../../assets/agents/performance.md"),
	),
	(
		"security",
		Included::Security,
		Section::Safe,
		BotShape::Box,
		0x45b07f,
		include_str!("../../assets/agents/security.md"),
	),
	(
		"interface",
		Included::Interface,
		Section::Pleasant,
		BotShape::Capsule,
		0x5b86e0,
		include_str!("../../assets/agents/interface.md"),
	),
	(
		"documentation",
		Included::Documentation,
		Section::Pleasant,
		BotShape::Drop,
		0xd9607a,
		include_str!("../../assets/agents/documentation.md"),
	),
];

pub(crate) fn listings() -> Vec<Arc<Listing>> {
	FILES
		.into_iter()
		.map(|(key, included, section, shape, color, text)| {
			let file = parse::markdown(text)
				.ok()
				.flatten()
				.expect("the agents of the app are written right");
			Arc::new(Listing {
				key: key.into(),
				title: Title::Included(included),
				face: Face { shape, color },
				section,
				touches: file.manual.touches(),
				manual: file.manual,
				added: false,
				instead_of: None,
				byline: None,
				trial: None,
			})
		})
		.collect()
}

/// The file of one, to keep a copy of it.
pub(super) fn original(key: &str) -> Option<&'static str> {
	FILES.iter().find(|file| file.0 == key).map(|file| file.5)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn every_agent_of_the_app_reads() {
		for listing in listings() {
			assert!(!listing.manual.instructions.is_empty(), "{}", listing.key);
			assert!(listing.manual.tools.is_some(), "{}", listing.key);
		}
	}
}
