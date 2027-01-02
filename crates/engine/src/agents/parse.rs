//! The formats of agent files: Markdown with a YAML header (Claude Code and Cursor) and TOML
//! (Codex). Only what Astreo uses is read, and text is kept as text.

use std::collections::HashMap;

use super::Manual;

const MOST_NAME: usize = 80;
const MOST_SUMMARY: usize = 400;
const MOST_TOOLS: usize = 64;

/// What a file says. `name` and `summary` are empty when it does not say them.
#[derive(Debug, Default, PartialEq)]
pub(super) struct File {
	pub name: String,
	pub summary: String,
	pub manual: Manual,
}

#[derive(Debug, PartialEq)]
pub(super) struct Broken;

/// Reads a Markdown agent. `Ok(None)` when it has no header, so it is only a document.
pub(super) fn markdown(text: &str) -> Result<Option<File>, Broken> {
	let text = text.strip_prefix('\u{feff}').unwrap_or(text);
	let mut lines = text.split_inclusive('\n');
	let Some(first) = lines.next().filter(|line| line.trim_end() == "---") else {
		return Ok(None);
	};
	let mut at = first.len();
	let mut header = Vec::new();
	let body = loop {
		let line = lines.next().ok_or(Broken)?;
		at += line.len();
		if line.trim_end() == "---" {
			break &text[at..];
		}
		header.push(line.trim_end_matches(['\n', '\r']));
	};
	let mut fields = yaml(&header)?;
	let mut one = |key: &str| match fields.remove(key) {
		Some(Value::Text(text)) => Some(text),
		Some(Value::List(items)) => Some(items.join(",")),
		None => None,
	};
	let name = one("name").unwrap_or_default();
	let summary = one("description").unwrap_or_default();
	let model = one("model").filter(|model| !model.is_empty() && model != "inherit");
	let tools = one("tools").map(|tools| {
		tools
			.split(',')
			.map(|tool| clean_line(tool, MOST_NAME))
			.filter(|tool| !tool.is_empty())
			.take(MOST_TOOLS)
			.collect::<Vec<_>>()
	});
	let read_only = one("readonly").is_some_and(|value| value == "true")
		|| one("permissionMode").is_some_and(|value| value == "plan");
	Ok(Some(File {
		name: clean_line(&name, MOST_NAME),
		summary: clean_line(&summary, MOST_SUMMARY),
		manual: Manual {
			instructions: clean_text(body),
			model: model.map(|model| clean_line(&model, MOST_NAME)),
			tools,
			read_only,
		},
	}))
}

/// Reads a Codex agent, which must name itself, describe itself and say what to do.
pub(super) fn toml_agent(text: &str) -> Result<File, Broken> {
	let table: toml::Table = text.parse().map_err(|_| Broken)?;
	let one = |key: &str| table.get(key).and_then(toml::Value::as_str);
	let (Some(name), Some(summary), Some(instructions)) = (
		one("name"),
		one("description"),
		one("developer_instructions"),
	) else {
		return Err(Broken);
	};
	let name = clean_line(name, MOST_NAME);
	if name.is_empty() {
		return Err(Broken);
	}
	Ok(File {
		name,
		summary: clean_line(summary, MOST_SUMMARY),
		manual: Manual {
			instructions: clean_text(instructions),
			model: one("model").map(|model| clean_line(model, MOST_NAME)),
			tools: None,
			read_only: one("sandbox_mode") == Some("read-only"),
		},
	})
}

enum Value {
	Text(String),
	List(Vec<String>),
}

