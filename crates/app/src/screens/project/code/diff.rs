//! What changed in a file, in one column or with how it was beside how it is.

use std::sync::Arc;

use astreo_engine::{LineChange, Row, browse::CodeFile};
use astreo_ui::{
	ActiveTheme, CodeRow, CodeShape, CodeView, CodeViewEvent, IconName, TextExt, icon,
};
use gpui::{
	AnyElement, App, Context, Entity, FocusHandle, Focusable, Render, Role, SharedString,
	Subscription, WeakEntity, Window, div, prelude::*, px,
};

use crate::{look, text};

/// A fold with the air around it.
const FOLD: f32 = 32.;

pub struct DiffView {
	file: Arc<CodeFile>,
	/// Those of the file, with the folds the person opened changed for their lines.
	rows: Arc<Vec<Row>>,
	one: Entity<CodeView>,
	/// How it was and how it is.
	two: [Entity<CodeView>; 2],
	in_two: bool,
	_subscriptions: [Subscription; 2],
}

/// The same place in both columns. One of them can have nothing there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Pair {
	old: Option<Side>,
	new: Option<Side>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Side {
	row: usize,
	number: u32,
}

impl Focusable for DiffView {
	fn focus_handle(&self, cx: &App) -> FocusHandle {
		let view = if self.in_two { &self.two[1] } else { &self.one };
		view.focus_handle(cx)
	}
}

impl DiffView {
	pub fn new(file: Arc<CodeFile>, cx: &mut Context<Self>) -> Self {
		let name = SharedString::from(file.path.clone());
		let mut view = || cx.new(|cx| CodeView::new(CodeShape::Change, name.clone(), cx));
		let (one, two) = (view(), [view(), view()]);
		let follow = |from: usize, to: usize, cx: &mut Context<Self>| {
			cx.subscribe(&two[from], move |this, from, event, cx| {
				if let CodeViewEvent::Scrolled = event {
					let y = from.read(cx).scroll_offset();
					this.two[to].update(cx, |to, cx| to.set_scroll_offset(y, cx));
				}
			})
		};
		let subscriptions = [follow(0, 1, cx), follow(1, 0, cx)];
		let mut this = Self {
			rows: Arc::new(file.rows.clone()),
			file,
			one,
			two,
			in_two: false,
			_subscriptions: subscriptions,
		};
		this.fill(cx);
		this
	}

	/// Shows another one, or the same one as it is now.
	pub fn set_file(&mut self, file: Arc<CodeFile>, cx: &mut Context<Self>) {
		if Arc::ptr_eq(&file, &self.file) {
			return;
		}
		let (other, same) = (file.path != self.file.path, file.rows == self.file.rows);
		self.file = file;
		if !same || other {
			self.rows = Arc::new(self.file.rows.clone());
		}
		if other {
			self.reset(cx);
		}
		self.fill(cx);
	}

	/// Goes back to the first line.
	pub fn reset(&self, cx: &mut Context<Self>) {
		for view in self.views() {
			view.update(cx, |view, cx| view.reset(cx));
		}
	}

	/// Leaves room under the last line.
	pub fn set_below(&self, height: f32, cx: &mut Context<Self>) {
		for view in self.views() {
			view.update(cx, |view, cx| view.set_below(height, cx));
		}
	}

	fn views(&self) -> [&Entity<CodeView>; 3] {
		[&self.one, &self.two[0], &self.two[1]]
	}

	pub fn set_in_two(&mut self, in_two: bool, cx: &mut Context<Self>) {
		self.in_two = in_two;
		self.fill(cx);
	}

	fn open(&mut self, fold: usize, cx: &mut Context<Self>) {
		let behind = self.file.behind(&self.rows, fold);
		if !behind.is_empty() {
			Arc::make_mut(&mut self.rows).splice(fold..=fold, behind);
			self.fill(cx);
		}
	}

