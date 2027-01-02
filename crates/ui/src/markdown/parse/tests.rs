use std::time::{Duration, Instant};

use super::*;
use crate::markdown::select::{self, Place, Selection};

fn parsed(text: &str) -> Document {
	let mut document = Document::default();
	document.set(text);
	document
}

fn texts(document: &Document) -> Vec<&str> {
	document.rows.iter().map(|row| &*row.text).collect()
}

fn copied(document: &Document) -> String {
	let last = document.rows.len() - 1;
	let all = Selection {
		anchor: Place::default(),
		head: Place {
			row: last,
			at: document.rows[last].text.len(),
		},
	};
	select::copy(&document.rows, all)
}

const EVERYTHING: &str = "# Título\n\nUn **párrafo** con `código`, *énfasis*, ~~nada~~ y \
	[enlace](https://example.com).\n\n- uno\n- dos\n  1. dentro\n- [x] hecho\n- [ ] por hacer\n\n\
	> cita\n> que sigue\n\n```rust\nfn main() {\n\n}\n```\n\n| a | b |\n|:--|--:|\n| 1 | 2 |\n| 3 |\n\n\
	---\n\n<b>no</b> ![foto](https://example.com/f.png)\n\n<div>\nhtml\n</div>\n";

#[test]
fn copying_keeps_marks_and_drops_decorations() {
	let expected = [
		"Título",
		"",
		"Un párrafo con código, énfasis, nada y enlace.",
		"",
		"- uno",
		"- dos",
		"  1. dentro",
		"- [x] hecho",
		"- [ ] por hacer",
		"",
		"> cita que sigue",
		"",
		"fn main() {",
		"",
		"}",
		"",
		"a\tb",
		"1\t2",
		"3\t",
		"",
		"",
		"",
		"<b>no</b> foto",
		"",
		"<div>",
		"html",
		"</div>",
	];
	assert_eq!(copied(&parsed(EVERYTHING)), expected.join("\n"));
}

#[test]
fn whatever_the_pieces_the_result_is_the_same() {
	let text =
		format!("{EVERYTHING}\n1. a\n\n2. b\n\n   sigue\n\ntexto\n===\n\n- x\n\n      code\n");
	let whole = parsed(&text);
	for step in [1, 3, 17] {
		let mut growing = Document::default();
		let mut end = 0;
		while end < text.len() {
			end = (end + step).min(text.len());
			while !text.is_char_boundary(end) {
				end += 1;
			}
			let before = growing.rows.clone();
			let first = growing.set(&text[..end]);
			// What it says did not change, did not.
			assert!(
				before[..first]
					.iter()
					.zip(&growing.rows)
					.all(|(a, b)| a == b)
			);
		}
		assert_eq!(growing.rows, whole.rows, "in steps of {step}");
		assert_eq!(growing.codes, whole.codes);
	}
}

#[test]
fn half_written_blocks_show_as_they_can() {
	assert_eq!(texts(&parsed("**bo")), ["**bo"]);
	let fence = parsed("```py\nprint(1)");
	assert_eq!(texts(&fence), ["print(1)"]);
	assert!(!fence.codes[0].closed);
	assert!(parsed("```py\nprint(1)\n```").codes[0].closed);
	assert_eq!(texts(&parsed("| a | b |\n|---|---|\n| 1")), ["a\tb", "1\t"]);
}

#[test]
fn a_list_about_to_start_does_not_make_a_heading_of_the_line_above() {
	for text in ["Cambié:\n-", "Cambié:\n- "] {
		let document = parsed(text);
		assert_eq!(texts(&document), ["Cambié:"]);
		assert_eq!(document.rows[0].kind, Kind::Text);
	}
	assert_eq!(parsed("Cambié:\n- u").rows.len(), 2);
}

#[test]
fn what_is_settled_is_not_parsed_again() {
	let mut document = parsed("uno\n\ndos\n\ntres\n");
	let first = document.rows[0].clone();
	assert!(document.settled.0 > 0);
	document.set("uno\n\ndos\n\ntres y más\n");
	assert!(Arc::ptr_eq(&first, &document.rows[0]));
}

#[test]
fn what_would_reorder_or_hide_is_written_out() {
	let document = parsed("a\u{202e}b\u{0007}c\n\n```\nx\u{2066}y\n```");
	assert_eq!(texts(&document), ["a‹U+202E›b‹U+0007›c", "x‹U+2066›y"]);
	let document = parsed("a\u{200b}b `a\u{200b}b`\n\n```\nx\u{200f}y\n```");
	assert_eq!(texts(&document), ["a\u{200b}b a‹U+200B›b", "x‹U+200F›y"]);
}

