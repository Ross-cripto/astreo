//! What a bot and the person have said, and where the person writes.

use std::{
	collections::{HashMap, HashSet},
	sync::Arc,
	time::{Duration, SystemTime},
};

use astreo_engine::{
	BotId, BotState, QuestionId,
	bots::{BotCommand, Piece, Said, Schedule, Talk, What},
};
use astreo_ui::{
	ActiveTheme, BotMood, Field, FieldEvent, HintAlign, HintSide, IconName, Markdown, TextExt,
	composer, icon_button, pane, sheen,
};
use gpui::{
	AnyElement, App, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, ImageSource,
	ListAlignment, ListState, Render, Subscription, Window, div, list, prelude::*, px,
};

use super::{
	browser::Page,
	face::Maker,
	project::{is_about_new, is_bringing, new_project},
	widths,
};
use crate::{
	AppState, Changed,
	bring::{self, Bring},
	look,
	marks::{self, Mark},
	screens::bots::writer::{bubble, model},
	text::bots as text,
};

/// A piece of what was said: which entry, and which piece of it.
pub(super) type Place = (usize, usize);

/// Under this width the faces of the bot need room of their own beside what it says.
const NARROW: f32 = 764.;
/// After this long without a word, the conversation says when it goes on.
const PAUSE: Duration = Duration::from_secs(30 * 60);

#[derive(Clone, PartialEq)]
enum Row {
	/// The face of a bot that is being made, for the person to choose it.
	Face,
	Said(usize, Arc<Said>),
	/// What it is doing now.
	Working,
	/// It begins when another bot ends.
	Queued,
}

impl Row {
	/// The same row with more in it, which keeps its place while it grows.
	fn goes_on(&self, next: &Self) -> bool {
		match (self, next) {
			(Self::Said(a, before), Self::Said(b, after)) => {
				let said = |said: &Said| matches!(said.what, What::Bot { .. });
				a == b && said(before) && said(after)
			}
			_ => self == next,
		}
	}

	fn is_same(&self, other: &Self) -> bool {
		match (self, other) {
			(Self::Said(a, before), Self::Said(b, after)) => a == b && Arc::ptr_eq(before, after),
			(Self::Face, Self::Face)
			| (Self::Working, Self::Working)
			| (Self::Queued, Self::Queued) => true,
			_ => false,
		}
	}
}

pub enum TalkEvent {
	/// The browser goes beside the conversation.
	OpenBeside,
	/// The browser comes back into it.
	BringBack,
}

pub struct TalkView {
	pub(super) bot: BotId,
	pub(super) state: Entity<AppState>,
	pub(super) page: Entity<Page>,
	pub(super) talk: Arc<Talk>,
	rows: Vec<Row>,
	list: ListState,
	/// The views of what the bot said. Each keeps what it has read of its text and what is selected
	/// in it.
	texts: HashMap<Place, Entity<Markdown>>,
	pub(super) pictures: HashMap<(Place, usize), ImageSource>,
	pub(super) opened: HashSet<Place>,
	/// What the person has changed of what a bot offers, before they say yes.
	pub(super) whens: HashMap<QuestionId, Schedule>,
	pub(super) per_day: HashMap<QuestionId, Option<u32>>,
	pub(super) publics: HashSet<QuestionId>,
	/// What is beside the conversation: whether it is the browser, and how wide it would like to be.
	beside: Option<(bool, f32)>,
	maker: Entity<Maker>,
	field: Entity<Field>,
	bring: Entity<Bring>,
	/// It goes as soon as what was pasted in it is there.
	is_going: bool,
	_subscriptions: [Subscription; 4],
}

impl EventEmitter<TalkEvent> for TalkView {}

impl Focusable for TalkView {
	fn focus_handle(&self, cx: &App) -> FocusHandle {
		self.field.focus_handle(cx)
	}
}