	fn fill(&mut self, cx: &mut Context<Self>) {
		let this = cx.weak_entity();
		let rows = self.rows.clone();
		let can_open = !self.file.lines().is_empty();
		let numbers = rows.iter().filter_map(|row| match row {
			Row::Line(line) => Some(line.number as usize),
			Row::Fold { .. } => None,
		});
		let highest = numbers.max().unwrap_or(0);
		for view in self.views() {
			view.update(cx, |view, cx| view.set_highest(highest, cx));
		}
		if !self.in_two {
			let folds: Vec<_> = (0..rows.len()).filter(|row| is_fold(&rows[*row])).collect();
			self.one.update(cx, |view, cx| {
				let lines = rows.clone();
				view.set_rows(rows.len(), move |row| line(&lines[row], None), cx);
				let make = folder(rows, move |row| row, can_open.then_some(this), true);
				view.set_folds(folds, FOLD, make, cx);
			});
			return cx.notify();
		}
		let pairs: Arc<[Pair]> = pairs(&rows).into();
		let folds: Vec<_> = pairs
			.iter()
			.enumerate()
			.filter(|(_, pair)| pair.new.is_some_and(|side| is_fold(&rows[side.row])))
			.map(|(at, _)| at)
			.collect();
		for (at, view) in self.two.iter().enumerate() {
			let (lines, sides, places) = (rows.clone(), pairs.clone(), pairs.clone());
			let make = folder(
				rows.clone(),
				move |at| places[at].new.map_or(0, |side| side.row),
				can_open.then_some(this.clone()),
				at == 0,
			);
			view.update(cx, |view, cx| {
				let side = move |row: usize| {
					let pair = sides[row];
					let side = if at == 0 { pair.old } else { pair.new };
					side.map_or_else(CodeRow::default, |side| {
						line(&lines[side.row], Some(side.number))
					})
				};
				view.set_rows(pairs.len(), side, cx);
				view.set_folds(folds.clone(), FOLD, make, cx);
			});
		}
		cx.notify();
	}
}

fn is_fold(row: &Row) -> bool {
	matches!(row, Row::Fold { .. })
}

fn line(row: &Row, number: Option<u32>) -> CodeRow {
	let Row::Line(line) = row else {
		return CodeRow::default();
	};
	let (text, tokens) = look::code(&line.code);
	CodeRow {
		number: number.or(Some(line.number)),
		text,
		tokens,
		change: match line.change {
			LineChange::Same => astreo_ui::LineChange::Same,
			LineChange::Added => astreo_ui::LineChange::Added,
			LineChange::Removed => astreo_ui::LineChange::Removed,
		},
		words: line.words.clone(),
		bar: None,
	}
}

/// Puts what was beside what is. Lines that changed together go one next to the other.
fn pairs(rows: &[Row]) -> Vec<Pair> {
	let mut pairs: Vec<Pair> = Vec::with_capacity(rows.len());
	// How many lines more there are now than before, up to here.
	let (mut added, mut removed) = (0u32, 0u32);
	// Where the run of changed lines goes on, for each side.
	let (mut old, mut new) = (0, 0);
	let mut was_added = false;
	for (row, content) in rows.iter().enumerate() {
		let change = match content {
			Row::Line(line) => line.change,
			Row::Fold { .. } => LineChange::Same,
		};
		let number = match content {
			Row::Line(line) => line.number,
			Row::Fold { .. } => 0,
		};
		let side = Side { row, number };
		// What was taken away after something was added is another change.
		if change == LineChange::Same || (change == LineChange::Removed && was_added) {
			(old, new) = (pairs.len(), pairs.len());
		}
		was_added = change == LineChange::Added;
		match change {
			LineChange::Same => {
				let before = (number + removed).saturating_sub(added);
				pairs.push(Pair {
					old: Some(Side {
						row,
						number: before,
					}),
					new: Some(side),
				});
				(old, new) = (pairs.len(), pairs.len());
			}
			LineChange::Removed => {
				removed += 1;
				if old == pairs.len() {
					pairs.push(Pair::default());
				}
				pairs[old].old = Some(side);
				old += 1;
			}
			LineChange::Added => {
				added += 1;
				if new == pairs.len() {
					pairs.push(Pair::default());
				}
				pairs[new].new = Some(side);
				new += 1;
			}
		}
	}
	pairs
}

