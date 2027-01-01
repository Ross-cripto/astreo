use super::*;
use crate::{Changes, LineChange, Row};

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

fn line(kind: &str, text: &str, number: usize) -> String {
	told(&color(kind, text)[number - 1]).join(" ")
}

#[test]
fn every_query_fits_its_grammar() {
	for id in Id::ALL {
		id.language();
	}
}

#[test]
fn the_kinds_of_block_are_in_order() {
	assert!(languages::BLOCKS.is_sorted());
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
	let changes: Changes =
		serde_json::from_str(include_str!("../sample/exportar-pdf.json")).unwrap();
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

#[test]
fn a_text_of_many_lines_has_its_colour_in_all_of_them() {
	let text = "let a = `one\n const two\nthree`; // end\n/* four\nfive */ let b;\n";
	assert_eq!(line("ts", text, 2), " const two:String");
	assert_eq!(
		line("ts", text, 3),
		"three`:String ;:Punctuation // end:Comment"
	);
	assert_eq!(
		line("ts", text, 5),
		"five */:Comment let:Keyword ;:Punctuation"
	);
}

#[test]
fn code_inside_other_code_has_its_own_colours() {
	let page =
		"<script lang=\"ts\">\nconst a: string;\n</script>\n<style>\na { top: 0 }\n</style>\n";
	assert_eq!(
		line("html", page, 2),
		"const:Keyword ::Punctuation string:Type ;:Punctuation"
	);
	assert!(line("html", page, 5).starts_with("a:Keyword {:Punctuation top:Attribute"));
	let guide = "# One `two`\n\n```rust\nfn a() {}\n```\n";
	assert_eq!(line("md", guide, 1), "# One :Keyword `two`:String");
	assert_eq!(
		line("md", guide, 4),
		"fn:Keyword a:Function ():Punctuation {}:Punctuation"
	);
}

#[test]
fn a_language_is_known_by_name_extension_or_first_line() {
	assert_eq!(Id::of_file("a/Gemfile", ""), Some(Id::Ruby));
	assert_eq!(
		Id::of_file("a.b/run", "#!/usr/bin/env python3\n"),
		Some(Id::Python)
	);
	assert_eq!(Id::of_file("a.tar", ""), None);
	assert_eq!(line("text", "const a", 1), "");
	assert_eq!(line("typescript", "const a", 1), "const:Keyword");
}

fn inside(path: &str, text: &str, number: usize) -> Option<String> {
	let start: usize = text
		.split_inclusive('\n')
		.take(number - 1)
		.map(str::len)
		.sum();
	let len = text[start..].lines().next().unwrap().len();
	Syntax::of_file(path, text, None)
		.unwrap()
		.inside(text, start..start + len)
}

#[test]
fn a_line_says_what_it_is_inside_of() {
	let code =
		"export function Receta() {\n  const a = () => {\n    b();\n  };\n  return 1;\n}\nlet z;\n";
	assert_eq!(inside("a.tsx", code, 3).unwrap(), "const a");
	assert_eq!(inside("a.tsx", code, 5).unwrap(), "function Receta");
	assert_eq!(inside("a.tsx", code, 1), None);
	assert_eq!(inside("a.tsx", code, 7), None);

	let code = "describe(\"La receta\", () => {\n  it(\"corta\", () => {\n    x;\n  });\n});\n";
	assert_eq!(inside("a.ts", code, 3).unwrap(), "it(\"corta\")");
	assert_eq!(inside("a.ts", code, 2).unwrap(), "describe(\"La receta\")");

	let code = "impl<T> Foo<T>\nwhere\n\tT: A,\n{\n\tfn go() {\n\t\t1;\n\t}\n}\n";
	assert_eq!(inside("a.rs", code, 6).unwrap(), "fn go");
	assert_eq!(inside("a.rs", code, 5).unwrap(), "impl<T> Foo<T>");

	let code = "class A:\n    def go(self):\n        return 1\n";
	assert_eq!(inside("a.py", code, 3).unwrap(), "def go");
	assert_eq!(inside("a.py", code, 2).unwrap(), "class A");

	let code = "int *a::go(int x)\n{\n  return 0;\n}\n";
	assert_eq!(inside("a.cpp", code, 3).unwrap(), "a::go");

	let code = "# One\n\n## Two\n\ntext\n\nmore\n";
	assert_eq!(inside("a.md", code, 7).unwrap(), "Two");

	let code = ".a > .b,\nh1 {\n  top: 0;\n}\n";
	assert_eq!(inside("a.css", code, 3).unwrap(), ".a > .b, h1");

	let code = "{\n  \"scripts\": {\n    \"dev\": 1\n  }\n}\n";
	assert_eq!(inside("package.json", code, 3).unwrap(), "scripts");

	let code = "<style>\n.a {\n  top: 0;\n}\n</style>\n";
	assert_eq!(inside("a.vue", code, 3).unwrap(), ".a");
}

#[test]
fn brackets_without_end_do_not_break_it() {
	let text = "[".repeat(20_000).replace("[[[[[[[[[[", "[[[[[[[[[\n");
	assert_eq!(color("js", &text).len(), 2_000);
	color("rs", &text);
	color("py", &text);
}

#[test]
fn a_changed_file_is_read_as_if_it_was_new() {
	let old = "const a = 1;\nconst b = 2;\nconst c = 3;\n";
	let new = "const a = 1;\n/* const b = 2;\nlet d; */\nconst c = 3;\n";
	let before = Syntax::of_file("a.ts", old, None).unwrap();
	let at = |byte, row| Place {
		byte,
		row,
		column: 0,
	};
	let edits = [Edit {
		old: at(13, 1)..at(26, 2),
		new: at(13, 1)..at(39, 3),
	}];
	let after = Syntax::of_file("a.ts", new, Some((&before, &edits))).unwrap();
	let fresh = Syntax::of_file("a.ts", new, None).unwrap();
	assert_eq!(
		after.pieces(new, 0..new.len()),
		fresh.pieces(new, 0..new.len())
	);
}
