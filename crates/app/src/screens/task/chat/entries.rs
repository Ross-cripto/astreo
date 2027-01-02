//! Each piece of the conversation, as it is drawn.

use std::path::PathBuf;

use astreo_engine::{
	Called, Entry, Preview, Question, Said, Sent, Step, TaskState, Work, Written, agent::Doing,
};
use astreo_ui::{
	ActiveTheme, BotColor, HintAlign, HintSide, IconName, Markdown, MarkdownEvent, TextExt, Tone,
	bot, card, chip, code_text, counts, done_ring, file_path, icon, icon_button, inline_code,
	mention_text,
};
use gpui::{
	AnyElement, App, Background, Context, Div, ElementId, Pixels, Role, div, img,
	linear_color_stop, linear_gradient, prelude::*, px, relative, rgb,
};

use super::super::{changes::answers, live, remembered::remembered, result::result};
use super::{Chat, ChatEvent};
use crate::{
	bring::mention,
	far, look,
	screens::project::harness::pieces::made,
	text::{agents, board as words, reaching, review, task as text, time},
};

impl Chat {
	pub(super) fn entry(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
		let decided_at = self.decided_at(cx);
		let plan_ends = decided_at.is_none() && self.plan.read(cx).plan().is_some();
		let Some(entry) = self.conversation.entries.get(index).cloned() else {
			return if plan_ends {
				self.row(index, true, self.plan.clone().into_any_element())
			} else {
				div().into_any_element()
			};
		};
		let content = match &*entry {
			Entry::Person { text } => {
				let review = self.state.read(cx).review(self.task);
				let said = match text.as_text().and_then(|text| review.sent.get(text)) {
					Some(sent) => self.sent(index, sent, cx),
					None => bubble(text, self.is_framed, cx),
				};
				let plan = (decided_at == Some(index)).then(|| self.plan.clone());
				div().children(plan).child(said).into_any_element()
			}
			Entry::Files { paths } => attached(paths, cx).into_any_element(),
			Entry::Agent { text } => self.said((index, 0), text, cx).into_any_element(),
			Entry::Called(called) => self.called(index, called, cx).into_any_element(),
			Entry::Work(work) => self.work(index, work, cx),
			Entry::Question(question) if !question.details.is_empty() => {
				let chosen = self.chosen(question);
				live::options(self.task, question, chosen, &self.state, cx).into_any_element()
			}
			Entry::Result {
				name,
				previews,
				paths,
			} => result(index, name, previews, paths, self.task, &self.state, cx).into_any_element(),
			Entry::Question(question) => self.question(question, cx).into_any_element(),
			Entry::Guardrail { area, name, tried } => {
				made(*area, name, *tried, cx).into_any_element()
			}
			Entry::Remembered { line, text } => {
				remembered(index, *line, text, &self.state, cx).into_any_element()
			}
		};
		let last = index + 1 == self.conversation.entries.len() + usize::from(plan_ends);
		self.row(index, last, content)
	}

	fn row(&self, index: usize, last: bool, content: AnyElement) -> AnyElement {
		let row = div().pt(px(if index == 0 || self.is_framed {
			14.
		} else {
			12.
		}));
		let entry = self.conversation.entries.get(index);
		let has_face = entry.is_some_and(|entry| matches!(&**entry, Entry::Called(_)));
		if self.is_framed {
			row.pl(px(54.))
				.pr(px(28.))
				.child(content)
				.into_any_element()
		} else if self.beside {
			row.when(index > 0, |row| row.pt(px(13.)))
				.when(last, |row| row.pb(px(4.)))
				.pl(px(if has_face { 54. } else { 16. }))
				.pr(px(20.))
				.child(content)
				.into_any_element()
		} else if self.alone {
			row.flex()
				.justify_center()
				.child(div().w_full().max_w(px(700.)).child(content))
				.into_any_element()
		} else {
			row.pl(px(if has_face { 54. } else { 18. }))
				.pr(px(26.))
				.child(content)
				.into_any_element()
		}
	}

