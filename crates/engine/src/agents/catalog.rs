//! The agents that come inside the app.

use std::sync::Arc;

use super::{Face, Included, Listing, Section, Title, parse};
use crate::BotShape;

/// In the order of the market. Two with the same job would only make it harder to choose.
const FILES: [(&str, Included, Section, BotShape, u32, &str); 13] = [
	(
		"loupe",
		Included::Loupe,
		Section::Unbroken,
		BotShape::Ball,
		0xee5f9f,
		include_str!("../../assets/agents/loupe.md"),
	),
	(
		"tribunal",
		Included::Tribunal,
		Section::Unbroken,
		BotShape::Cloud,
		0x858b99,
		include_str!("../../assets/agents/tribunal.md"),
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
		"reviewer",
		Included::Reviewer,
		Section::Unbroken,
		BotShape::Egg,
		0xe8824a,
		include_str!("../../assets/agents/reviewer.md"),
	),
	(
		"archivist",
		Included::Archivist,
		Section::Unbroken,
		BotShape::Box,
		0x38a3ea,
		include_str!("../../assets/agents/archivist.md"),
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
		"lockpick",
		Included::Lockpick,
		Section::Safe,
		BotShape::Peak,
		0x45b07f,
		include_str!("../../assets/agents/lockpick.md"),
	),
	(
		"deadbolt",
		Included::Deadbolt,
		Section::Safe,
		BotShape::Box,
		0xe3ab2f,
		include_str!("../../assets/agents/deadbolt.md"),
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
		"contrast",
		Included::Contrast,
		Section::Pleasant,
		BotShape::Egg,
		0xee5f9f,
		include_str!("../../assets/agents/contrast.md"),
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
		"proofreader",
		Included::Proofreader,
		Section::Pleasant,
		BotShape::Capsule,
		0xe3ab2f,
		include_str!("../../assets/agents/proofreader.md"),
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
				instead_of: instead_of(included).map(Into::into),
				byline: None,
				trial: None,
			})
		})
		.collect()
}

/// Whose job it does in another way, so that nobody needs both.
fn instead_of(which: Included) -> Option<&'static str> {
	matches!(which, Included::Loupe | Included::Tribunal).then_some("reviewer")
}

/// What one does, for a model. People read the words of the window.
pub(crate) fn says(which: Included) -> String {
	let file = FILES.iter().find(|file| file.1 == which);
	let file = file.and_then(|file| parse::markdown(file.5).ok()?);
	file.map(|file| file.summary).unwrap_or_default()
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
			let says = listing
				.manual
				.instructions
				.contains("Do not change any file");
			assert!(!says || listing.manual.only_looks(), "{}", listing.key);
		}
	}

	#[test]
	fn no_two_look_the_same_and_each_one_is_somebody() {
		let all = listings();
		let (mut keys, mut faces, mut who) = (Vec::new(), Vec::new(), Vec::new());
		for listing in &all {
			assert!(!keys.contains(&&*listing.key), "{}", listing.key);
			assert!(!faces.contains(&listing.face), "{}", listing.key);
			assert!(!who.contains(&&listing.title), "{}", listing.key);
			keys.push(&listing.key);
			faces.push(listing.face);
			who.push(&listing.title);
			assert!(listing.byline.is_none(), "{}", listing.key);
		}
		for other in all
			.iter()
			.filter_map(|listing| listing.instead_of.as_deref())
		{
			assert!(keys.contains(&other), "{other}");
		}
	}

	#[test]
	fn what_an_agent_was_called_before_still_reads() {
		for (old, which) in [
			("tests", Included::Tests),
			("documentation", Included::Documentation),
			("performance", Included::Performance),
		] {
			let old = serde_json::from_str::<Title>(&format!(r#"{{"included":"{old}"}}"#));
			assert_eq!(old.unwrap(), Title::Included(which));
		}
	}
}
