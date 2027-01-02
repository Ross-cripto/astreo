//! How the page of the changes is drawn.

use std::sync::Arc;

use astreo_engine::{
	Fate, FileChange, LineChange, Note, Question, ReviewCommand, Row, RowLine, Standing, Unshown,
};
use astreo_ui::{
	ActiveTheme, ButtonKind, HintAlign, HintSide, IconName, TextExt, agent_mark, button,
	code_height, code_letter, code_line, counts, file_path, float, hint, icon, icon_button,
	inline_code, note, piece, rich, tick,
};
use gpui::{
	AnyElement, App, Context, Div, ElementId, MouseButton, Render, Role, ScrollEvent, Window, div,
	list, prelude::*, px,
};

use super::{ChangesView, Place, answers, page::Item};
use crate::{
	actions::{
		CHANGES, CommentLine, FindInChanges, LeaveChanges, MarkRead, NextFile, NextLine,
		PickNextLine, PickPreviousLine, PreviousFile, PreviousLine, SendComments,
	},
	keys, look,
	screens::task::write,
	text::{reaching, review, task as text},
};

/// How much wider the column of now is than the one of before.
const NOW: f32 = 1.15;
/// What a line has before its code.
const MARGIN: f32 = 72.;

impl ChangesView {
	fn bar(&self, cx: &mut Context<Self>) -> Option<Div> {
		let index = self.file_in_sight();
		let file = self.changes.files.get(index)?;
		let step = |id: &'static str, glyph, name: &'static str| {
			icon_button(id, glyph, name)
				.size(if self.wide { 26. } else { 24. }, 13.)
				.radius(6.)
				.hint(HintSide::Below, HintAlign::Right)
		};
		let tools = div().ml_auto().flex().items_center().gap(px(2.));
		let tools = if self.wide {
			let (split, name) = if self.split {
				(false, review::one_column(cx))
			} else {
				(true, review::two_columns(cx))
			};
			tools
				.child(
					step("search", IconName::Search, review::search_changes(cx))
						.key(keys::name(&FindInChanges, cx))
						.on_click(cx.listener(|this, _, window, cx| this.open_search(window, cx))),
				)
				.child(
					step("columns", IconName::Columns, name)
						.size(26., 14.)
						.on_click(cx.listener(move |this, _, _, cx| this.set_split(split, cx))),
				)
				.child(self.read_box("mark-read".into(), index, true, cx))
		} else {
			tools
				.child(self.read_box("mark-read".into(), index, true, cx))
				.child(
					step("previous", IconName::ChevronLeft, text::previous_file(cx))
						.on_click(cx.listener(|this, _, _, cx| this.go_by(-1, cx))),
				)
				.child(
					step("next", IconName::ChevronRight, text::next_file(cx))
						.on_click(cx.listener(|this, _, _, cx| this.go_by(1, cx))),
				)
		};
		Some(self.file_bar(file, cx).child(tools))
	}

	fn file_bar(&self, file: &FileChange, cx: &App) -> Div {
		let theme = cx.theme();
		let (folder, name) = file.split_path();
		let bar = div()
			.flex_none()
			.flex()
			.items_center()
			.gap(px(8.))
			.border_b_1()
			.border_color(theme.line_1)
			.sans()
			.type_size(13., 16.);
		let bar = if self.wide {
			bar.h(px(37.))
				.pl(px(14.))
				.pr(px(8.))
				.child(icon(IconName::File).size(13.).color(theme.text_3))
		} else {
			bar.h(px(35.)).pl(px(12.)).pr(px(6.))
		};
		bar.child(file_path(folder, name, cx))
			.child(counts(file.added, file.removed, cx))
	}

	/// Where a file is ticked as read. `here` is for the one in sight, which has a key.
	fn read_box(
		&self,
		id: ElementId,
		file: usize,
		here: bool,
		cx: &mut Context<Self>,
	) -> impl IntoElement + use<> {
		let read = self.changes.files[file].read;
		hint(id.clone(), text::mark_read(cx))
			.align(if self.wide {
				HintAlign::Right
			} else {
				HintAlign::Center
			})
			.when(here, |hint| hint.key(keys::name(&MarkRead, cx)))
			.child(
				div()
					.id(id)
					.role(Role::CheckBox)
					.aria_label(text::mark_read(cx))
					.tab_index(0)
					.flex()
					.items_center()
					.justify_center()
					.size(px(26.))
					.rounded(px(6.))
					.hover(|style| style.bg(cx.theme().fill_1))
					.focus_visible(|style| style.bg(cx.theme().fill_1))
					.child(tick(read, 16., cx))
					.on_click(cx.listener(move |this, _, _, cx| this.toggle_read(file, cx))),
			)
	}

