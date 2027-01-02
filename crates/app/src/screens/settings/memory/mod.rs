//! What is remembered from one conversation to the next: of the person, of each project and of each
//! bot. Every line can be changed or forgotten, and what somebody else wrote or wants to write is
//! apart until the person has seen it.

mod lines;
mod news;

use std::{
	cmp::Reverse,
	collections::HashMap,
	time::{Duration, Instant, SystemTime},
};

use astreo_engine::{
	LineId, ProjectId,
	bots::{BotCommand, Keeps, Memory, NotKept, Owner, Source},
};
use astreo_ui::{
	ActiveTheme, Field, FieldEvent, HintAlign, HintSide, IconName, TextExt, choice, dot, edge,
	field_area, focus, hint, icon, icon_button, person_face, spot, tile,
};
use gpui::{
	Animation, AnimationExt, AnyElement, App, BoxShadow, Context, Div, Entity, FocusHandle,
	Focusable, KeyDownEvent, Render, Role, ScrollHandle, SharedString, Stateful, Subscription,
	Window, div, prelude::*, px, relative,
};

use self::lines::Row;
use super::page;
use crate::{
	AppState, Changed, Screen,
	actions::UndoClose,
	look,
	text::{bots as bot_words, common, project::grouped, settings as words},
};

/// The menu has the page once it is built.
pub(super) const BUILT: bool = true;

/// What was in sight for less than this was not read.
const READ: Duration = Duration::from_secs(1);
/// How full a memory has to be for its bar to say so.
const NEARLY_FULL: f32 = 0.9;
/// The tabs that fit at once. With more, the last in sight is cut in half, to tell that there are.
const TABS: usize = 10;
/// The letters of a name that fit under its picture.
const FITS: usize = 10;
const FILLS: Duration = Duration::from_millis(250);
const FADES: Duration = Duration::from_millis(160);

/// The names of what can be changed here, to find it.
pub(super) fn settings(cx: &App) -> Vec<SharedString> {
	vec![words::when_it_keeps(cx).into(), words::remembers(cx).into()]
}

pub(super) struct MemoryPage {
	state: Entity<AppState>,
	focus: FocusHandle,
	owner: Owner,
	/// Since when the memory of that owner is in sight.
	since: Instant,
	opened: SystemTime,
	/// The ones that remember more go first. It is as it was when the page opened, so nothing moves
	/// while the person reads.
	projects: Vec<ProjectId>,
	tabs: HashMap<Owner, FocusHandle>,
	tabs_scroll: ScrollHandle,
	rows: Vec<Row>,
	scroll: ScrollHandle,
	/// The row the keyboard is in.
	reached: Option<LineId>,
	/// All that is new is in sight, and not only the first ones.
	shows_all: bool,
	/// What holds the buttons of each new thing, to know when the keyboard is in it.
	news: HashMap<LineId, FocusHandle>,
	said: Entity<Field>,
	/// What could not be left as the person wanted, and why. Without a line, what they say below.
	refused: Option<(Option<LineId>, String)>,
	fullness: Moves,
	fade: Moves,
	_subscriptions: [Subscription; 2],
}

/// A number that goes to its new value little by little.
#[derive(Clone, Copy, Default)]
struct Moves {
	from: f32,
	to: f32,
	turns: u64,
}

impl Moves {
	fn at(value: f32) -> Self {
		Self {
			from: value,
			to: value,
			turns: 0,
		}
	}

	fn go(&mut self, to: f32) {
		if self.to != to {
			(self.from, self.to) = (self.to, to);
			self.turns += 1;
		}
	}

	fn on<E: IntoElement + 'static>(
		self,
		id: &'static str,
		time: Duration,
		element: E,
		put: impl Fn(E, f32) -> E + 'static,
		cx: &App,
	) -> AnyElement {
		if self.turns == 0 || cx.reduce_motion() {
			return put(element, self.to).into_any_element();
		}
		let slows = |share: f32| 1. - (1. - share).powi(2);
		element
			.with_animation(
				(id, self.turns),
				Animation::new(time).with_easing(slows),
				move |element, at| put(element, self.from + (self.to - self.from) * at),
			)
			.into_any_element()
	}
}