impl TalkView {
	pub(super) fn new(
		bot: BotId,
		state: Entity<AppState>,
		page: Entity<Page>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let draft = state.update(cx, |state, _| state.take_draft(bot));
		let field = cx.new(|cx| {
			Field::new(window, cx)
				.type_size(14., 20.)
				.rows(1, 10)
				.enter_sends()
				.triggers("@/")
		});
		if let Some(draft) = draft {
			field.update(cx, |field, cx| field.set_text(&draft, window, cx));
		}
		let beside = {
			let state = state.read(cx);
			state.inside(bot).beside(&state.world)
		};
		let bring = cx.new(|cx| {
			Bring::new(state.clone(), field.clone(), beside, window, cx).read_by(Some(bot))
		});
		let subscriptions = [
			// Where the page is at is written over it.
			cx.observe(&page, |_, _, cx| cx.notify()),
			cx.observe_in(&bring, window, |this: &mut Self, _, window, cx| {
				if std::mem::take(&mut this.is_going) {
					this.say(window, cx);
				}
				cx.notify();
			}),
			cx.subscribe(&state, move |this: &mut Self, _, event, cx| match event {
				Changed::Talk(id) if *id == bot => this.load(cx),
				Changed::Bot(id) if *id == bot => {
					this.load(cx);
					this.list.remeasure();
				}
				Changed::World => {
					this.load(cx);
					this.name_field(cx);
				}
				Changed::Settings => {
					this.name_field(cx);
					this.list.remeasure();
					cx.notify();
				}
				Changed::Time => {
					// Only the first entry says when it was because of the time it is now.
					this.list.remeasure_items(0..this.rows.len().min(1));
					cx.notify();
				}
				Changed::Layout => cx.notify(),
				_ => {}
			}),
			cx.subscribe_in(&field, window, |this, _, event, window, cx| match event {
				FieldEvent::Sent => this.say(window, cx),
				FieldEvent::Changed => cx.notify(),
				_ => {}
			}),
		];
		let maker = cx.new(|cx| Maker::new(bot, state.clone(), window, cx));
		let mut this = Self {
			bot,
			state,
			page,
			talk: Arc::default(),
			rows: Vec::new(),
			list: ListState::new(0, ListAlignment::Bottom, px(600.)),
			texts: HashMap::new(),
			pictures: HashMap::new(),
			opened: HashSet::new(),
			whens: HashMap::new(),
			publics: HashSet::new(),
			per_day: HashMap::new(),
			beside: None,
			maker,
			field,
			bring,
			is_going: false,
			_subscriptions: subscriptions,
		};
		this.name_field(cx);
		this.load(cx);
		this
	}

	fn name_field(&mut self, cx: &mut Context<Self>) {
		let Some(bot) = self.state.read(cx).world.bot(self.bot) else {
			return;
		};
		let placeholder = text::write_to(&bot.name, cx);
		self.field
			.update(cx, |field, cx| field.set_placeholder(placeholder, cx));
	}

	fn load(&mut self, cx: &mut Context<Self>) {
		let state = self.state.read(cx);
		self.talk = state.talk(self.bot);
		let working = state
			.world
			.bot(self.bot)
			.is_some_and(|bot| bot.state == BotState::Working);
		let inside = state.inside(self.bot);
		let (making, queued) = (inside.making, inside.queued);
		let beside = inside.beside(&state.world);
		self.bring
			.update(cx, |bring, cx| bring.set_beside(beside, cx));
		let bringing = self.talk.said.last().is_some_and(|said| is_bringing(said));
		let said = self.talk.said.iter().enumerate();
		let said = said
			.filter(|(_, said)| self.shows(said, cx))
			.map(|(index, said)| Row::Said(index, said.clone()));
		let new: Vec<_> = making
			.then_some(Row::Face)
			.into_iter()
			.chain(said)
			.chain((working && !bringing).then_some(Row::Working))
			.chain((queued && !working).then_some(Row::Queued))
			.collect();
		let old = &self.rows;
		let pairs = || old.iter().zip(&new);
		let same = pairs().take_while(|(a, b)| a.is_same(b)).count();
		// What is still being said keeps its row, so nothing jumps.
		let kept = pairs().skip(same).take_while(|(a, b)| a.goes_on(b)).count();
		self.list.remeasure_items(same..same + kept);
		self.list
			.splice(same + kept..old.len(), new.len() - same - kept);
		let asks_which = self.talk.said.last().is_some_and(|said| is_about_new(said));
		if asks_which && new.len() > old.len() {
			self.list.scroll_to_end();
		}
		self.rows = new;
		let said = &self.talk.said;
		self.texts.retain(
			|(index, piece), view| match said.get(*index).map(|said| &said.what) {
				Some(What::Bot { pieces }) => match pieces.get(*piece).map(|piece| &**piece) {
					Some(Piece::Text(text)) => {
						view.update(cx, |view, cx| view.set_text(text, cx));
						true
					}
					_ => false,
				},
				_ => false,
			},
		);
		cx.notify();
	}

	pub(super) fn set_beside(&mut self, beside: Option<(bool, f32)>, cx: &mut Context<Self>) {
		if self.beside != beside {
			self.beside = beside;
			self.list.remeasure();
			cx.notify();
		}
	}

	/// Its browser is beside the conversation, so here there is only a line about it.
	pub(super) fn browser_is_beside(&self) -> bool {
		self.beside.is_some_and(|(browser, _)| browser)
	}

	/// Opens a line to see what is in it, or closes it.
	pub fn toggle(&mut self, place: Place, cx: &mut Context<Self>) {
		if !self.opened.remove(&place) {
			self.opened.insert(place);
		}
		self.remeasure(place.0);
		cx.notify();
	}

