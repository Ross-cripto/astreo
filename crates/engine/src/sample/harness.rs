use std::time::SystemTime;

use crate::{
	Conversation, Harnesses,
	example::harness::{ASKED, harness_at, kept, person, said, split, talk},
	limits::{Area, Harness, Name, Show},
};

const FOUR_SIZES: &str = "Solo tu letra, en cuatro tamaños";

/// The same after the person says in [`harness_talk`] that no letter goes under 13 pixels.
pub fn harnesses_after(now: SystemTime) -> Harnesses {
	let mut harness = harness_at(now);
	for guardrail in &mut harness.guardrails {
		// The person has already opened the ones that were new before.
		guardrail.new = guardrail.id.0 == "letter";
		if let Some(Show::Letter { sizes, .. }) = &mut guardrail.show {
			guardrail.name = Name::Own(FOUR_SIZES.into());
			sizes.retain(|size| *size >= 13);
		}
	}
	split(harness)
}

/// What comes after the question at the end of [`harness_talk`].
pub fn harness_talk_after() -> Conversation {
	talk(vec![
		said(ASKED),
		person("Sí, nada por debajo de 13"),
		kept(Area::Interface, FOUR_SIZES),
	])
}

/// The harness of «recetario».
pub fn harness() -> Harness {
	harness_at(SystemTime::now())
}
