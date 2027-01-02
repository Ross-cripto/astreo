//! The letters that a person does not see: they can hide what a text says from who reads it.

/// A letter that is not drawn, or that turns around the ones at its side. Line and paragraph
/// separators are not among them, and neither are the joiners: emoji and some languages are written
/// with those.
pub(crate) fn hides(letter: char) -> bool {
	matches!(
		letter,
		'\u{ad}'
			| '\u{61c}' | '\u{180e}'
			| '\u{200b}' | '\u{200e}'
			| '\u{200f}' | '\u{202a}'..='\u{202e}'
			| '\u{2060}'..='\u{206f}'
			| '\u{feff}' | '\u{fff9}'..='\u{fffb}'
			| '\u{e0000}'..='\u{e0fff}'
	)
}

/// Those, and the joiners: for a text that has to be exactly what it seems.
pub fn hides_or_joins(letter: char) -> bool {
	hides(letter) || matches!(letter, '\u{200c}' | '\u{200d}')
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn only_a_text_that_has_to_be_exact_loses_its_joiners() {
		for letter in ['\u{202e}', '\u{200b}', '\u{e0041}', '\u{61c}'] {
			assert!(hides(letter) && hides_or_joins(letter), "{letter:?}");
		}
		assert!(!hides('\u{200d}') && hides_or_joins('\u{200d}'));
		for letter in ['a', ' ', '\u{2028}', '\u{fe0f}'] {
			assert!(!hides_or_joins(letter), "{letter:?}");
		}
	}
}