	fn item(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
		let Some(item) = self.items.get(index).copied() else {
			return div().into_any_element();
		};
		let changes = self.changes.clone();
		match item {
			Item::Space { height } => {
				let space = || div().h(px(f32::from(height)));
				if self.is_split() {
					columns(space(), space(), cx)
				} else {
					space()
				}
			}
			Item::End => div().h(self.room_below),
			Item::Head { file } => {
				let bar = self.file_bar(&changes.files[file], cx).border_t_1();
				if self.wide {
					let read = self.read_box(("mark-read", file).into(), file, false, cx);
					bar.h(px(38.)).child(div().ml_auto().child(read))
				} else {
					bar.h(px(36.))
				}
			}
			Item::Told { file } => told(&changes.files[file], cx),
			Item::Row { file, row } => match &changes.files[file].rows[row] {
				Row::Line(line) => self.line((file, row), line, None, &changes.files[file], cx),
				Row::Fold { count, inside } => self.fold((file, row), *count, inside, cx),
			},
			Item::Pair { file, before, now } => {
				let change = &changes.files[file];
				let mut side = |row: Option<usize>, before: bool| {
					let blank = || div().h(code_height(20.)).bg(cx.theme().fill_1);
					let Some(row) = row else {
						return blank();
					};
					let Row::Line(line) = &change.rows[row] else {
						return blank();
					};
					let same = line.change == LineChange::Same;
					let old = (before && same)
						.then(|| self.numbers[file][row].old)
						.flatten();
					self.line((file, row), line, old, change, cx)
				};
				let (before, now) = (side(before, true), side(now, false));
				columns(before, now, cx)
			}
			Item::Question { .. } => match self.question.clone() {
				Some(question) => {
					let question = self.asked(&question, cx);
					self.beside(question, false, cx)
				}
				None => div(),
			},
			Item::Note { note, before, .. } => {
				let found = self.review.notes.iter().find(|other| other.id == note);
				match found.cloned() {
					Some(found) => {
						let drawn = self.note(&found, cx);
						self.beside(drawn, before, cx)
					}
					None => div(),
				}
			}
			Item::Draft { before, .. } => {
				let draft = self.draft(cx);
				self.beside(draft, before, cx)
			}
		}
		.into_any_element()
	}

	/// Puts what is said in the column of its lines.
	fn beside(&self, said: Div, before: bool, cx: &App) -> Div {
		if !self.is_split() {
			return said;
		}
		let blank = div().absolute().inset_0().bg(cx.theme().fill_1);
		if before {
			columns(said, blank, cx)
		} else {
			columns(blank, said, cx)
		}
	}

	/// `old` is the number of a line that did not change, where it is shown as it was before.
	fn line(
		&self,
		place: Place,
		line: &RowLine,
		old: Option<u32>,
		file: &FileChange,
		cx: &mut Context<Self>,
	) -> Div {
		let theme = cx.theme();
		let (mut code, tokens) = look::code(&line.code);
		let change = match line.change {
			LineChange::Same => astreo_ui::LineChange::Same,
			LineChange::Added => astreo_ui::LineChange::Added,
			LineChange::Removed => astreo_ui::LineChange::Removed,
		};
		let found = self.found_in(place, &line.code.text, cx);
		let is_marked = !(tokens.is_empty() && line.words.is_empty() && found.is_empty());
		if !is_marked && code.trim().is_empty() {
			code = depth(file, place.1).into();
		}
		// It is written on where it is shown as it is now.
		let is_now = old.is_none();
		let pointed = self.pointed == Some(place) && is_now;
		let plus = pointed.then(|| {
			let name = review::comment_line(line.number, cx);
			hint("comment-line", name.clone())
				.key(keys::name(&CommentLine, cx))
				.side(HintSide::Above)
				.align(HintAlign::Left)
				.child(
					div()
						.id("comment-line-button")
						.role(Role::Button)
						.aria_label(name)
						.flex()
						.items_center()
						.justify_center()
						.size(px(20.))
						.rounded(px(5.))
						.bg(theme.accent_fill)
						.child(icon(IconName::Plus).size(12.).color(gpui::white())),
				)
		});
		div()
			.relative()
			.child(
				code_line(old.unwrap_or(line.number), code, tokens)
					.change(change, line.words.clone())
					.found(found)
					.slid(self.slide.by())
					.lit(is_now && self.is_lit(place, file))
					.height(if self.is_split() { 20. } else { 21. }),
			)
			.on_mouse_move(cx.listener(move |this, _, _, cx| this.point(place, cx)))
			.child(
				// The margin of the line, where a note starts.
				div()
					.absolute()
					.left_0()
					.top_0()
					.h_full()
					.w(px(64.))
					.cursor_pointer()
					.on_mouse_down(
						MouseButton::Left,
						cx.listener(move |this, _, _, cx| this.pick(place, true, cx)),
					)
					.children(plus.map(|plus| div().absolute().left(px(44.)).top_0().child(plus))),
			)
	}