	pub(super) fn remeasure(&self, said: usize) {
		let row = self
			.rows
			.iter()
			.position(|row| matches!(row, Row::Said(index, _) if *index == said));
		if let Some(row) = row {
			self.list.remeasure_items(row..row + 1);
		}
	}

	pub(super) fn is_working(&self, cx: &App) -> bool {
		let bot = self.state.read(cx).world.bot(self.bot);
		bot.is_some_and(|bot| bot.state == BotState::Working)
	}

	fn say(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let bring = self.bring.read(cx);
		if bring.is_waiting() {
			self.is_going = true;
			return;
		}
		let text = bring.written(cx);
		if text.is_empty() {
			return;
		}
		let bot = self.bot;
		self.state.read(cx).send_bots(BotCommand::Say { bot, text });
		self.field.update(cx, |field, cx| field.clear(window, cx));
		self.list.scroll_to_end();
	}

	/// When something was said, if the conversation had stopped before it.
	fn pause_before(&self, index: usize, cx: &App) -> Option<String> {
		let now = self.state.read(cx).now;
		let said = self.talk.said.get(index)?;
		let passed = |from: SystemTime, to: SystemTime| to.duration_since(from).unwrap_or_default();
		let long = match index
			.checked_sub(1)
			.and_then(|before| self.talk.said.get(before))
		{
			Some(before) => passed(before.at, said.at) > PAUSE,
			None => passed(said.at, now) > PAUSE,
		};
		long.then(|| text::day_and_time(said.at, now, true, cx))
	}

	fn row(&mut self, index: usize, narrow: bool, cx: &mut Context<Self>) -> AnyElement {
		let Some(row) = self.rows.get(index).cloned() else {
			return div().into_any_element();
		};
		let theme = cx.theme();
		let (mut pause, mut gap) = (None, if index == 0 { 14. } else { 16. });
		let content = match &row {
			Row::Face => self.maker.clone().into_any_element(),
			Row::Said(said, entry) => {
				pause = self.pause_before(*said, cx);
				match &entry.what {
					What::Person { text } => bubble(text, cx).into_any_element(),
					What::Bot { pieces } => {
						let last = index + 1 == self.rows.len()
							|| matches!(self.rows.get(index + 1), Some(Row::Working | Row::Queued));
						self.said(*said, pieces, last, cx).into_any_element()
					}
				}
			}
			Row::Queued => {
				let line = div()
					.type_size(14., 21.)
					.text_color(theme.text_3)
					.child(text::waits_its_turn(cx));
				self.by_the_bot(true, cx).child(line).into_any_element()
			}
			Row::Working => {
				let bot = self.state.read(cx).world.bot(self.bot);
				let doing = match bot.map(|bot| bot.last.clone()) {
					Some(doing) if !doing.is_empty() => doing,
					_ => text::thinking(cx).to_owned(),
				};
				let line = div()
					.max_w(px(620.))
					.type_size(14., 21.)
					.text_color(theme.text_3)
					.child(sheen(div().truncate().child(doing)));
				let goes_on = index.checked_sub(1).is_some_and(|before| {
					matches!(&self.rows[before], Row::Said(_, said)
						if matches!(said.what, What::Bot { .. }))
				});
				if goes_on {
					gap = 12.;
					line.into_any_element()
				} else {
					self.by_the_bot(true, cx).child(line).into_any_element()
				}
			}
		};
		let pause = pause.map(|when| {
			div()
				.mb(px(16.))
				.text_center()
				.type_size(12., 16.)
				.text_color(theme.text_3)
				.child(when)
		});
		let pause = match &row {
			Row::Said(_, entry) if is_about_new(entry) => Some(new_project(cx)),
			_ => pause,
		};
		div()
			.id(("row", index))
			.w_full()
			.flex()
			.justify_center()
			.pt(px(gap))
			.pl(px(match (narrow, self.beside) {
				(false, _) => 28.,
				(true, None) => 54.,
				(true, Some(_)) => 58.,
			}))
			.pr(px(28.))
			.child(
				div()
					.w_full()
					.min_w_0()
					.max_w(px(680.))
					.children(pause)
					.child(content),
			)
			.into_any_element()
	}