	/// What the person sent from the review, shorter than what its agent gets.
	fn sent(&self, index: usize, sent: &Sent, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let quiet = || div().type_size(12., 18.).text_color(theme.text_2);
		let content =
			match sent {
				Sent::Approved => bubble_of(cx).child(review::plan_approved(cx)),
				Sent::Check(names) if names.is_empty() => {
					bubble_of(cx).child(review::check_this(cx))
				}
				Sent::Check(names) => bubble_of(cx)
					.child(quiet().child(review::check_these(cx)))
					.children(names.clone()),
				Sent::Comment { part, text } => bubble_of(cx)
					.children(part.clone().map(|part| quiet().child(part)))
					.child(text.clone()),
				Sent::Notes(notes) => bubble_of(cx).flex().flex_col().gap(px(8.)).children(
					notes.iter().enumerate().map(|(note, sent)| {
						let (path, (first, last)) = (sent.path.clone(), sent.lines);
						let name = path.rsplit('/').next().unwrap_or(&path);
						let lines = if first == last {
							format!("{name}:{first}")
						} else {
							format!("{name}:{first}-{last}")
						};
						let link = quiet()
							.id(("sent-note", index * 1000 + note))
							.role(Role::Link)
							.aria_label(path.clone())
							.tab_index(0)
							.mono()
							.truncate()
							.hover(|style| style.text_color(theme.text_1))
							.focus_visible(|style| style.text_color(theme.text_1))
							.child(lines)
							.on_click(cx.listener(move |_, _, _, cx| {
								cx.emit(ChatEvent::ReadChanges(Some(path.clone())));
							}));
						div().child(link).child(sent.text.clone())
					}),
				),
			};
		at_the_right(content)
	}

	fn said(&mut self, place: (usize, usize), text: &str, cx: &mut Context<Self>) -> Div {
		let view = self.said.entry(place).or_insert_with(|| {
			let view = cx.new(|cx| {
				let view = Markdown::new(text::copy_code(cx), cx).colors(look::answer_colors);
				let mut view = view.open_files();
				view.set_text(text, cx);
				view
			});
			cx.subscribe(&view, |_, _, event, cx| {
				let MarkdownEvent::OpenFile { path, line } = event;
				let path = path.to_string();
				cx.emit(match line {
					Some(line) => ChatEvent::OpenLine(path, *line),
					None => ChatEvent::OpenFile(path),
				});
			})
			.detach();
			view
		});
		div()
			.max_w(px(620.))
			.type_size(14., 21.)
			.text_pretty()
			.child(view.clone())
	}

	/// What an agent or a bot that was called answered, with its face at the left.
	fn called(&mut self, index: usize, called: &Called, cx: &mut Context<Self>) -> Div {
		let said: Vec<_> = called
			.said
			.iter()
			.enumerate()
			.map(|(piece, said)| match said {
				Said::Text(text) => self.said((index, piece), text, cx).into_any_element(),
				Said::Picture(preview) => picture(preview, cx).into_any_element(),
				Said::NotLooked(why) => div()
					.type_size(14., 21.)
					.text_color(cx.theme().text_3)
					.child(agents::not_looked_because(*why, cx))
					.into_any_element(),
			})
			.collect();
		with_face(("called", index), called, cx).children(said)
	}

	/// The agent that looks at the task now, where what it says will be.
	pub(super) fn visiting(&self, cx: &App) -> Option<Div> {
		let desk = self.state.read(cx).desk(self.task);
		let visiting = desk.visit.as_ref()?;
		let doing = match &visiting.doing {
			Doing::Editing { path: what }
			| Doing::Running { line: what }
			| Doing::Looking { at: what }
			| Doing::Browsing { what }
			| Doing::Using { what } => what.as_str(),
			Doing::Thinking { .. } | Doing::Writing | Doing::Compacting => "",
		};
		let doing = match doing.lines().next().unwrap_or_default() {
			"" => agents::looks(cx).to_owned(),
			doing => doing.to_owned(),
		};
		let doing = div()
			.w_full()
			.truncate()
			.type_size(14., 21.)
			.text_color(cx.theme().text_3)
			.child(doing);
		let row = with_face("visiting", &visiting.who, cx).child(doing);
		let row = div().flex_none().pt(px(12.)).child(row);
		Some(if self.alone {
			div()
				.flex()
				.justify_center()
				.child(row.w_full().max_w(px(700.)))
		} else {
			row.pl(px(54.)).pr(px(26.))
		})
	}