	fn fold(&self, (file, row): Place, count: usize, inside: &str, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let line = div()
			.id(("fold", file * 100_000 + row))
			.flex()
			.items_center()
			.h(px(26.))
			.pr(px(12.))
			.bg(theme.fill_1)
			.sans()
			.type_size(12., 26.)
			.text_color(theme.text_3)
			.child(
				div()
					.flex_none()
					.w(px(68.))
					.pl(px(16.))
					.flex()
					.justify_center()
					.child(icon(IconName::Unfold).size(13.)),
			)
			.child(text::same_lines(count, cx))
			.child(
				div()
					.ml_auto()
					.min_w_0()
					.truncate()
					.when(self.wide, |inside| inside.invisible())
					.child(inside.to_owned()),
			);
		let can_open = self.review.copy.is_some();
		div().py(px(3.)).child(line.when(can_open, |line| {
			line.role(Role::Button)
				.aria_label(review::show_same(count, cx))
				.tab_index(0)
				.cursor_pointer()
				.hover(|style| style.bg(theme.fill_2).text_color(theme.text_2))
				.focus_visible(|style| style.bg(theme.fill_2).text_color(theme.text_2))
				.on_click(cx.listener(move |this, _, window, cx| {
					let change = &this.changes.files[file];
					if let Some(line) = this.numbers[file][row].new {
						let path = change.path.clone();
						let open = ReviewCommand::OpenFold { path, line };
						this.send_from_here(open, window, cx);
					}
				}))
		}))
	}

	fn mark(&self, cx: &App) -> AnyElement {
		let world = &self.state.read(cx).world;
		let agent = world
			.task(self.task)
			.map(|task| task.agent)
			.unwrap_or_default();
		agent_mark(look::mark(agent), 15., false, cx).into_any_element()
	}

	fn asked(&self, question: &Question, cx: &Context<Self>) -> Div {
		let world = &self.state.read(cx).world;
		let agent = world
			.task(self.task)
			.map(|task| task.agent)
			.unwrap_or_default();
		let words = rich([
			piece(look::agent_name(agent)).weight(600.).gap(7.),
			piece(reaching::asks_in_line(
				&question.text,
				question.reaching.as_ref(),
				cx,
			)),
		]);
		note(self.mark(cx), cx)
			.child(div().mb(px(9.)).max_w(px(520.)).text_pretty().child(words))
			.child(answers(self.task, question, &self.state, cx))
	}