	/// What a bot said in one go. After it has talked with another, its face comes again, as both
	/// have spoken.
	fn said(
		&mut self,
		said: usize,
		pieces: &[Arc<Piece>],
		last: bool,
		cx: &mut Context<Self>,
	) -> Div {
		let (mut blocks, mut block) = (Vec::new(), Vec::new());
		for (index, piece) in pieces.iter().enumerate() {
			let Some(shown) = self.piece((said, index), piece, last, cx) else {
				continue;
			};
			block.push(shown);
			if matches!(**piece, Piece::Asked(_)) {
				blocks.push(std::mem::take(&mut block));
			}
		}
		if !block.is_empty() {
			blocks.push(block);
		}
		let count = blocks.len();
		let blocks = blocks.into_iter().enumerate().map(|(index, block)| {
			let block = self
				.by_the_bot(last && index + 1 == count, cx)
				.children(block);
			div().id(("block", index)).child(block)
		});
		let found = (pieces.iter()).any(|piece| matches!(**piece, Piece::Finding(_)));
		let mark = |number| {
			found
				.then(|| marks::mark(Mark::Found, number, cx))
				.flatten()
		};
		// The second is over the face, which is out of the box.
		let (all, face) = (mark(0), mark(1));
		div()
			.relative()
			.flex()
			.flex_col()
			.gap(px(16.))
			.children(blocks)
			.children(all)
			.children(face.map(|face| {
				div()
					.absolute()
					.left(px(-38.))
					.top(px(-2.))
					.size(px(25.))
					.child(face)
			}))
	}

	/// What a bot says, with its face beside. Only the last one is how the bot is now.
	fn by_the_bot(&self, last: bool, cx: &App) -> Div {
		let bot = self.state.read(cx).world.bot(self.bot).map(|bot| {
			let face = look::bot(bot, 25., true);
			if last { face } else { face.mood(BotMood::Calm) }
		});
		div()
			.relative()
			.flex()
			.flex_col()
			.gap(px(12.))
			.children(bot.map(|bot| div().absolute().left(px(-38.)).top(px(-2.)).child(bot)))
	}

	pub(super) fn words(&mut self, place: Place, text: &str, cx: &mut Context<Self>) -> Div {
		let view = self.texts.entry(place).or_insert_with(|| {
			cx.new(|cx| {
				let view = Markdown::new(crate::text::task::copy_code(cx), cx);
				let mut view = view.strong_links();
				view.set_text(text, cx);
				view
			})
		});
		div()
			.max_w(px(620.))
			.type_size(14., 21.)
			.text_pretty()
			.child(view.clone())
	}

	fn writer(&self, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let state = self.state.read(cx);
		let name = state.world.bot(self.bot).map(|bot| bot.name.clone());
		let inside = state.inside(self.bot);
		let at_work = self.is_working(cx) || inside.queued;
		let stops = at_work && self.field.read(cx).is_empty();
		let go = if stops {
			icon_button("stop", IconName::Stop, text::stop(cx))
				.key("esc")
				.on_click(cx.listener(|this, _, _, cx| {
					this.state.read(cx).send_bots(BotCommand::Stop(this.bot));
				}))
		} else {
			icon_button("send", IconName::Enter, text::send(cx))
				.on_click(cx.listener(|this, _, window, cx| this.say(window, cx)))
		};
		let go = go
			.size(30., 14.)
			.radius(15.)
			.background(theme.fill_3)
			.color(theme.text_1)
			.hint(HintSide::Above, HintAlign::Right);
		let now = inside.agent.zip(inside.model.clone());
		let writer = composer(text::write_to(name.as_deref().unwrap_or_default(), cx))
			.field(&self.field)
			.children(model(self.bot, now, &self.state, cx))
			.map(|composer| bring::actions(composer, &self.bring, cx))
			.action(go);
		let above = if self.bring.read(cx).is_open() {
			8.
		} else {
			16.
		};
		column(bring::lit_by_files(div(), cx).child(writer))
			.mt(px(above))
			.mb(px(14.))
	}
}

impl Render for TalkView {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let sidebar_open = self.state.read(cx).sidebar_open;
		let (width, _) = widths(window, sidebar_open, self.beside.map(|(_, width)| width));
		let narrow = width < NARROW;
		let name = self.state.read(cx).world.bot(self.bot);
		let name = name.map_or_else(String::new, |bot| text::talk_with(&bot.name, cx));
		let menu = column(div().min_h_0().flex().flex_col().child(self.bring.clone()))
			.flex_shrink_1()
			.min_h_0()
			.when(self.bring.read(cx).is_open(), |menu| menu.pt(px(14.)));
		bring::takes_files(pane(true, cx), &self.bring)
			.id("talk")
			.role(gpui::Role::Group)
			.aria_label(name)
			.size_full()
			.child(
				list(
					self.list.clone(),
					cx.processor(move |this, index, _, cx| this.row(index, narrow, cx)),
				)
				.flex_1()
				.min_h_0(),
			)
			.child(menu)
			.child(self.writer(cx))
	}
}

/// What sits under the conversation, as wide as it reads well.
fn column(content: Div) -> Div {
	div()
		.flex_none()
		.flex()
		.justify_center()
		.px(px(28.))
		.child(content.w_full().min_w_0().max_w(px(720.)))
}