/// Who something came from, and the way to where it was said while it is there.
struct Origin {
	name: SharedString,
	to: Option<Screen>,
}

impl MemoryPage {
	pub(super) fn new(
		state: Entity<AppState>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let said = cx.new(|cx| {
			Field::new(window, cx)
				.label(words::tell_it(cx))
				.placeholder(words::tell_it(cx))
				.type_size(14., 20.)
				.rows(1, 4)
				.unbroken()
		});
		let subscriptions = [
			cx.subscribe_in(&state, window, |this, _, event, window, cx| match event {
				Changed::Memory | Changed::World => this.follow(window, cx),
				Changed::Settings => {
					let tell_it = words::tell_it(cx);
					this.said
						.update(cx, |said, cx| said.set_placeholder(tell_it, cx));
					cx.notify();
				}
				Changed::Time => cx.notify(),
				_ => {}
			}),
			cx.subscribe_in(&said, window, |this, _, event, window, cx| match event {
				FieldEvent::Changed => this.excuse(None, cx),
				FieldEvent::Sent => this.tell(window, cx),
				_ => {}
			}),
		];
		// What the person wrote and did not leave with enter counts when they close it.
		cx.on_release(|this, cx| this.leave(cx)).detach();
		let now = state.read(cx);
		let mut projects: Vec<_> = now.world.projects.iter().map(|it| it.id).collect();
		projects.sort_by_key(|id| Reverse(now.memory.room(Owner::Project(*id)).used));
		let (opened, keeps) = (now.now, now.memory.keeps);
		let mut page = Self {
			state,
			focus: cx.focus_handle(),
			owner: Owner::Person,
			since: Instant::now(),
			opened,
			projects,
			tabs: HashMap::new(),
			tabs_scroll: ScrollHandle::new(),
			rows: Vec::new(),
			scroll: ScrollHandle::new(),
			reached: None,
			shows_all: false,
			news: HashMap::new(),
			said,
			refused: None,
			fullness: Moves::default(),
			fade: Moves::at(strength(keeps)),
			_subscriptions: subscriptions,
		};
		page.follow(window, cx);
		page.fullness = Moves::at(page.fullness.to);
		page
	}

	/// Everybody with a memory, in the order they are shown.
	fn owners(&self, cx: &App) -> Vec<Owner> {
		let world = &self.state.read(cx).world;
		let known = self.projects.iter().copied();
		let known = known.filter(|id| world.project(*id).is_some());
		let others = world.projects.iter().map(|it| it.id);
		let others = others.filter(|id| !self.projects.contains(id));
		[Owner::Person]
			.into_iter()
			.chain(known.chain(others).map(Owner::Project))
			.chain(world.bots.iter().map(|it| Owner::Bot(it.id)))
			.collect()
	}