	fn note(&self, written: &Note, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let id = written.id;
		let writing = self
			.writing
			.as_ref()
			.filter(|writing| writing.old == Some(id));
		if let Some(writing) = writing {
			return self.written(writing, review::save(cx), cx);
		}
		let small = |name: &'static str, glyph, label: &'static str| {
			icon_button((name, id.0 as usize), glyph, label)
				.size(26., 13.)
				.radius(6.)
				.hint(HintSide::Above, HintAlign::Right)
		};
		let gone = written.standing == Standing::Gone;
		let code = written
			.lines
			.first()
			.map(|line| line.code.trim().to_owned());
		note(self.mark(cx), cx).group("note").child(
			div()
				.flex()
				.items_start()
				.gap(px(14.))
				.child(
					div()
						.flex_1()
						.min_w_0()
						.max_w(px(420.))
						.when(gone, |said| {
							said.child(
								div()
									.flex()
									.items_center()
									.gap(px(8.))
									.mb(px(4.))
									.small()
									.text_color(theme.text_2)
									.children(code.filter(|code| !code.is_empty()).map(|code| {
										inline_code(code, 12., cx).min_w_0().truncate()
									}))
									.child(div().flex_none().child(review::lines_gone(cx))),
							)
						})
						.child(div().text_pretty().child(written.text.clone()))
						.children(self.answer(id, cx)),
				)
				.child(
					div()
						.ml_auto()
						.flex_none()
						.flex()
						.items_center()
						.gap(px(2.))
						.mt(px(-3.))
						// What was sent asks for nothing, so its buttons wait for the pointer.
						.when(written.sent, |tail| {
							tail.opacity(0.)
								.group_hover("note", |style| style.opacity(1.))
						})
						.when(!written.sent, |tail| {
							tail.child(
								div()
									.mr(px(6.))
									.small()
									.text_color(theme.text_2)
									.child(review::not_sent(cx)),
							)
						})
						// What was answered is not said again, it is written under.
						.child(match written.answer {
							Some(_) => {
								let reply =
									small("reply-note", IconName::Comment, review::reply(cx))
										.on_click(cx.listener(move |this, _, window, cx| {
											this.write_back(id, window, cx)
										}));
								let place = div().debug_selector(|| "reply-note".into());
								place.child(reply).into_any_element()
							}
							None => small("change-note", IconName::Pencil, review::change(cx))
								.on_click(cx.listener(move |this, _, window, cx| {
									this.change(id, window, cx)
								}))
								.into_any_element(),
						})
						.child(
							small("remove-note", IconName::Close, review::remove(cx)).on_click(
								cx.listener(move |this, _, window, cx| {
									this.send_from_here(ReviewCommand::RemoveNote(id), window, cx);
								}),
							),
						),
				),
		)
	}

	fn draft(&self, cx: &mut Context<Self>) -> Div {
		match &self.writing {
			Some(writing) => self.written(writing, review::add(cx), cx),
			None => div(),
		}
	}

	/// A note while it is being written.
	fn written(&self, writing: &super::Writing, done: &'static str, cx: &mut Context<Self>) -> Div {
		let keep = cx.listener(|this, _, window, cx| this.keep_writing(window, cx));
		let stop = cx.listener(|this, _, window, cx| this.stop_writing(window, cx));
		let mark = self.mark(cx);
		note(mark, cx).child(div().mt(px(-2.)).max_w(px(560.)).child(write::writing(
			&writing.field,
			done,
			keep,
			stop,
			cx,
		)))
	}

	/// How many notes wait to be sent, over the page.
	fn pending(&self, cx: &mut Context<Self>) -> Option<Div> {
		let count = self.to_send();
		(count > 0).then(|| {
			float(cx)
				.absolute()
				.right(px(16.))
				.bottom(px(16.))
				.occlude()
				.flex()
				.items_center()
				.gap(px(12.))
				.h(px(40.))
				.pl(px(14.))
				.pr(px(6.))
				.rounded(px(12.))
				.sans()
				.type_size(13., 16.)
				.child(
					div()
						.id("notes-to-send")
						.aria_label(review::comments_to_send(count, cx))
						.flex()
						.items_center()
						.gap(px(6.))
						.weight(500.)
						.child(icon(IconName::Comment).size(14.).color(cx.theme().text_2))
						.child(count.to_string()),
				)
				.child(
					button("send-notes", review::send(cx))
						.kind(ButtonKind::Main)
						.height(28.)
						.key(keys::name(&SendComments, cx))
						.on_click(cx.listener(|this, _, window, cx| this.send_notes(window, cx))),
				)
		})
	}
}

