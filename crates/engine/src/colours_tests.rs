//! The highlighter of `astreo-syntax` against the code drawn in the design.

use crate::{Changes, CodeText, LineChange, Row, Span, color};

/// Each coloured piece as `text:token`, which is easier to read than numbers.
fn told(code: &CodeText) -> Vec<String> {
	code.spans
		.iter()
		.map(|span| {
			let text = &code.text[span.start as usize..span.end as usize];
			format!("{text}:{:?}", span.token)
		})
		.collect()
}

/// The drawing splits some signs that are together and have one colour.
fn joined(code: &CodeText) -> CodeText {
	let mut spans: Vec<Span> = Vec::new();
	for span in &code.spans {
		match spans.last_mut() {
			Some(last) if last.end == span.start && last.token == span.token => last.end = span.end,
			_ => spans.push(*span),
		}
	}
	CodeText {
		text: code.text.clone(),
		spans,
	}
}

/// The lines of the drawing, in a file where what it does not show is made up.
#[test]
fn colours_are_those_of_the_drawing() {
	let changes: Changes = serde_json::from_str(include_str!("example/exportar-pdf.json")).unwrap();
	for (file, filler) in [(0, "function Receta({ receta }: Props) {"), (1, "}")] {
		let file = &changes.files[file];
		let shown: Vec<_> = file
			.rows
			.iter()
			.filter_map(|row| match row {
				Row::Line(line) if line.change != LineChange::Removed => Some(line),
				_ => None,
			})
			.collect();
		let last = shown.iter().map(|line| line.number).max().unwrap() as usize;
		let mut lines = vec![""; last + 1];
		lines[if file.path.contains("Receta.tsx") {
			30
		} else {
			last
		}] = filler;
		for line in &shown {
			lines[line.number as usize - 1] = &line.code.text;
		}
		let coloured = color(&file.path, &lines.join("\n"));
		for line in shown {
			let ours = &coloured[line.number as usize - 1];
			assert_eq!(told(ours), told(&joined(&line.code)), "{}", line.code.text);
		}
	}
}