/// What goes where lines are folded. `row_of` gives the row of the fold from its place in the view.
fn folder(
	rows: Arc<Vec<Row>>,
	row_of: impl Fn(usize) -> usize,
	opens: Option<WeakEntity<DiffView>>,
	has_words: bool,
) -> impl Fn(usize, &mut Window, &mut App) -> AnyElement {
	move |at, _, cx| {
		let row = row_of(at);
		let Some(Row::Fold { count, inside }) = rows.get(row) else {
			return div().into_any_element();
		};
		let theme = cx.theme();
		let bar = div()
			.id(("fold", row))
			.my(px(3.))
			.h(px(26.))
			.w_full()
			.flex()
			.items_center()
			.pr(px(12.))
			.bg(theme.fill_1)
			.sans()
			.type_size(12., 26.)
			.text_color(theme.text_3)
			.when(has_words, |bar| {
				bar.child(
					div()
						.flex_none()
						.w(px(68.))
						.h(px(26.))
						.pl(px(16.))
						.flex()
						.items_center()
						.justify_center()
						.when(opens.is_some(), |cell| {
							cell.child(icon(IconName::Unfold).size(13.))
						}),
				)
				.child(div().flex_none().child(text::task::same_lines(*count, cx)))
				.child(
					div()
						.ml_auto()
						.pl(px(16.))
						.min_w_0()
						.truncate()
						.child(inside.clone()),
				)
			});
		let Some(opens) = opens.clone() else {
			return bar.into_any_element();
		};
		let (ground, ink) = (theme.fill_2, theme.text_1);
		bar.role(Role::Button)
			.aria_label(text::code::show_lines(*count, cx))
			.tab_index(0)
			.hover(move |style| style.bg(ground).text_color(ink))
			.focus_visible(move |style| style.bg(ground).text_color(ink))
			.on_click(move |_, _, cx| {
				opens.update(cx, |this, cx| this.open(row, cx)).ok();
			})
			.into_any_element()
	}
}

impl Render for DiffView {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let line = cx.theme().line_1;
		let views = div().size_full().flex();
		if !self.in_two {
			return views.child(self.one.clone());
		}
		let [old, new] = self.two.clone();
		views
			.child(div().flex_1().min_w_0().h_full().child(old))
			.child(
				div()
					.flex_1()
					.min_w_0()
					.h_full()
					.border_l_1()
					.border_color(line)
					.child(new),
			)
	}
}

#[cfg(test)]
mod tests {
	use astreo_engine::{CodeText, RowLine};

	use super::*;

	/// «1» is a line that is the same, «+1» one that is new and «-1» one that was.
	fn rows(written: &str) -> Vec<Row> {
		let row = |word: &str| {
			let change = match word.as_bytes()[0] {
				b'+' => LineChange::Added,
				b'-' => LineChange::Removed,
				b'.' => {
					return Row::Fold {
						count: word.len(),
						inside: String::new(),
					};
				}
				_ => LineChange::Same,
			};
			Row::Line(RowLine {
				number: word.trim_start_matches(['+', '-']).parse().unwrap(),
				change,
				code: CodeText::default(),
				words: Vec::new(),
			})
		};
		written.split_whitespace().map(row).collect()
	}

	fn sides(written: &str) -> String {
		let side = |side: Option<Side>| side.map_or("_".into(), |side| side.number.to_string());
		let pairs = pairs(&rows(written));
		let pairs = pairs
			.iter()
			.map(|pair| format!("{}|{}", side(pair.old), side(pair.new)));
		pairs.collect::<Vec<_>>().join(" ")
	}

	#[test]
	fn what_changed_together_goes_side_by_side() {
		assert_eq!(sides("1 -2 +2 3"), "1|1 2|2 3|3");
		assert_eq!(sides("-1 -2 +1 +2 +3 4"), "1|1 2|2 _|3 3|4");
		assert_eq!(sides("-1 +1 -2 +2 3"), "1|1 2|2 3|3");
		assert_eq!(sides("+1 +2 -1 +3 4"), "_|1 _|2 1|3 2|4");
		assert_eq!(sides("-1 -2 1 +2"), "1|_ 2|_ 3|1 _|2");
	}

	#[test]
	fn the_numbers_go_on_after_a_fold() {
		assert_eq!(sides("+1 ... 5 -5 6"), "_|1 0|0 4|5 5|_ 6|6");
	}
}