impl Render for ChangesView {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		self.leave_room_below();
		let width = self.list.viewport_bounds().size.width;
		// The same for the two columns, as they move together.
		let column = if self.is_split() {
			width / (1. + NOW)
		} else {
			width
		};
		self.slide
			.fit(code_letter(window, cx), column - px(MARGIN + 12.));
		let page = div()
			.relative()
			.flex_1()
			.min_w_0()
			.h_full()
			.flex()
			.flex_col()
			.children(self.bar(cx))
			.child(
				div()
					.relative()
					.flex_1()
					.min_h_0()
					.child(
						list(
							self.list.clone(),
							cx.processor(|this, index, _, cx| {
								div()
									.w_full()
									.child(this.item(index, cx))
									.into_any_element()
							}),
						)
						.size_full(),
					)
					.on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
						let moved = event.delta.pixel_delta(px(20.));
						if moved.x.abs() > moved.y.abs() {
							this.slide.to(this.slide.by() - moved.x);
							cx.notify();
						}
					}))
					.children(self.search_bar(cx)),
			)
			.children(self.pending(cx));
		div()
			.id("changes")
			.key_context(CHANGES)
			.track_focus(&self.focus)
			.size_full()
			.flex()
			.on_hover(cx.listener(|this, inside: &bool, _, cx| {
				if !inside && this.pointed.take().is_some() {
					cx.notify();
				}
			}))
			.on_mouse_up(
				MouseButton::Left,
				cx.listener(|this, _, window, cx| this.let_go(window, cx)),
			)
			.on_mouse_up_out(
				MouseButton::Left,
				cx.listener(|this, _, window, cx| this.let_go(window, cx)),
			)
			.on_action(cx.listener(|this, _: &NextFile, _, cx| this.go_by(1, cx)))
			.on_action(cx.listener(|this, _: &PreviousFile, _, cx| this.go_by(-1, cx)))
			.on_action(cx.listener(|this, _: &MarkRead, _, cx| {
				this.toggle_read(this.file_in_sight(), cx);
			}))
			.on_action(cx.listener(|this, _: &NextLine, _, cx| this.step(true, false, cx)))
			.on_action(cx.listener(|this, _: &PreviousLine, _, cx| this.step(false, false, cx)))
			.on_action(cx.listener(|this, _: &PickNextLine, _, cx| this.step(true, true, cx)))
			.on_action(cx.listener(|this, _: &PickPreviousLine, _, cx| this.step(false, true, cx)))
			.on_action(cx.listener(|this, _: &CommentLine, window, cx| this.comment(window, cx)))
			.on_action(cx.listener(|this, _: &FindInChanges, window, cx| {
				this.open_search(window, cx);
			}))
			.on_action(cx.listener(|this, _: &SendComments, window, cx| {
				this.send_notes(window, cx);
			}))
			.on_action(cx.listener(|this, _: &LeaveChanges, window, cx| {
				if !this.leave(window, cx) {
					cx.propagate();
				}
			}))
			.when(self.wide, |view| view.child(self.files(cx)))
			.child(page)
	}
}

/// What was there before and what is there now.
fn columns(before: Div, now: Div, cx: &App) -> Div {
	div()
		.flex()
		.child(
			div()
				.relative()
				.flex_basis(px(0.))
				.flex_grow(1.)
				.min_w_0()
				.border_r_1()
				.border_color(cx.theme().line_1)
				.child(before),
		)
		.child(
			div()
				.relative()
				.flex_basis(px(0.))
				.flex_grow(NOW)
				.min_w_0()
				.child(now),
		)
}

/// What a line without code would start with: as the shallowest of the lines around it, so the
/// guides of its block go on.
fn depth(file: &FileChange, row: usize) -> String {
	let code = |row: &Row| match row {
		Row::Line(line) => Some(line.code.text.clone()),
		Row::Fold { .. } => None,
	};
	let deep = |code: Arc<str>| {
		let said = code.trim_start();
		(!said.is_empty()).then(|| code[..code.len() - said.len()].to_owned())
	};
	let before = file.rows[..row].iter().rev().map_while(code).find_map(deep);
	let after = file.rows[row + 1..].iter().map_while(code).find_map(deep);
	before
		.zip(after)
		.map_or_else(String::new, |(before, after)| {
			if before.len() < after.len() {
				before
			} else {
				after
			}
		})
}

/// What there is to say of a file besides its lines.
fn told(file: &FileChange, cx: &App) -> Div {
	let fate = match &file.fate {
		Fate::Removed => Some(review::was_deleted(cx).to_owned()),
		Fate::Renamed { from } => Some(review::came_from(from, cx)),
		Fate::Modified | Fate::Added => None,
	};
	let unshown = file.unshown.map(|why| {
		match why {
			Unshown::Binary => review::binary(cx),
			Unshown::TooLarge => review::too_large(cx),
			Unshown::TooMany => review::too_many(cx),
			Unshown::Repository => review::repository(cx),
			Unshown::Closed => review::closed(cx),
		}
		.to_owned()
	});
	div()
		.px(px(14.))
		.pt(px(10.))
		.pb(px(6.))
		.sans()
		.type_size(13., 18.)
		.text_color(cx.theme().text_3)
		.children(
			fate.into_iter()
				.chain(unshown)
				.map(|said| div().truncate().child(said)),
		)
}