/// The part of YAML these headers use: keys at the left with a value, a list or a block under
/// them. What is nested deeper, such as hooks, is passed over.
fn yaml(lines: &[&str]) -> Result<HashMap<String, Value>, Broken> {
	let mut fields = HashMap::new();
	let mut at = 0;
	while at < lines.len() {
		let line = lines[at];
		at += 1;
		if line.trim().is_empty() || line.trim_start().starts_with('#') {
			continue;
		}
		if line.starts_with([' ', '\t', '-']) {
			return Err(Broken);
		}
		let (key, rest) = line.split_once(':').ok_or(Broken)?;
		let rest = rest.trim();
		let start = at;
		while at < lines.len()
			&& (lines[at].trim().is_empty() || lines[at].starts_with([' ', '\t', '-']))
		{
			at += 1;
		}
		let under = &lines[start..at];
		let value = if rest.starts_with(['|', '>']) {
			let joint = if rest.starts_with('|') { "\n" } else { " " };
			let text: Vec<&str> = under.iter().map(|line| line.trim()).collect();
			Value::Text(text.join(joint).trim().to_owned())
		} else if rest.is_empty() {
			Value::List(
				under
					.iter()
					.filter_map(|line| line.trim().strip_prefix('-'))
					.map(|item| scalar(item.trim()))
					.collect::<Result<_, _>>()?,
			)
		} else if let Some(list) = rest.strip_prefix('[') {
			let list = list.strip_suffix(']').ok_or(Broken)?;
			Value::List(
				list.split(',')
					.map(|item| scalar(item.trim()))
					.collect::<Result<_, _>>()?,
			)
		} else {
			let mut whole = rest.to_owned();
			for more in under.iter().map(|line| line.trim()) {
				if !more.is_empty() {
					whole.push(' ');
					whole.push_str(more);
				}
			}
			Value::Text(scalar(&whole)?)
		};
		fields.insert(key.trim().to_owned(), value);
	}
	Ok(fields)
}

fn scalar(text: &str) -> Result<String, Broken> {
	if let Some(inner) = text.strip_prefix('"') {
		let inner = inner.strip_suffix('"').ok_or(Broken)?;
		let mut out = String::new();
		let mut chars = inner.chars();
		while let Some(next) = chars.next() {
			if next != '\\' {
				out.push(next);
				continue;
			}
			match chars.next().ok_or(Broken)? {
				'n' => out.push('\n'),
				't' => out.push('\t'),
				other => out.push(other),
			}
		}
		Ok(out)
	} else if let Some(inner) = text.strip_prefix('\'') {
		let inner = inner.strip_suffix('\'').ok_or(Broken)?;
		Ok(inner.replace("''", "'"))
	} else {
		Ok(text.to_owned())
	}
}

/// Characters that could hide or reorder what the person reads.
fn hides(c: char) -> bool {
	(c.is_control() && c != '\n' && c != '\t')
		|| matches!(
			c,
			'\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}'
		)
		|| matches!(c, '\u{2060}'..='\u{2069}' | '\u{feff}' | '\u{e0000}'..='\u{e007f}')
}

pub(super) fn clean_text(text: &str) -> String {
	text.chars()
		.filter(|&c| !hides(c))
		.collect::<String>()
		.trim()
		.to_owned()
}

/// One line of at most `most` characters.
pub(super) fn clean_line(text: &str, most: usize) -> String {
	let text = clean_text(text);
	let words: Vec<&str> = text.split_whitespace().collect();
	words.join(" ").chars().take(most).collect()
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_markdown_agent_reads_in_the_shapes_people_write() {
		let file = markdown(
			"---\r\nname: code-reviewer\ndescription: >\n  Reviews code: all\n  of it\ntools:\n  - Read\n  - \"Grep\"\nmodel: inherit\nhooks:\n  PreToolUse:\n    - matcher: Bash\n---\nYou review.\n",
		)
		.unwrap()
		.unwrap();
		assert_eq!(file.name, "code-reviewer");
		assert_eq!(file.summary, "Reviews code: all of it");
		assert_eq!(file.manual.tools, Some(vec!["Read".into(), "Grep".into()]));
		assert_eq!(file.manual.model, None);
		assert_eq!(file.manual.instructions, "You review.");
	}

	#[test]
	fn what_has_no_header_is_a_document_and_a_cut_header_is_broken() {
		assert_eq!(markdown("# Notes\n"), Ok(None));
		assert_eq!(markdown("---\nname: x\n"), Err(Broken));
		assert_eq!(markdown("---\nname: \"x\n---\n"), Err(Broken));
	}

	#[test]
	fn hidden_characters_are_taken_out() {
		let file = markdown("---\nname: a\u{202e}b\u{1b}\n---\n")
			.unwrap()
			.unwrap();
		assert_eq!(file.name, "ab");
	}

	#[test]
	fn a_codex_agent_needs_its_three_keys() {
		let good = "name = \"t\"\ndescription = \"d\"\ndeveloper_instructions = \"\"\"\nDo it.\n\"\"\"\nsandbox_mode = \"read-only\"\n";
		let file = toml_agent(good).unwrap();
		assert_eq!(file.manual.instructions, "Do it.");
		assert!(file.manual.read_only);
		assert_eq!(toml_agent("name = \"t\""), Err(Broken));
		assert_eq!(toml_agent("[[["), Err(Broken));
	}
}