	/// What the agent did in one go, in a line that opens.
	fn work(&self, index: usize, work: &Work, cx: &mut Context<Self>) -> AnyElement {
		let theme = cx.theme();
		let working = self
			.state
			.read(cx)
			.world
			.task(self.task)
			.is_some_and(|task| matches!(task.state, TaskState::Working { .. }));
		// Work still going on shows its steps, and has no time to sum up.
		if working && !work.ended {
			return div()
				.flex()
				.flex_col()
				.gap(px(2.))
				.children(work.steps.iter().map(|step| step_row(step, working, cx)))
				.into_any_element();
		}
		let open = self.opened.contains(&index);
		let chevron = if open {
			IconName::ChevronDown
		} else {
			IconName::ChevronRight
		};
		// What an agent remembers of another day comes without its time.
		let worked = match work.seconds {
			0 => text::worked_untimed(cx).to_owned(),
			seconds => text::worked(&time::lasted(seconds, cx), cx),
		};
		let line = div()
			.id(("work", index))
			.role(Role::Button)
			.aria_expanded(open)
			.tab_index(0)
			.flex()
			.items_center()
			.gap(px(6.))
			.h(px(24.))
			.ml(px(-4.))
			.pl(px(4.))
			.pr(px(8.))
			.rounded(px(6.))
			.text_color(theme.text_3)
			.hover(|style| style.bg(theme.fill_1))
			.child(icon(chevron).size(12.))
			.child(div().text_color(theme.text_2).child(worked))
			.when(work.files > 0, |line| {
				line.child(text::files(work.files, cx))
			})
			.on_click(cx.listener(move |this, _, _, cx| {
				if !this.opened.remove(&index) {
					this.opened.insert(index);
				}
				this.list.remeasure_items(index..index + 1);
				cx.notify();
			}));
		div()
			.child(div().flex().child(line))
			.when(open, |content| {
				content.child(
					div()
						.flex()
						.flex_col()
						.gap(px(2.))
						.pt(px(4.))
						.pb(px(2.))
						.pl(px(5.))
						.children(work.steps.iter().map(|step| step_row(step, working, cx))),
				)
			})
			.into_any_element()
	}

	fn question(&self, question: &Question, cx: &Context<Self>) -> Div {
		let theme = cx.theme();
		let about = question.about.as_ref().map(|about| {
			let (code, tokens) = look::code(&about.code);
			let code: gpui::SharedString = code.trim_start().to_owned().into();
			let cut = about.code.text.len() - code.len();
			let tokens: Vec<_> = tokens
				.into_iter()
				.map(|(range, token)| (range.start - cut..range.end - cut, token))
				.collect();
			let name = about.path.rsplit('/').next().unwrap_or(&about.path);
			let (path, number) = (about.path.clone(), about.number);
			// Taller than its icon, without making its row so.
			let open = icon_button(
				("open-about", question.id.0 as usize),
				IconName::Open,
				text::open_line(&path, number, cx),
			)
			.size(23., 13.)
			.radius(6.)
			.color(theme.text_3)
			.hint(HintSide::Above, HintAlign::Right)
			.on_click(cx.listener(move |_, _, _, cx| {
				cx.emit(ChatEvent::OpenLine(path.clone(), number));
			}));
			div()
				.pt(px(9.))
				.px(px(12.))
				.pb(px(10.))
				.border_b_1()
				.border_color(theme.line_1)
				.bg(theme.fill_1)
				.child(
					div()
						.flex()
						.items_center()
						.gap(px(6.))
						.small()
						.text_color(theme.text_2)
						.child(icon(IconName::File).size(13.).color(theme.text_3))
						.child(name.to_owned())
						.child(
							div()
								.ml_auto()
								.my(px(-5.))
								.mr(px(-5.))
								.debug_selector(|| "open-about".into())
								.child(open),
						),
				)
				.child(
					div()
						.flex()
						.gap(px(12.))
						.mt(px(5.))
						.mono()
						.type_size(12.5, 20.)
						.whitespace_nowrap()
						.overflow_hidden()
						.child(
							div()
								.text_color(theme.number)
								.child(about.number.to_string()),
						)
						.child(code_text(code, &tokens, cx)),
				)
		});
		let reaching = question.reaching.as_ref();
		let (asks, why) = reaching::asks(&question.text, reaching, cx);
		let answer = match &question.answer {
			// Nobody waits for it any more.
			Some(answer) if answer.is_empty() => None,
			Some(answer) => Some(
				div()
					.mt(px(10.))
					.text_color(theme.text_2)
					.child(reaching::option(answer, reaching, cx))
					.into_any_element(),
			),
			None if self.question_in_panel => None,
			None => Some(
				div()
					.mt(px(10.))
					.child(answers(self.task, question, &self.state, cx))
					.into_any_element(),
			),
		};
		card(cx).overflow_hidden().children(about).child(
			div()
				.pt(px(11.))
				.px(px(12.))
				.pb(px(12.))
				.child(
					div()
						.type_size(14., 21.)
						.text_pretty()
						.child(asks)
						.children(why.map(|why| div().text_color(theme.text_2).child(why))),
				)
				.children(answer),
		)
	}
}

