//! The view in a window: laid out, painted and taken with the pointer.

use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext, div, point, px};

use super::*;
use crate::{ActiveTheme, TextExt};

struct Shell {
	markdown: Entity<Markdown>,
}

impl Render for Shell {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		div()
			.size_full()
			.sans()
			.text_color(cx.theme().text_1)
			.type_size(14., 21.)
			.child(self.markdown.clone())
	}
}

fn open<'a>(
	text: &str,
	cx: &'a mut TestAppContext,
) -> (Entity<Markdown>, &'a mut VisualTestContext) {
	let (window, cx) = cx.add_window_view(|_, cx| Shell {
		markdown: cx.new(|cx| Markdown::new("Copy", cx).open_files()),
	});
	let markdown = window.read_with(cx, |window, _| window.markdown.clone());
	markdown.update(cx, |markdown, cx| markdown.set_text(text, cx));
	cx.run_until_parked();
	(markdown, cx)
}

#[gpui::test]
fn only_what_grew_is_measured(cx: &mut TestAppContext) {
	let text = "Una línea.\n\n".repeat(2_000);
	let (markdown, cx) = open(&text, cx);
	let measured =
		|markdown: &Markdown| -> usize { markdown.arrangements.iter().map(|a| a.measured).sum() };
	let before = markdown.read_with(cx, |markdown, _| measured(markdown));
	assert_eq!(before, 2_000);
	markdown.update(cx, |markdown, cx| {
		markdown.set_text(&(text + "Y otra."), cx)
	});
	cx.run_until_parked();
	let after = markdown.read_with(cx, |markdown, _| measured(markdown));
	assert!(
		after - before <= 2,
		"{} rows measured again",
		after - before
	);
}

#[gpui::test]
fn another_theme_gives_its_colour_to_what_is_placed(cx: &mut TestAppContext) {
	let (markdown, cx) = open("Una línea.", cx);
	let shown = |markdown: &Markdown| {
		let arrangement = &markdown.arrangements[markdown.shown];
		(arrangement.look().color, arrangement.measured)
	};
	for appearance in [crate::Appearance::Light, crate::Appearance::Dark] {
		cx.update(|window, cx| crate::set_appearance(appearance, window, cx));
		cx.run_until_parked();
		let text = cx.update(|_, cx| cx.theme().text_1);
		assert_eq!(
			markdown.read_with(cx, |markdown, _| shown(markdown)),
			(text, 1)
		);
	}
}

#[gpui::test]
fn dragging_across_blocks_selects_and_copies(cx: &mut TestAppContext) {
	let (markdown, cx) = open("uno\n\n- dos\n- tres\n\n```\ncuatro\n```\n", cx);
	let start = point(px(0.), px(2.));
	let end = point(px(900.), px(600.));
	cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
	cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::default());
	cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
	let selected = markdown.read_with(cx, |markdown, _| markdown.selected_text());
	assert_eq!(selected, "uno\n\n- dos\n- tres\n\ncuatro");
}

#[gpui::test]
fn the_keys_reach_links_and_code(cx: &mut TestAppContext) {
	let (markdown, cx) = open("Mira src/a.rs:12\n\n```\nls\n```\n", cx);
	markdown.update(cx, |markdown, cx| {
		markdown.choose(1, cx);
		let file = markdown.target(markdown.chosen.unwrap()).unwrap();
		assert_eq!(file.shown(), "src/a.rs:12");
		markdown.choose(1, cx);
		assert_eq!(markdown.chosen, Some(Spot::Code(0)));
		markdown.activate(Spot::Code(0), cx);
	});
	let copied = cx.read_from_clipboard().and_then(|item| item.text());
	assert_eq!(copied.as_deref(), Some("ls"));
}

#[gpui::test]
fn hostile_texts_are_painted(cx: &mut TestAppContext) {
	let (markdown, cx) = open("", cx);
	for text in [
		"> ".repeat(5_000) + "x",
		"- ".repeat(5_000) + "x",
		"a".repeat(1 << 20),
		"שלום `abc` مرحبا **x** \u{200d}\u{200b}".repeat(500),
		format!("|{}\n|{}\n", "a|".repeat(12), "-|".repeat(12)),
		"| |\n|-|\n".into(),
		"#\n\n- \n\n```\n```\n\n> \n\n---".into(),
	] {
		markdown.update(cx, |markdown, cx| markdown.set_text(&text, cx));
		cx.run_until_parked();
		cx.simulate_mouse_down(
			point(px(5.), px(5.)),
			MouseButton::Left,
			Modifiers::default(),
		);
		cx.simulate_mouse_move(
			point(px(300.), px(900.)),
			MouseButton::Left,
			Modifiers::default(),
		);
		cx.simulate_mouse_up(
			point(px(300.), px(900.)),
			MouseButton::Left,
			Modifiers::default(),
		);
		markdown.read_with(cx, |markdown, _| markdown.selected_text());
	}
}

#[gpui::test]
fn a_screen_reader_reads_a_message(cx: &mut TestAppContext) {
	let (_, cx) = open("# Title\n\nSome **words**.\n\n1. one\n\n---\n", cx);
	cx.simulate_accessibility_activation();
	let tree = cx.update(|window, _| window.debug_a11y_tree_json());
	let tree = tree.expect("there is a tree");
	for told in ["Document", "Heading", "Title", "Some words.", "1. one"] {
		assert!(tree.contains(told), "{told} isn't in {tree}");
	}
}

#[gpui::test]
fn colours_stay_while_a_block_grows(cx: &mut TestAppContext) {
	let (markdown, cx) = open("```rust\nlet a", cx);
	markdown.update(cx, |markdown, cx| {
		let block = markdown.code_blocks().remove(0);
		assert_eq!((&*block.language, block.closed), ("rust", false));
		markdown.highlight(
			0,
			block.text,
			vec![(0..3, Token::Keyword), (1..99, Token::Type)],
			cx,
		);
		markdown.set_text("```rust\nlet a = 1;", cx);
		assert_eq!(markdown.row_tokens(0), [(0..3, Token::Keyword)]);
		markdown.set_text("otra cosa", cx);
		assert!(markdown.row_tokens(0).is_empty());
	});
}

#[gpui::test]
fn code_is_coloured_as_it_arrives(cx: &mut TestAppContext) {
	fn colors(language: &str, text: &str) -> Vec<(Range<usize>, Token)> {
		assert_eq!(language, "rust");
		vec![(0..text.len(), Token::Keyword)]
	}
	let (markdown, cx) = open("", cx);
	markdown.update(cx, |markdown, cx| {
		markdown.colors = Some(colors);
		markdown.set_text("```rust\nlet", cx);
		markdown.set_text("```rust\nlet a\n```\n\n```\nplain\n```\n\n```rust\nfn", cx);
	});
	cx.run_until_parked();
	markdown.read_with(cx, |markdown, _| {
		let rows = 0..markdown.document.rows.len();
		let colored: Vec<_> = rows.flat_map(|row| markdown.row_tokens(row)).collect();
		assert_eq!(colored, [(0..5, Token::Keyword), (0..2, Token::Keyword)]);
	});
}