	/// Takes what the memory of the owner is now.
	fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let owners = self.owners(cx);
		if !owners.contains(&self.owner) {
			self.owner = Owner::Person;
			self.start(window, cx);
			return;
		}
		self.tabs.retain(|owner, _| owners.contains(owner));
		for owner in owners {
			let tab = self.tabs.entry(owner);
			tab.or_insert_with(|| cx.focus_handle());
		}
		let memory = self.state.read(cx).memory.clone();
		self.follow_lines(&memory, window, cx);
		self.follow_news(&memory, cx);
		let part = self.used(&memory) as f32 / self.owner.room() as f32;
		self.fullness.go((part * 100.).round() / 100.);
		self.fade.go(strength(memory.keeps));
		cx.notify();
	}

	fn show(&mut self, owner: Owner, window: &mut Window, cx: &mut Context<Self>) {
		if self.owner != owner {
			for index in 0..self.rows.len() {
				let id = Some(self.rows[index].line.id);
				let kept = self.keep(index, cx);
				// What can't be kept stays here, with why, and not lost.
				if !kept && self.refused.as_ref().is_some_and(|it| it.0 == id) {
					self.scroll.scroll_to_item(index);
					return;
				}
			}
			self.leave(cx);
			self.owner = owner;
			self.start(window, cx);
		}
	}

	fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		self.since = Instant::now();
		self.rows.clear();
		self.news.clear();
		(self.shows_all, self.refused, self.reached) = (false, None, None);
		self.scroll = ScrollHandle::new();
		self.follow(window, cx);
		let owners = self.owners(cx);
		let place = owners.iter().position(|it| *it == self.owner);
		let place = place.unwrap_or_default();
		let lines = (0..=place).filter(|index| starts_kind(&owners, *index));
		self.tabs_scroll.scroll_to_item(place + lines.count());
	}

	/// Before something else is in sight.
	fn leave(&mut self, cx: &mut App) {
		for index in 0..self.rows.len() {
			_ = self.keep_row(index, cx);
		}
		if self.since.elapsed() >= READ {
			let state = self.state.read(cx);
			if state.memory.news(self.owner).next().is_some() {
				state.send_bots(BotCommand::SeeMemory(self.owner));
			}
		}
	}

	fn tell(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let text = self.said.read(cx).text();
		let owner = self.owner;
		let checked = self.state.read(cx).memory.check(owner, None, &text);
		match checked {
			Ok(()) => {
				self.state.read(cx).send_bots(BotCommand::Write {
					owner,
					line: None,
					text,
				});
				self.said.update(cx, |said, cx| said.clear(window, cx));
				self.scroll.scroll_to_item(0);
			}
			Err(why) => self.refuse(None, why, &text, cx),
		}
	}

	fn refuse(&mut self, line: Option<LineId>, why: NotKept, text: &str, cx: &mut Context<Self>) {
		let memory = &self.state.read(cx).memory;
		let why = match why {
			NotKept::Known => words::known_already(cx).to_owned(),
			NotKept::Secret => words::like_a_key(cx).to_owned(),
			NotKept::NoRoom => {
				let room = memory.room(self.owner);
				let was = line.and_then(|line| memory.line(line));
				let was = was.map_or(0, |line| line.text.chars().count());
				let wanted = room.used - was + text.trim().chars().count();
				words::too_long(wanted.saturating_sub(room.total).max(1), cx)
			}
			NotKept::Empty | NotKept::Gone | NotKept::Never | NotKept::Refused => return,
		};
		self.refused = Some((line, why));
		cx.notify();
	}

	/// What was wrong there is not any more.
	fn excuse(&mut self, line: Option<LineId>, cx: &mut Context<Self>) {
		if self.refused.as_ref().is_some_and(|it| it.0 == line) {
			self.refused = None;
			cx.notify();
		}
	}

	fn why_not(&self, line: Option<LineId>, cx: &App) -> Option<Stateful<Div>> {
		let (_, why) = self.refused.as_ref().filter(|it| it.0 == line)?;
		Some(
			div()
				.id("why-not")
				.role(Role::Alert)
				.aria_label(why.clone())
				.flex_none()
				.small()
				.text_color(cx.theme().warn_ink)
				.child(why.clone()),
		)
	}

	/// Takes back the last thing the person did here. With nothing left, the key is of the app again.
	fn undo_last(&mut self, _: &UndoClose, _: &mut Window, cx: &mut Context<Self>) {
		let state = self.state.read(cx);
		let mut changes = state.memory.changes.iter();
		let last = changes
			.find(|it| it.owner == self.owner && !it.is_news && it.at >= self.opened)
			.map(|it| it.id);
		match last {
			Some(last) => state.send_bots(BotCommand::Undo(last)),
			None => cx.propagate(),
		}
	}

	fn origin(&self, source: Source, cx: &App) -> Option<Origin> {
		let state = self.state.read(cx);
		let (name, to) = match source {
			Source::Person => return None,
			Source::Bot(id) => match state.world.bot(id) {
				Some(bot) => (bot.name.clone(), Some(Screen::Bot(id))),
				None => (words::some_bot(cx).into(), None),
			},
			Source::Task(id) => match state.world.task(id) {
				Some(task) => (task.title.clone(), Some(Screen::Task(id))),
				None => {
					let name = state.memory.task_name(id);
					(name.unwrap_or(words::some_task(cx)).to_owned(), None)
				}
			},
		};
		Some(Origin {
			name: name.into(),
			to,
		})
	}

	/// The way to where it was said, with its name. If that is not there any more, only the name.
	fn to_origin(
		&self,
		id: LineId,
		source: Source,
		tab_stop: bool,
		cx: &mut Context<Self>,
	) -> Option<AnyElement> {
		let theme = cx.theme();
		let Origin { name, to } = self.origin(source, cx)?;
		let id = ("origin", id.0 as u64);
		let Some(screen) = to else {
			return Some(
				hint(id, name)
					.note(words::not_there(cx))
					.side(HintSide::Above)
					.align(HintAlign::Right)
					.child(
						div()
							.size(px(28.))
							.flex()
							.items_center()
							.justify_center()
							.child(icon(IconName::Comment).size(14.).color(theme.text_3)),
					)
					.into_any_element(),
			);
		};
		Some(
			icon_button(id, IconName::Comment, words::to_conversation(cx))
				.note(name)
				.over(theme.fill_2)
				.hint(HintSide::Above, HintAlign::Right)
				.tab_stop(tab_stop)
				.on_click(cx.listener(move |this, _, _, cx| {
					this.state.update(cx, |state, cx| {
						state.show_layer(None, cx);
						state.open(screen, cx);
					});
				}))
				.into_any_element(),
		)
	}

	/// «ahora» and «9:00» today, and then the day.
	fn when(&self, at: SystemTime, cx: &App) -> String {
		let now = self.state.read(cx).now;
		let day = bot_words::short_date(at, cx);
		if at > now || day == bot_words::short_date(now, cx) {
			common::ago(at, now, cx)
		} else {
			day
		}
	}

	fn choose_tab(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
		if event.keystroke.modifiers.modified() {
			return;
		}
		let owners = self.owners(cx);
		let here = owners.iter().position(|it| *it == self.owner);
		let (here, count) = (here.unwrap_or_default(), owners.len());
		let to = match event.keystroke.key.as_str() {
			"left" => (here + count - 1) % count,
			"right" => (here + 1) % count,
			"home" => 0,
			"end" => count - 1,
			_ => return,
		};
		cx.stop_propagation();
		self.show(owners[to], window, cx);
		if let Some(tab) = self.tabs.get(&owners[to]) {
			window.focus(tab, cx);
		}
	}

	fn whose(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
		let line = cx.theme().line_2;
		let owners = self.owners(cx);
		let mut tabs = Vec::new();
		for (index, owner) in owners.iter().enumerate() {
			if starts_kind(&owners, index) {
				let line = div().flex_none().w(px(1.)).h(px(36.)).mx(px(5.)).bg(line);
				tabs.push(line.into_any_element());
			}
			tabs.push(self.tab(*owner, cx).into_any_element());
		}
		div()
			.id("whose")
			.role(Role::TabList)
			.aria_label(words::whose(cx))
			.flex_none()
			.flex()
			.items_center()
			.mx(px(-6.))
			.overflow_x_scroll()
			.track_scroll(&self.tabs_scroll)
			.on_key_down(cx.listener(Self::choose_tab))
			.children(tabs)
	}

	fn tab(&self, owner: Owner, cx: &mut Context<Self>) -> Stateful<Div> {
		let theme = cx.theme();
		let state = self.state.read(cx);
		let memory = &state.memory;
		let (id, name, face) = match owner {
			Owner::Person => (
				("person", 0),
				words::you(cx).to_owned(),
				person_face(28., cx).into_any_element(),
			),
			Owner::Project(id) => {
				let project = state.world.project(id);
				(
					("project", id.0 as u64),
					project.map(|it| it.name.clone()).unwrap_or_default(),
					div()
						.children(project.map(|it| tile(look::tile(it.look), 28.)))
						.into_any_element(),
				)
			}
			Owner::Bot(id) => {
				let bot = state.world.bot(id);
				(
					("bot", id.0 as u64),
					bot.map(|it| it.name.clone()).unwrap_or_default(),
					div()
						.children(bot.map(|it| look::bot(it, 30., true)))
						.into_any_element(),
				)
			}
		};
		let here = owner == self.owner;
		let has_news =
			memory.waiting(owner).next().is_some() || memory.news(owner).next().is_some();
		let said = if has_news {
			format!("{name}, {}", words::whats_new(cx)).into()
		} else {
			SharedString::from(name.clone())
		};
		let handle = self.tabs.get(&owner).cloned();
		let handle = handle.unwrap_or_else(|| cx.focus_handle());
		div()
			.id(id)
			.role(Role::Tab)
			.aria_label(said)
			.aria_selected(here)
			.track_focus(&handle.tab_index(0).tab_stop(here))
			.relative()
			.flex_1()
			.min_w(px(if self.tabs.len() > TABS { 77. } else { 60. }))
			.max_w(px(96.))
			.h(px(68.))
			.pt(px(8.))
			.px(px(2.))
			.flex()
			.flex_col()
			.items_center()
			.rounded(px(10.))
			.type_size(12., 16.)
			.map(|tab| {
				if here {
					tab.bg(theme.fill_2).text_color(theme.text_1).weight(500.)
				} else {
					tab.text_color(theme.text_2)
						.hover(|style| style.bg(theme.fill_1).text_color(theme.text_1))
				}
			})
			.focus_visible(|style| style.shadow(focus(theme.accent)))
			.child(div().w_full().map(|place| {
				let is_cut = name.chars().count() > FITS;
				let inside = div()
					.w_full()
					.flex()
					.flex_col()
					.items_center()
					.gap(px(7.))
					.child(
						div()
							.h(px(30.))
							.flex()
							.items_center()
							.justify_center()
							.child(face),
					)
					.child(div().max_w_full().truncate().child(name.clone()));
				if is_cut {
					place.child(hint("whole-name", name).child(inside))
				} else {
					place.child(inside)
				}
			}))
			.when(has_news, |tab| {
				let around = BoxShadow::new(px(0.), px(0.), theme.pane).spread_radius(px(2.));
				tab.child(
					dot(theme.accent, 8.)
						.absolute()
						.top(px(8.))
						.left_1_2()
						.ml(px(13.))
						.shadow(vec![around]),
				)
			})
			.on_click(cx.listener(move |this, _, window, cx| this.show(owner, window, cx)))
	}

	fn room(&self, memory: &Memory, cx: &App) -> impl IntoElement + use<> {
		let theme = cx.theme();
		let (used, total) = (self.used(memory), self.owner.room());
		let part = (used as f32 / total as f32).min(1.);
		let said = words::letters_of(&grouped(used as u64, cx), &grouped(total as u64, cx), cx);
		let color = if part >= NEARLY_FULL {
			theme.warn
		} else {
			theme.text_2
		};
		let bar = div().h_full().rounded(px(2.)).bg(color);
		let bar = self.fullness.on(
			"fills",
			FILLS,
			bar,
			|bar, part| bar.w(relative(part.clamp(0., 1.))),
			cx,
		);
		div().ml_auto().child(
			hint("room", said.clone()).align(HintAlign::Right).child(
				div()
					.id("full")
					.role(Role::Meter)
					.aria_label(said)
					.flex()
					.items_center()
					.gap(px(9.))
					.small()
					.tabular()
					.text_color(theme.text_2)
					.child(
						div()
							.w(px(96.))
							.h(px(4.))
							.rounded(px(2.))
							.bg(theme.fill_3)
							.overflow_hidden()
							.child(bar),
					)
					.child(words::share((part * 100.).round() as u32, cx)),
			),
		)
	}

	fn writer(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
		let theme = cx.theme();
		let state = self.state.read(cx);
		let mut bots = state.world.bots.iter();
		let helper = bots.find(|bot| state.inside(bot.id).helper);
		let writing = self.said.focus_handle(cx).is_focused(window);
		let ring = if writing { theme.accent } else { theme.line_2 };
		field_area(&self.said, cx)
			.mt_auto()
			.flex_none()
			.flex()
			.items_center()
			.gap(px(11.))
			.min_h(px(48.))
			.py(px(8.))
			.pl(px(13.))
			.pr(px(8.))
			.rounded(px(14.))
			.bg(theme.raised)
			.shadow(edge(ring))
			.children(helper.map(|bot| look::bot(bot, 22., true)))
			.child(div().flex_1().min_w_0().child(self.said.clone()))
			.children(self.why_not(None, cx))
			.child(
				icon_button("tell", IconName::Enter, words::keep_it(cx))
					.size(30., 14.)
					.radius(15.)
					.background(theme.fill_3)
					.color(theme.text_1)
					.hint(HintSide::Above, HintAlign::Right)
					.on_click(cx.listener(|this, _, window, cx| this.tell(window, cx))),
			)
	}
}