#[test]
fn a_wide_table_is_shown_as_written() {
	let table = format!("|{}\n|{}\n", "a|".repeat(1000), "-|".repeat(1000));
	let document = parsed(&table);
	assert!(matches!(document.rows[0].kind, Kind::Code { .. }));
}

#[test]
fn hostile_texts_are_quick_and_every_row_is_short() {
	let mut staircase = String::new();
	for depth in 0..600 {
		staircase.push_str(&" ".repeat(depth * 2));
		staircase.push_str("- x\n");
	}
	let texts = [
		">".repeat(200_000),
		"> ".repeat(100_000) + "x\n" + &"y\n".repeat(20_000),
		"- ".repeat(100_000) + "x\n" + &"  y\n".repeat(20_000),
		"1. ".repeat(50_000) + "x\n",
		staircase,
		"palabra ".repeat(150_000),
		"a".repeat(1 << 20),
		"\u{200b}\u{0301}".repeat(100_000),
		"[".repeat(100_000),
		"![a".repeat(100_000) + &"](https://example.com)".repeat(100_000),
		"*a_ ".repeat(50_000),
		"` `` ``` ".repeat(20_000),
		"a\n\n".repeat(100_000),
		"שלום مرحبا ".repeat(10_000),
		format!(
			"|{}\n|{}\n{}",
			"a|".repeat(12),
			"-|".repeat(12),
			"|x\n".repeat(30_000)
		),
		"https://example.com/ ".repeat(20_000),
		"[a](https://example.com) ".repeat(20_000),
		format!("|a|\n|-|\n|{}|\n", "`x` ".repeat(5_000)),
		format!("https://example.com/{}", ")".repeat(400_000)),
		format!("https://example.com/{}", ").".repeat(200_000)),
	];
	for text in texts {
		let shown: String = text.chars().take(40).collect();
		let start = Instant::now();
		let document = parsed(&text);
		let took = start.elapsed();
		assert!(took < Duration::from_secs(5), "{took:?} for {shown:?}");
		assert!(document.rows.len() <= MAX_ROWS + 1);
		for row in &document.rows {
			let length = row.text.len();
			assert!(
				length <= ROW_BYTES * 2 + '…'.len_utf8(),
				"{length} for {shown:?}"
			);
			assert_eq!(
				row.runs.iter().map(|run| run.len).sum::<usize>(),
				length,
				"{shown:?}"
			);
			assert!(row.x <= 400 && row.quotes.len() <= MAX_DEPTH);
			for link in row.runs.iter().filter_map(|run| run.style.link) {
				assert!(usize::from(link) < row.links.len());
			}
		}
	}
}

#[test]
fn a_cell_too_long_is_cut_between_characters() {
	for long in ["x", "ñ", "一", "🙂"] {
		for lacking in 0..12 {
			let first = long.repeat((ROW_BYTES * 2 - lacking) / long.len());
			let document = parsed(&format!("|a|b|c|\n|-|-|-|\n|{first}|`yz`|w|\n"));
			let row = document.rows.last().expect("the row");
			let Kind::Cells { cells, .. } = &row.kind else {
				panic!("a row of a table: {row:?}");
			};
			let shown: Vec<_> = cells
				.iter()
				.map(|cell| row.text.get(cell.clone()))
				.collect();
			assert!(
				shown.iter().all(Option::is_some),
				"{lacking} {long}: {cells:?}"
			);
			assert!(shown[0].is_some_and(|cell| cell.starts_with(long)));
			let is_cut = row.text.ends_with('…');
			let at_the_cut = shown.iter().flatten().filter(|cell| cell.ends_with('…'));
			assert_eq!(at_the_cut.count(), usize::from(is_cut), "{shown:?}");
		}
	}
}

#[test]
fn a_long_message_does_not_slow_down_as_it_grows() {
	let block = "Un párrafo con **algo** y `código`.\n\n- uno\n- dos\n\n```\nx = 1\n```\n\n";
	let mut text = block.repeat(2_800);
	assert!(text.len() > 180_000);
	let mut document = parsed(&text);
	let start = Instant::now();
	for _ in 0..200 {
		text.push_str("más texto que llega ");
		document.set(&text);
	}
	assert!(
		start.elapsed() < Duration::from_secs(2),
		"{:?}",
		start.elapsed()
	);
	assert!(document.settled.0 > text.len() - 5_000);
}