/// Room for what an agent or a bot says, with its face at the left.
fn with_face(id: impl Into<ElementId>, who: &Called, cx: &App) -> Div {
	let (shape, color) = (look::bot_shape(who.shape), BotColor(who.color));
	div()
		.relative()
		.flex()
		.flex_col()
		.items_start()
		.gap(px(12.))
		.child(
			div()
				.id(id)
				.absolute()
				.left(px(-38.))
				.top(px(-2.))
				.role(Role::Image)
				.aria_label(agents::named(&who.name, who.included, cx))
				.child(bot("face", shape, color, 25.)),
		)
}

/// What the person said. `is_airy` when it has the whole width of a column.
fn bubble(said: &Written, is_airy: bool, cx: &App) -> Div {
	let has_brought = said.has_brought();
	// The boxes of what was brought need room between the lines.
	let line = if has_brought || is_airy { 25. } else { 20. };
	let content = if has_brought {
		mention_text(mention::pieces(said, cx), 14., line).into_any_element()
	} else {
		mention::text_of(said).into_any_element()
	};
	at_the_right(
		bubble_of(cx)
			.when(is_airy, |bubble| bubble.max_w(px(500.)))
			.type_size(14., line)
			.child(content),
	)
}

fn at_the_right(bubble: Div) -> Div {
	div().flex().justify_end().child(bubble)
}

fn bubble_of(cx: &App) -> Div {
	div()
		.min_w_0()
		.max_w(px(440.))
		.mt(px(8.))
		.mb(px(4.))
		.px(px(16.))
		.py(px(10.))
		.rounded(px(18.))
		.rounded_br(px(6.))
		.bg(cx.theme().bubble)
		.type_size(14., 20.)
		.text_pretty()
}

/// What an agent that was called shows, as wide as it reads well.
fn picture(preview: &Preview, cx: &App) -> Div {
	let theme = cx.theme();
	let ring = gpui::BoxShadow::new(px(0.), px(0.), theme.fill_3).spread_radius(px(1.));
	match preview {
		Preview::Image(path) => div().rounded(px(12.)).shadow(vec![ring]).child(
			img(far::picture(path, cx))
				.w(px(236.))
				.max_h(px(320.))
				.object_fit(gpui::ObjectFit::Cover)
				.rounded(px(12.)),
		),
		Preview::Page { .. } => div().child(self::preview(preview, cx)),
	}
}

/// What the person sent with their message, under it.
fn attached(paths: &[PathBuf], cx: &App) -> Div {
	let theme = cx.theme();
	div()
		.flex()
		.flex_wrap()
		.justify_end()
		.gap(px(6.))
		.children(paths.iter().map(|path| {
			let name = path.file_name().unwrap_or(path.as_os_str());
			div()
				.max_w(px(280.))
				.flex()
				.items_center()
				.gap(px(6.))
				.h(px(24.))
				.px(px(8.))
				.rounded(px(7.))
				.bg(theme.bubble)
				.small()
				.text_color(theme.text_2)
				.child(icon(IconName::File).size(13.).color(theme.text_3))
				.child(
					div()
						.min_w_0()
						.truncate()
						.child(name.to_string_lossy().into_owned()),
				)
		}))
}

