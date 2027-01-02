//! A project that is added by talking: what it is, whose it is and where its code comes from.

use std::{collections::HashSet, sync::Arc};

use astreo_engine::{
	Bot, Origin, ProjectId,
	others::{AddStep, Took},
};
use astreo_ui::{
	ActiveTheme, HintAlign, HintSide, IconName, Markdown, TextExt, agent_mark, card, composer,
	icon, icon_button, pane, pill, tile,
};
use gpui::{
	AnyElement, App, Context, Div, Entity, Render, Role, ScrollHandle, Subscription, Window, div,
	prelude::*, px,
};

use crate::{
	AppState, Changed,
	chrome::{is_drawing, panes, top_bar},
	look,
	screens::home::starter::{send_button, with_actions},
	text::{common, home as text, task},
};

/// What has been said to add a project.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Adding {
	/// What the bot is for.
	pub about: String,
	/// The model it works with.
	pub model: String,
	pub said: Vec<Said>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Said {
	/// From here on it is about a new project.
	New,
	Person(String),
	Bot(Vec<Piece>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
	Text(String),
	Steps(Vec<Did>),
	/// The project, once there is one.
	Project(ProjectId),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Did {
	pub what: String,
	pub seconds: u64,
	pub command: Option<String>,
	/// It made the copy of the project in the person's account.
	pub copied: bool,
}

impl Did {
	/// A step of adding a project of others.
	pub fn of(took: &Took, cx: &App) -> Self {
		let what = match took.step {
			AddStep::Copy => text::did_copy(cx),
			AddStep::Bring => text::did_bring(cx),
			AddStep::Read => text::did_read(cx),
		};
		Self {
			what: what.into(),
			seconds: took.time.as_secs_f32().round() as u64,
			command: took.command.clone(),
			copied: took.step == AddStep::Copy,
		}
	}
}

/// The column of what is said leaves this at its left for the faces.
const FACES: f32 = 54.;
/// Below this, the column and the faces don't fit centred.
const NARROW: f32 = 790.;

pub struct AddingScreen {
	state: Entity<AppState>,
	adding: Arc<Adding>,
	/// The bot's words, by the place of what it said and of the piece.
	words: Vec<((usize, usize), Entity<Markdown>)>,
	unfolded: HashSet<(usize, usize)>,
	scroll: ScrollHandle,
	/// Without its bar, as in the drawing of a part of it.
	bare: bool,
	_subscription: Subscription,
}

impl AddingScreen {
	pub fn new(state: Entity<AppState>, _: &mut Window, cx: &mut Context<Self>) -> Self {
		let subscription = cx.subscribe(&state, |this, _, event, cx| match event {
			Changed::Start => this.follow(cx),
			Changed::World | Changed::Layout => cx.notify(),
			_ => {}
		});
		let mut this = Self {
			state,
			adding: Arc::default(),
			words: Vec::new(),
			unfolded: HashSet::new(),
			scroll: ScrollHandle::new(),
			bare: false,
			_subscription: subscription,
		};
		this.follow(cx);
		this
	}

	#[cfg(feature = "sample")]
	pub fn draw_bare(&mut self) {
		self.bare = true;
	}

	fn follow(&mut self, cx: &mut Context<Self>) {
		self.adding = self.state.read(cx).adding.clone().unwrap_or_default();
		let adding = self.adding.clone();
		let mut before = std::mem::take(&mut self.words);
		for (at, said) in adding.said.iter().enumerate() {
			let Said::Bot(pieces) = said else { continue };
			for (piece_at, piece) in pieces.iter().enumerate() {
				let Piece::Text(text) = piece else { continue };
				let place = (at, piece_at);
				let known = before.iter().position(|(known, _)| *known == place);
				let words = match known {
					Some(known) => before.swap_remove(known).1,
					None => cx.new(|cx| {
						Markdown::new(task::copy_code(cx), cx)
							.strong_links()
							.colors(look::answer_colors)
					}),
				};
				words.update(cx, |words, cx| words.set_text(text, cx));
				self.words.push((place, words));
			}
		}
		self.scroll.scroll_to_bottom();
		cx.notify();
	}

	fn bot(&self, cx: &App) -> Option<Arc<Bot>> {
		self.state.read(cx).world.bots.first().cloned()
	}

	fn said(&self, at: usize, said: &Said, cx: &mut Context<Self>) -> AnyElement {
		let theme = cx.theme();
		match said {
			Said::New => div()
				.flex()
				.items_center()
				.justify_center()
				.gap(px(5.))
				.type_size(12., 18.)
				.text_color(theme.text_2)
				.child(icon(IconName::Plus).size(13.))
				.child(text::new_project(cx))
				.into_any_element(),
			Said::Person(words) => div()
				.flex()
				.justify_end()
				.child(
					div()
						.max_w(px(440.))
						.mt(px(8.))
						.mb(px(4.))
						.px(px(16.))
						.py(px(10.))
						.rounded(px(18.))
						.rounded_br(px(6.))
						.bg(theme.bubble)
						.type_size(14., 20.)
						.text_pretty()
						.child(words.clone()),
				)
				.into_any_element(),
			Said::Bot(pieces) => {
				let face = self.bot(cx).map(|bot| {
					div()
						.absolute()
						.left(px(-38.))
						.top(px(-2.))
						.child(look::bot(&bot, 25., true))
				});
				let pieces: Vec<_> = pieces
					.iter()
					.enumerate()
					.map(|(piece_at, piece)| self.piece((at, piece_at), piece, cx))
					.collect();
				div()
					.relative()
					.flex()
					.flex_col()
					.gap(px(12.))
					.children(face)
					.children(pieces)
					.into_any_element()
			}
		}
	}

	fn piece(&self, place: (usize, usize), piece: &Piece, cx: &mut Context<Self>) -> AnyElement {
		match piece {
			Piece::Text(_) => {
				let words = self.words.iter().find(|(known, _)| *known == place);
				div()
					.max_w(px(620.))
					.type_size(14., 21.)
					.text_pretty()
					.children(words.map(|(_, words)| words.clone()))
					.into_any_element()
			}
			Piece::Steps(steps) => self.steps(place, steps, cx).into_any_element(),
			Piece::Project(id) => div().children(self.project(*id, cx)).into_any_element(),
		}
	}

	/// What it did, folded in one line.
	fn steps(&self, place: (usize, usize), steps: &[Did], cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let unfolded = self.unfolded.contains(&place);
		let chevron = if unfolded {
			IconName::ChevronDown
		} else {
			IconName::ChevronRight
		};
		let passed = |seconds| {
			div()
				.flex_none()
				.tabular()
				.small()
				.text_color(theme.text_3)
				.child(common::lasted(seconds, cx))
		};
		let all = steps.iter().map(|step| step.seconds).sum();
		let head = div()
			.id(("steps", place.0 * 100 + place.1))
			.role(Role::Button)
			.aria_label(text::steps(steps.len(), cx))
			.aria_expanded(unfolded)
			.tab_index(0)
			.flex()
			.items_center()
			.gap(px(7.))
			.h(px(28.))
			.ml(px(-8.))
			.pl(px(8.))
			.pr(px(10.))
			.rounded(px(7.))
			.text_color(theme.text_2)
			.hover(|style| style.bg(theme.fill_1))
			.focus_visible(|style| style.bg(theme.fill_2))
			.child(icon(chevron).size(12.).color(theme.text_3))
			.child(text::steps(steps.len(), cx))
			.child(passed(all))
			.on_click(cx.listener(move |this, _, _, cx| {
				if !this.unfolded.remove(&place) {
					this.unfolded.insert(place);
				}
				cx.notify();
			}));
		let row = || div().flex().items_center().gap(px(9.)).min_h(px(26.));
		let rows = steps.iter().map(|step| {
			row()
				.text_color(theme.text_2)
				.child(icon(IconName::Check).size(13.).color(theme.ok_ink))
				.child(div().flex_1().min_w_0().child(step.what.clone()))
				.child(passed(step.seconds))
		});
		let commands = steps.iter().filter_map(|step| step.command.as_ref());
		let commands = commands.map(|command| {
			row()
				.text_color(theme.text_3)
				.child(icon(IconName::Terminal).size(12.))
				.child(
					div()
						.min_w_0()
						.truncate()
						.mono()
						.type_size(12.5, 18.)
						.child(command.clone()),
				)
		});
		div()
			.mt(px(-6.))
			.child(div().flex().child(head))
			.when(unfolded, |fold| {
				let rows = div().children(rows).children(commands);
				fold.child(rows.pt(px(4.)).pb(px(2.)).pl(px(19.)))
			})
	}

	fn has_copy(&self) -> bool {
		let said = self.adding.said.iter();
		let pieces = said.flat_map(|said| match said {
			Said::Bot(pieces) => &**pieces,
			_ => &[],
		});
		pieces.into_iter().any(|piece| match piece {
			Piece::Steps(steps) => steps.iter().any(|step| step.copied),
			_ => false,
		})
	}

	fn project(&self, id: ProjectId, cx: &mut Context<Self>) -> Option<Div> {
		let theme = cx.theme();
		let project = self.state.read(cx).world.project(id)?.clone();
		let mark = |glyph, words| {
			div()
				.flex()
				.items_center()
				.gap(px(5.))
				.h(px(20.))
				.px(px(7.))
				.rounded(px(6.))
				.bg(theme.fill_2)
				.small()
				.text_color(theme.text_2)
				.child(icon(glyph).size(12.))
				.child(words)
		};
		let (marks, about) = match project.origin {
			Origin::Own => (
				vec![mark(IconName::Folder, text::yours(cx))],
				text::empty_ready(cx),
			),
			Origin::Others => (
				vec![
					mark(IconName::PullRequest, text::of_others(cx)),
					mark(IconName::Box, text::boxed(cx)),
				],
				if self.has_copy() {
					text::nothing_sent(cx)
				} else {
					text::nothing_sent_yet(cx)
				},
			),
		};
		Some(
			card(cx)
				.flex()
				.items_center()
				.gap(px(13.))
				.max_w(px(680.))
				.rounded(px(10.))
				.pt(px(13.))
				.pb(px(13.))
				.pl(px(14.))
				.pr(px(10.))
				.child(tile(look::tile(project.look), 38.))
				.child(
					div()
						.flex_1()
						.min_w_0()
						.child(
							div()
								.flex()
								.items_center()
								.gap(px(8.))
								.child(
									div()
										.min_w_0()
										.truncate()
										.type_size(15., 20.)
										.weight(600.)
										.child(project.name.clone()),
								)
								.children(marks),
						)
						.child(
							div()
								.mt(px(2.))
								.line_height(px(18.))
								.text_color(theme.text_3)
								.child(about),
						),
				)
				.child(
					icon_button("change-project", IconName::Pencil, text::change(cx))
						.size(28., 13.)
						.radius(6.)
						.hint(HintSide::Above, HintAlign::Right),
				),
		)
	}
}

impl Render for AddingScreen {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme();
		let bot = self.bot(cx);
		let adding = self.adding.clone();
		let aside = if self.state.read(cx).sidebar_open && !self.bare {
			256.
		} else {
			0.
		};
		let narrow = window.viewport_size().width < px(NARROW + aside);
		let said: Vec<_> = adding
			.said
			.iter()
			.enumerate()
			.map(|(at, said)| self.said(at, said, cx))
			.collect();
		let conversation = div()
			.id("adding")
			.flex_1()
			.min_h_0()
			.overflow_y_scroll()
			.track_scroll(&self.scroll)
			.flex()
			.flex_col()
			.items_center()
			.pt(px(14.))
			.pl(px(if narrow { FACES } else { 28. }))
			.pr(px(28.))
			.child(
				div()
					.flex_none()
					.mt_auto()
					.w_full()
					.max_w(px(680.))
					.flex()
					.flex_col()
					.gap(px(16.))
					.children(said),
			);
		let name = bot.as_ref().map(|bot| bot.name.clone()).unwrap_or_default();
		let mark = agent_mark(astreo_ui::AgentMark::Claude, 13., false, cx).into_any_element();
		let writer = composer(text::write_to(&name, cx))
			.child(pill("model", adding.model.clone(), Some(mark), cx).ml(px(-4.)));
		let writer = with_actions(writer, cx).action(send_button(cx));
		// Written from below up, so that the shadow of the writing field falls under the words.
		let content = pane(true, cx)
			.flex_1()
			.flex_col_reverse()
			.child(
				div()
					.flex_none()
					.flex()
					.justify_center()
					.px(px(28.))
					.pt(px(16.))
					.pb(px(14.))
					.child(div().w_full().max_w(px(720.)).child(writer)),
			)
			.child(conversation);
		if self.bare {
			return div()
				.size_full()
				.flex()
				.p(px(6.))
				.child(content)
				.into_any_element();
		}
		let mut bar = top_bar(&self.state)
			.children(bot.as_ref().map(|bot| look::bot(bot, 22., true)))
			.child(div().weight(600.).child(name))
			.child(
				div()
					.min_w_0()
					.truncate()
					.text_color(theme.text_3)
					.child(adding.about.clone()),
			);
		if is_drawing(cx) {
			bar = bar
				.action(
					icon_button("unpin", IconName::Pinned, text::unpin(cx))
						.size(28., 15.)
						.color(theme.text_1),
				)
				.action(icon_button("panel", IconName::Panel, text::show_panel(cx)).size(28., 15.))
				.action(icon_button("more", IconName::More, text::more(cx)));
		}
		div()
			.size_full()
			.flex()
			.flex_col()
			.child(bar)
			.child(panes().child(content))
			.into_any_element()
	}
}
