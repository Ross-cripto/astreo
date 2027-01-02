//! What is taken from what a bot says, to show it in a few words.

use super::{Piece, Said, What, bring::grants};

/// The answers that can be given without seeing the conversation. What a yes lets it do or makes is only
/// seen there.
pub(super) fn options(said: &Said) -> Vec<String> {
	let What::Bot { pieces } = &said.what else {
		return Vec::new();
	};
	let options = pieces.iter().find_map(|piece| match &**piece {
		Piece::Question(question) => (!grants(question)).then(|| question.options.clone()),
		_ => None,
	});
	options.unwrap_or_default()
}

pub(super) fn one_line(text: &str) -> String {
	text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Up to the first full stop, without it.
pub(super) fn first_sentence(text: &str) -> String {
	let text = one_line(text);
	let end = text
		.char_indices()
		.find(|(at, letter)| {
			let rest = &text[at + letter.len_utf8()..];
			matches!(letter, '.' | '?' | '!' | '…') && (rest.is_empty() || rest.starts_with(' '))
		})
		.map_or(text.len(), |(at, letter)| {
			at + if letter == '.' { 0 } else { letter.len_utf8() }
		});
	text[..end].to_owned()
}

/// The last thing it asks, which is what the person has to answer.
pub(super) fn last_question(text: &str) -> String {
	let text = one_line(text);
	let Some(end) = text.rfind('?') else {
		return first_sentence(&text);
	};
	let before = &text[..end];
	let start = before
		.rfind('¿')
		.or_else(|| {
			let stop = before.rfind(['.', '!', '?', ':'])?;
			Some(stop + 1)
		})
		.unwrap_or(0);
	text[start..=end].trim().to_owned()
}

/// What fits beside a name.
pub(super) fn in_short(text: &str) -> String {
	const LETTERS: usize = 40;
	let text = first_sentence(text);
	if text.chars().count() <= LETTERS {
		return text;
	}
	let cut: String = text.chars().take(LETTERS).collect();
	let whole = cut
		.rsplit_once(' ')
		.map_or(cut.as_str(), |(words, _)| words);
	format!("{whole}…")
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_row_says_the_first_sentence_or_the_question() {
		assert_eq!(
			first_sentence("Ha bajado a 62.50 €. Es lo más bajo."),
			"Ha bajado a 62.50 €"
		);
		assert_eq!(
			first_sentence("¿Por dónde empezamos? Dime"),
			"¿Por dónde empezamos?"
		);
		assert_eq!(
			last_question("Está en la 4.2.1. ¿Abro una tarea para subirla?"),
			"¿Abro una tarea para subirla?"
		);
		assert_eq!(last_question("It is fixed. Shall I? "), "Shall I?");
		assert_eq!(last_question("No lo sé"), "No lo sé");
	}

	#[test]
	fn what_is_beside_a_name_is_short() {
		assert_eq!(
			in_short("Contar cada semana lo que cambia en mis proyectos, con capturas"),
			"Contar cada semana lo que cambia en mis…"
		);
	}
}