/// One thing the agent did: what, on what, and how it went.
/// `working` is whether the task is at it now, which marks the step of its plan in hand.
fn step_row(step: &Step, working: bool, cx: &App) -> AnyElement {
	let theme = cx.theme();
	let row = |glyph: IconName, color, name: &'static str| {
		div()
			.flex()
			.items_center()
			.gap(px(8.))
			.min_h(px(24.))
			.child(icon(glyph).color(color))
			.child(div().flex_none().weight(550.).child(name))
	};
	let tail = || {
		div()
			.ml_auto()
			.flex_none()
			.flex()
			.items_center()
			.gap(px(8.))
			.tabular()
			.small()
			.text_color(theme.text_3)
	};
	match step {
		Step::Plan { steps } => {
			let done = steps.iter().filter(|step| step.done).count();
			div()
				.child(
					row(IconName::Tasks, theme.text_3, text::plan(cx)).child(
						div()
							.text_color(theme.text_3)
							.child(text::done_of(done, steps.len(), cx)),
					),
				)
				.child(
					div()
						.flex()
						.flex_col()
						.gap(px(2.))
						.mt(px(4.))
						.ml(px(6.))
						.pl(px(15.))
						.py(px(2.))
						.border_l_1()
						.border_color(theme.line_2)
						.children(steps.iter().enumerate().map(|(index, step)| {
							let current = working
								&& !step.done
								&& steps[..index].iter().all(|step| step.done);
							let ring = if step.done {
								done_ring(cx).into_any_element()
							} else if current {
								live::current_ring(cx).into_any_element()
							} else {
								div()
									.flex_none()
									.size(px(14.))
									.rounded_full()
									.border_1()
									.border_color(theme.line_3)
									.into_any_element()
							};
							div()
								.flex()
								.items_center()
								.gap(px(8.))
								.h(px(24.))
								.text_color(if current { theme.text_1 } else { theme.text_3 })
								.child(ring)
								.child(step.text.clone())
						})),
				)
				.into_any_element()
		}
		Step::Edit {
			path,
			added,
			removed,
			seconds,
		} => {
			let (folder, name) = path.split_at(path.rfind('/').map_or(0, |at| at + 1));
			row(IconName::Pencil, theme.text_3, text::edit(cx))
				.child(file_path(folder, name, cx))
				.child(
					tail()
						.child(counts(*added, *removed, cx))
						.child(time::seconds(*seconds, cx)),
				)
				.into_any_element()
		}
		Step::Command {
			line,
			outcome,
			seconds,
		} => row(IconName::Terminal, theme.text_3, text::terminal(cx))
			.child(inline_code(line.clone(), 12.5, cx).min_w_0().truncate())
			.child(
				tail()
					.children(
						outcome
							.as_ref()
							.filter(|outcome| !outcome.text.is_empty())
							.map(|outcome| {
								let tone = if outcome.good { Tone::Good } else { Tone::Bad };
								chip(outcome.text.clone(), tone, cx)
							}),
					)
					.child(time::seconds(*seconds, cx)),
			)
			.into_any_element(),
		Step::Look {
			files,
			searches,
			seconds,
		} => {
			let (glyph, name, what) = if files.is_empty() {
				(IconName::Search, text::search(cx), searches)
			} else {
				(IconName::File, text::read(cx), files)
			};
			let what = match &what[..] {
				[only] if searches.is_empty() || files.is_empty() => only.clone(),
				_ => text::looked(files.len(), searches.len(), cx),
			};
			row(glyph, theme.text_3, name)
				.child(quiet(what, cx))
				.child(tail().child(time::seconds(*seconds, cx)))
				.into_any_element()
		}
		Step::Web { what, seconds } => row(IconName::Globe, theme.text_3, text::web(cx))
			.child(quiet(what.clone(), cx))
			.child(tail().child(time::seconds(*seconds, cx)))
			.into_any_element(),
		Step::Other {
			title,
			outcome,
			seconds,
		} => row(IconName::Box, theme.text_3, text::tool(cx))
			.child(quiet(title.clone(), cx))
			.child(
				tail()
					.children(
						outcome
							.as_ref()
							.filter(|outcome| !outcome.text.is_empty())
							.map(|outcome| {
								let tone = if outcome.good { Tone::Good } else { Tone::Bad };
								chip(outcome.text.clone(), tone, cx)
							}),
					)
					.child(time::seconds(*seconds, cx)),
			)
			.into_any_element(),
		Step::Search {
			query,
			places,
			files,
			seconds,
		} => row(IconName::Search, theme.text_3, words::search(cx))
			.child(inline_code(query.clone(), 12.5, cx).min_w_0().truncate())
			.child(
				div()
					.min_w_0()
					.truncate()
					.text_color(theme.text_3)
					.child(words::places(*places, *files, cx)),
			)
			.child(tail().child(time::seconds(*seconds, cx)))
			.into_any_element(),
		Step::Tests {
			line,
			passed,
			failed,
			seconds,
		} => row(IconName::Terminal, theme.text_3, text::terminal(cx))
			.child(inline_code(line.clone(), 12.5, cx).min_w_0().truncate())
			.child(
				tail()
					.when(*failed > 0, |tail| {
						tail.child(chip(words::failed(*failed, cx), Tone::Bad, cx))
					})
					.child(chip(words::passed(*passed, cx), Tone::Good, cx))
					// A test run takes whole seconds more often than not.
					.child(if seconds.fract() == 0. {
						time::lasted(*seconds as u64, cx)
					} else {
						time::seconds(*seconds, cx)
					}),
			)
			.into_any_element(),
		Step::Writing { path, added, lines } => {
			let (folder, name) = path.split_at(path.rfind('/').map_or(0, |at| at + 1));
			let head = row(IconName::Pencil, theme.text_3, text::edit(cx))
				.child(file_path(folder, name, cx))
				.child(tail().child(live::writing(*added, cx)));
			div()
				.flex()
				.flex_col()
				.gap(px(13.))
				.child(head)
				.when(!lines.is_empty(), |it| it.child(live::written(lines, cx)))
				.into_any_element()
		}
		Step::Stopped { line } => row(IconName::Shield, theme.bad_ink, text::limit(cx))
			.child(inline_code(line.clone(), 12.5, cx).min_w_0().truncate())
			.child(tail().child(chip(text::stopped(cx), Tone::Bad, cx)))
			.into_any_element(),
	}
}

