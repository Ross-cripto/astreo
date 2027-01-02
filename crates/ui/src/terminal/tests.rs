use std::{cell::RefCell, rc::Rc};

use gpui::{Entity, TestAppContext, VisualTestContext};

use super::*;

/// One line, and the same link in all of it.
struct Line {
	text: String,
	cells: u16,
	url: &'static str,
}

impl TerminalPicture for Line {
	fn columns(&self) -> u16 {
		80
	}

	fn rows(&self) -> u16 {
		1
	}

	fn runs(&self, _: u16) -> impl Iterator<Item = TermRun<'_>> {
		[TermRun {
			cells: self.cells,
			text: &self.text,
			..TermRun::default()
		}]
		.into_iter()
	}

	fn cursor(&self) -> Option<TermCursor> {
		None
	}

	fn selection(&self) -> Option<TermSelection> {
		None
	}

	fn link_at(&self, _: u16, row: u16) -> Option<TermLink> {
		(row == 0).then(|| TermLink {
			url: self.url.into(),
			spans: vec![(0, 0, 4)],
		})
	}

	fn wants_mouse(&self) -> bool {
		false
	}
}

type Opened = Rc<RefCell<Vec<String>>>;

fn open(
	line: Line,
	cx: &mut TestAppContext,
) -> (Entity<TerminalView<Line>>, Opened, &mut VisualTestContext) {
	let (view, cx) = cx.add_window_view(TerminalView::new);
	let opened = Opened::default();
	let heard = opened.clone();
	cx.update(|_, cx| {
		cx.subscribe(&view, move |_, input: &TerminalInput, _| {
			if let TerminalInput::OpenLink(url) = input {
				heard.borrow_mut().push(url.clone());
			}
		})
		.detach();
	});
	view.update(cx, |view, cx| view.set_picture(line, cx));
	cx.run_until_parked();
	(view, opened, cx)
}

fn link(url: &'static str) -> Line {
	Line {
		text: "here".into(),
		cells: 4,
		url,
	}
}

#[gpui::test]
fn a_link_is_shown_before_it_opens(cx: &mut TestAppContext) {
	let (view, opened, cx) = open(link("https://bank.example@evil.example"), cx);
	let at = point(px(20.), px(20.));
	let keys = cx.update(|_, cx| Modifiers::secondary_key(cx));
	let shown = |cx: &VisualTestContext| {
		view.read_with(cx, |view, _| view.hovered.clone().map(|link| link.url))
	};
	cx.simulate_click(at, keys);
	assert!(opened.borrow().is_empty());
	assert_eq!(shown(cx).as_deref(), Some("https://evil.example/"));
	cx.simulate_click(at, keys);
	assert_eq!(*opened.borrow(), ["https://evil.example/"]);

	view.update(cx, |view, cx| {
		view.set_picture(link("https://other.example"), cx);
	});
	assert_eq!(shown(cx).as_deref(), Some("https://other.example/"));
	view.update(cx, |view, cx| {
		view.set_picture(link("file:///etc/passwd"), cx)
	});
	assert_eq!(shown(cx), None);
	cx.simulate_click(at, keys);
	cx.simulate_click(at, keys);
	assert_eq!(opened.borrow().len(), 1);
}

#[gpui::test]
fn a_screen_reader_is_told_what_the_terminal_says(cx: &mut TestAppContext) {
	let (view, _, cx) = open(link("https://example.com"), cx);
	cx.simulate_accessibility_activation();
	cx.run_until_parked();
	let told = |cx: &mut VisualTestContext| {
		cx.run_until_parked();
		cx.update(|window, _| window.debug_a11y_tree_json())
			.expect("there is a tree")
	};
	assert!(told(cx).contains("here"));
	view.update(cx, |view, cx| {
		let said = Line {
			text: "3 passed".into(),
			cells: 8,
			url: "",
		};
		view.set_picture(said, cx);
	});
	assert!(told(cx).contains("3 passed"));
}

#[test]
fn a_wide_character_with_a_mark_is_one() {
	let is_one = |text, cells| {
		is_one_per_cell(&TermRun {
			text,
			cells,
			..TermRun::default()
		})
	};
	assert!(is_one("ab", 2) && is_one("a", 1));
	assert!(!is_one("一", 2) && !is_one("一\u{301}", 2) && !is_one("e\u{301}", 1));
}

#[test]
fn marks_without_end_are_cut() {
	let text = format!("e{}", "\u{301}".repeat(200_000));
	assert_eq!(without_piled_marks(&text).chars().count(), MARKS);
	assert_eq!(without_piled_marks("e\u{301}"), "e\u{301}");
}
