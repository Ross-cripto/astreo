//! The words of an agent, made fit for a notice: they are someone else's text.

/// What two lines of a notice hold.
const ROOM: usize = 84;

/// One line of plain text, and whether all of what was said is in it.
pub struct Sentence {
	pub text: String,
	pub whole: bool,
}

/// What an agent asks leave for, like a command, letter by letter: a mark of writing in it is part of
/// what would run. It is whole only if it is shown as it came.
pub fn permission(said: &str) -> Sentence {
	let said = said.trim();
	let text: String = said
		.chars()
		.take(ROOM * 3)
		.map(|it| match it {
			it if hidden(it) => '\u{fffd}',
			it if it.is_control() || it.is_whitespace() => ' ',
			it => it,
		})
		.collect();
	// The engine puts that sign where it cut a long one.
	let whole = text == said && text.chars().count() <= ROOM && !text.ends_with('…');
	Sentence { text, whole }
}

/// Without marks of writing, line breaks nor characters that change how the rest is read. Of what
/// is too long, the question it ends with says the most.
pub fn sentence(said: &str) -> Sentence {
	let mut lines = Vec::new();
	let mut fenced = false;
	for line in said.lines() {
		let line = line.trim();
		if line.starts_with("```") || line.starts_with("~~~") {
			fenced = !fenced;
		} else {
			let line = if fenced { line } else { unmarked(line) };
			if !line.is_empty() {
				lines.push(line);
			}
		}
	}
	let joined = lines.join(" ");
	let mut text = String::with_capacity(joined.len());
	let mut rest = joined.as_str();
	// A link is said by its words.
	while let Some(open) = rest.find('[') {
		let Some((words, after)) = rest[open + 1..].split_once("](") else {
			break;
		};
		let Some(close) = after.find(')') else { break };
		text.push_str(&rest[..open]);
		text.push_str(words);
		rest = &after[close + 1..];
	}
	text.push_str(rest);
	let text: String = text
		.replace("**", "")
		.replace("__", "")
		.chars()
		.filter(|&it| it != '`' && it != '*' && !hidden(it))
		.map(|it| if it.is_control() { ' ' } else { it })
		.collect();
	let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
	let whole = text.chars().count() <= ROOM;
	let text = match question(&text) {
		Some(question) if !whole => question.to_owned(),
		// More than the window can show is cut before it is laid out.
		_ => text.chars().take(ROOM * 3).collect(),
	};
	Sentence { text, whole }
}

/// A line without what makes it a title, a quote or an item of a list.
fn unmarked(line: &str) -> &str {
	let line = line.trim_start_matches(['#', '>']).trim_start();
	["- ", "* ", "+ "]
		.iter()
		.find_map(|mark| line.strip_prefix(mark))
		.unwrap_or(line)
}

/// Characters that are not seen, among them those that turn the reading around.
fn hidden(it: char) -> bool {
	matches!(it, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{e0000}'..='\u{e007f}')
}

/// The last sentence that asks, if there is one.
fn question(text: &str) -> Option<&str> {
	let end = text.rfind('?')? + 1;
	let before = &text[..end - 1];
	let start = before
		.rmatch_indices(['.', '!', '?', ':'])
		.find(|(at, mark)| before[at + mark.len()..].starts_with(' '))
		.map_or(0, |(at, mark)| at + mark.len());
	Some(text[start..end].trim())
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn marks_and_tricks_are_not_shown() {
		let said = "## Borrar\n\n- ¿Borro **todo** `src/` y [la guía](http://x.test)?\u{202e}";
		let sentence = sentence(said);
		assert_eq!(sentence.text, "Borrar ¿Borro todo src/ y la guía?");
		assert!(sentence.whole);
	}

	#[test]
	fn of_a_long_text_the_question_is_kept() {
		let said = "He mirado el calendario y hay citas repetidas de dos formas distintas en la base. \
			¿Se borra entera o solo ese día?";
		let sentence = sentence(said);
		assert_eq!(sentence.text, "¿Se borra entera o solo ese día?");
		assert!(
			!sentence.whole,
			"nobody should say yes to what is not all there"
		);
	}

	#[test]
	fn a_command_is_shown_as_it_would_run() {
		for said in [
			"rm -rf build/*",
			"echo `whoami` > __init__.py",
			"# x [a](b) **",
		] {
			let asked = permission(said);
			assert_eq!((asked.text.as_str(), asked.whole), (said, true));
		}
	}

	#[test]
	fn nobody_says_yes_to_a_command_that_is_not_shown_as_it_is() {
		let long = "a".repeat(ROOM + 1);
		for said in [
			"ls\nrm -rf ~",
			"ls\trm",
			"ls \u{202e}fr- mr",
			"ls…",
			"rm -rf a\u{200b}b",
			&long,
		] {
			assert!(!permission(said).whole, "{said:?}");
		}
		assert_eq!(permission("ls\nrm -rf ~").text, "ls rm -rf ~");
	}

	#[test]
	fn a_command_in_a_block_is_still_read() {
		let sentence = sentence("Ejecutar\n```sh\nrm -rf build\n```");
		assert_eq!(sentence.text, "Ejecutar rm -rf build");
	}
}