fn quiet(what: String, cx: &App) -> Div {
	div()
		.min_w_0()
		.truncate()
		.text_color(cx.theme().text_2)
		.child(what)
}

/// Something an agent made, small and on paper.
pub fn preview(preview: &Preview, cx: &App) -> AnyElement {
	let theme = cx.theme();
	let sheet = div()
		.flex_none()
		.w(px(74.))
		.h(px(104.))
		.rounded(px(4.))
		.bg(theme.paper)
		.shadow(vec![
			gpui::BoxShadow::new(px(0.), px(0.), theme.line_2).spread_radius(px(1.)),
		]);
	match preview {
		Preview::Image(path) => sheet
			.overflow_hidden()
			.child(img(far::picture(path, cx)).size_full())
			.into_any_element(),
		Preview::Page { photo, lines } => page(sheet, *photo, lines, cx),
	}
}

fn page(sheet: Div, photo: bool, lines: &[u8], cx: &App) -> AnyElement {
	let ink = cx.theme().ink;
	let bar = |width: f32, height: Pixels, color: gpui::Hsla| {
		div().w(relative(width)).h(height).bg(color)
	};
	let picture: Background = linear_gradient(
		160.,
		linear_color_stop(rgb(0xd9a066), 0.),
		linear_color_stop(rgb(0xa65f3a), 1.),
	);
	sheet
		.p(px(8.))
		.flex()
		.flex_col()
		.gap(px(5.))
		.child(bar(0.6, px(4.), ink).rounded(px(1.)))
		.when(photo, |page| {
			page.child(div().h(px(30.)).rounded(px(2.)).bg(picture))
		})
		.children(
			lines
				.iter()
				.map(|width| bar(f32::from(*width) / 100., px(2.), ink.opacity(0.55 * ink.a))),
		)
		.into_any_element()
}