/// Whether the projects or the bots start there, which have a line before them.
fn starts_kind(owners: &[Owner], index: usize) -> bool {
	let kind = |owner: &Owner| std::mem::discriminant(owner);
	index > 0 && kind(&owners[index]) != kind(&owners[index - 1])
}

/// How strong the lines are seen. They rest while nothing is kept.
fn strength(keeps: Keeps) -> f32 {
	if keeps == Keeps::Never { 0.4 } else { 1. }
}

/// What holds the buttons of a row, in sight while the pointer or the keyboard is in it.
fn at_hand(group: &'static str, in_sight: bool) -> Div {
	div().flex_none().flex().gap(px(2.)).when(!in_sight, |it| {
		it.opacity(0.).group_hover(group, |style| style.opacity(1.))
	})
}

impl Render for MemoryPage {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		self.reveal_reached(window, cx);
		let memory = self.state.read(cx).memory.clone();
		let rests = memory.keeps == Keeps::Never;
		let state = self.state.clone();
		let when = choice(
			"when-it-keeps",
			words::when_it_keeps(cx),
			[
				(Keeps::Alone, words::keeps_alone(cx).into()),
				(Keeps::Asks, words::asks_me(cx).into()),
				(Keeps::Never, words::never_keeps(cx).into()),
			],
			memory.keeps,
			move |keeps, _, cx| state.read(cx).send_bots(BotCommand::Keep(keeps)),
			cx,
		);
		let body = div()
			.flex_initial()
			.min_h_0()
			.flex()
			.flex_col()
			.gap(px(20.))
			.children(self.whats_new(&memory, window, cx))
			.child(self.remembered(&memory, window, cx));
		let body = div()
			.relative()
			.flex_initial()
			.min_h_0()
			.flex()
			.flex_col()
			.child(body)
			.when(rests, |body| {
				body.child(div().absolute().inset_0().occlude())
			});
		let body = self
			.fade
			.on("fades", FADES, body, |body, at| body.opacity(at), cx);
		div()
			.size_full()
			.track_focus(&self.focus)
			.on_action(cx.listener(Self::undo_last))
			.child(
				page(words::memory(cx))
					.action(
						div()
							.relative()
							.child(spot(words::when_it_keeps(cx)).inset(-4.))
							.child(when),
					)
					.fills()
					.gap(20.)
					.child(self.whose(cx))
					.child(body)
					.child(self.writer(window, cx)),
			)
	}
}
