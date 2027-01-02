//! What is brought into a message: the menu that opens while writing `@` or `/`, and what is pasted
//! or dropped.
//!
//! Any composer can have one: it makes a [`Bring`] for its field, draws it over the composer, puts
//! [`actions`] before its own and sends [`Bring::written`].

mod item;
mod lines;
mod lists;
pub mod mention;
#[cfg(test)]
mod tests;

use std::{collections::VecDeque, sync::Arc};

use astreo_engine::{
	Bot, BotId, Command, ProjectId, Reach, TaskId, Written,
	reach::{Beside, Dropped},
};
use astreo_ui::{
	ActiveTheme, Composer, Field, FieldEvent, HintAlign, HintSide, IconName, MenuKey, TextExt,
	can_dictate, float, icon_button,
};
use gpui::{
	AnyElement, App, BoxShadow, ClipboardEntry, Context, Div, Entity, ExternalPaths, Focusable,
	Role, ScrollHandle, SharedString, Stateful, Subscription, Window, div, prelude::*, px,
};

use self::{
	item::Item,
	lines::{Lines, Read},
};
use crate::{
	AppState, Changed,
	actions::Bring as BringHere,
	find::{Finder, Place},
	keys,
	reach::{Thing, key_of_file},
	text::{search as text, task as task_text},
};

pub struct Bring {
	state: Entity<AppState>,
	field: Entity<Field>,
	beside: Beside,
	/// Who it is written to, when it is a bot. Nobody is brought to itself.
	reader: Option<BotId>,
	tab: Tab,
	/// What is written after the `@`, or nothing while the menu is closed.
	asked: Option<String>,
	groups: Vec<Group>,
	/// The name that `groups` are for.
	answered: String,
	/// Enter came before the answer.
	is_hurried: bool,
	/// Which of all the groups' things.
	chosen: usize,
	lines: Option<Lines>,
	finder: Finder,
	/// Where to look besides the files, until something of it changes.
	places: Option<Arc<[Place<Thing>]>>,
	scroll: ScrollHandle,
	has_asked_for_all: bool,
	/// What was pasted and is still being copied, in order.
	waiting: VecDeque<u64>,
	/// What the message said when the person sent it, while it waits for what was pasted.
	sent: Option<String>,
	_subscriptions: [Subscription; 2],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Tab {
	#[default]
	All,
	Files,
	Agents,
	Tasks,
	Web,
}

struct Group {
	name: Option<&'static str>,
	items: Vec<Item>,
}

/// How many of each kind show next to the others, before anything is written.
const FEW: usize = 2;
const MANY: usize = 50;
/// What a message of a task brings most is from the task.
const OF_THE_TASK: f32 = 0.5;
const IN_THE_PROJECT: f32 = 0.1;

impl Bring {
	pub fn new(
		state: Entity<AppState>,
		field: Entity<Field>,
		beside: Beside,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let subscriptions = [
			cx.subscribe_in(&state, window, |this, _, event, window, cx| {
				if matches!(event, Changed::Reach) {
					this.put_copied(window, cx);
				}
				let is_about_this = match event {
					Changed::Changes(task) => this.task() == Some(*task),
					Changed::World | Changed::Reach | Changed::Settings | Changed::Agents => true,
					_ => false,
				};
				if is_about_this {
					this.places = None;
					this.ask(window, cx);
				}
			}),
			cx.subscribe_in(&field, window, |this, field, event, window, cx| {
				match event {
					FieldEvent::Queried => this.hear(window, cx),
					FieldEvent::Menu(key) => this.press(*key, window, cx),
					FieldEvent::Pasted(entries) => this.take(entries, window, cx),
					// Going to another window and back leaves it as it was.
					FieldEvent::Blurred if window.is_window_active() => {
						field.update(cx, |field, cx| field.end_query(cx));
					}
					_ => {}
				}
			}),
		];
		Self {
			state,
			field,
			beside,
			reader: None,
			tab: Tab::All,
			asked: None,
			groups: Vec::new(),
			answered: String::new(),
			is_hurried: false,
			chosen: 0,
			lines: None,
			finder: Finder::default(),
			places: None,
			scroll: ScrollHandle::new(),
			has_asked_for_all: false,
			waiting: VecDeque::new(),
			sent: None,
			_subscriptions: subscriptions,
		}
	}

	pub fn read_by(mut self, bot: Option<BotId>) -> Self {
		self.reader = bot;
		self
	}

	pub fn is_open(&self) -> bool {
		self.lines.is_some()
			|| self.asked.is_some() && (self.tab != Tab::All || !self.groups.is_empty())
	}

	/// What was pasted is not all there yet, so the message can't go.
	pub fn is_waiting(&self) -> bool {
		!self.waiting.is_empty()
	}

	/// The person sends the message. False while it has to wait for what was pasted: it goes by
	/// itself once that is there, which [`goes_now`](Self::goes_now) says.
	pub fn may_go(&mut self, cx: &App) -> bool {
		self.sent = self.is_waiting().then(|| self.field.read(cx).text());
		self.sent.is_none()
	}

	/// Whether the message that waited goes now. Not if the person has written something else since,
	/// or what was pasted could not be kept: then it has to be sent again.
	pub fn goes_now(&mut self, cx: &App) -> bool {
		!self.is_waiting() && self.sent.take() == Some(self.field.read(cx).text())
	}

	/// What can be brought is of something else, like the project a task would start in.
	pub fn set_beside(&mut self, beside: Beside, cx: &mut Context<Self>) {
		if self.beside != beside {
			self.beside = beside;
			self.sent = None;
			self.places = None;
			self.has_asked_for_all = false;
			cx.notify();
		}
	}

	/// What the field says, with what was brought as what it is.
	pub fn written(&self, cx: &App) -> Written {
		mention::written(self.field.read(cx).pieces()).trimmed()
	}

	fn bots<'a>(&self, all: &'a [Arc<Bot>]) -> impl Iterator<Item = &'a Arc<Bot>> + use<'a> {
		let reader = self.reader;
		all.iter().filter(move |bot| Some(bot.id) != reader)
	}

	fn task(&self) -> Option<TaskId> {
		match self.beside {
			Beside::Task(task) => Some(task),
			_ => None,
		}
	}

	fn project(&self, cx: &App) -> Option<ProjectId> {
		match self.beside {
			Beside::Task(task) => Some(self.state.read(cx).world.task(task)?.project),
			Beside::Project(project) => Some(project),
			Beside::Nothing => None,
		}
	}
}

/// What is pasted and dropped.
impl Bring {
	pub fn take(
		&mut self,
		entries: &[ClipboardEntry],
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		for entry in entries {
			match entry {
				ClipboardEntry::ExternalPaths(paths) => self.take_files(paths, window, cx),
				ClipboardEntry::Image(image) => {
					let name = format!("{}.{}", text::picture(cx), image.format.extension());
					let bytes = image.bytes.clone().into();
					self.keep(Dropped::Picture { name, bytes }, cx);
				}
				ClipboardEntry::String(_) => {}
			}
		}
	}

	pub fn take_files(
		&mut self,
		paths: &ExternalPaths,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		self.field.focus_handle(cx).focus(window, cx);
		let paths = paths.paths().to_vec();
		if self.task().is_some() {
			for path in paths {
				self.keep(Dropped::File(path), cx);
			}
			return;
		}
		// Where a task starts, a folder is one more project, as in the rest of the window.
		let sorted = cx.background_spawn(async move {
			let (folders, files): (Vec<_>, Vec<_>) =
				paths.into_iter().partition(|path| path.is_dir());
			(folders, files)
		});
		cx.spawn(async move |this, cx| {
			let (folders, files) = sorted.await;
			this.update(cx, |this, cx| {
				if !folders.is_empty() {
					this.state.read(cx).send(Command::AddProjects(folders));
				}
				for path in files {
					this.keep(Dropped::File(path), cx);
				}
			})
			.ok();
		})
		.detach();
	}

	fn keep(&mut self, what: Dropped, cx: &mut Context<Self>) {
		let beside = self.beside;
		let ticket = self.state.update(cx, |state, _| state.copy(beside, what));
		self.waiting.push_back(ticket);
		cx.notify();
	}

	/// Puts in the text what is already there, in the order it was given.
	fn put_copied(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		while let Some(ticket) = self.waiting.front().copied() {
			let Some(brought) = self.state.update(cx, |state, _| state.take_copied(ticket)) else {
				return;
			};
			self.waiting.pop_front();
			let sent = self.sent.take();
			if let Some(brought) = brought {
				let mention = mention::mention(&brought, cx);
				self.sent = self.field.update(cx, |field, cx| {
					let is_same = sent == Some(field.text());
					field.end_query(cx);
					field.insert_mention(mention, window, cx);
					is_same.then(|| field.text())
				});
			}
			cx.notify();
		}
	}
}

/// What the person does in it.
impl Bring {
	fn items(&self) -> impl Iterator<Item = &Item> {
		self.groups.iter().flat_map(|group| &group.items)
	}

	fn chosen_item(&self) -> Option<&Item> {
		self.items().nth(self.chosen)
	}

	fn point_at(&mut self, index: usize) {
		self.chosen = index;
		// The names of the groups are in the list too.
		let mut place = 0;
		let mut left = index;
		for group in &self.groups {
			let has_name = usize::from(group.name.is_some());
			if left < group.items.len() {
				place += if left == 0 { 0 } else { left + has_name };
				break;
			}
			left -= group.items.len();
			place += group.items.len() + has_name;
		}
		self.scroll.scroll_to_item(place);
	}

	fn press(&mut self, key: MenuKey, window: &mut Window, cx: &mut Context<Self>) {
		if let Some(lines) = &mut self.lines {
			match key {
				MenuKey::Up | MenuKey::Down => {
					let path = lines.path.clone();
					let count = self.lines_of(&path, cx).flatten().map_or(0, |it| it.len());
					if let Some(lines) = &mut self.lines {
						lines.step(key == MenuKey::Down, count);
					}
					cx.notify();
				}
				MenuKey::Right => self.go_in(cx),
				MenuKey::Enter => self.choose(window, cx),
				MenuKey::Escape => self.leave_lines(cx),
				MenuKey::Tab => {}
			}
			return;
		}
		match key {
			MenuKey::Up | MenuKey::Down => {
				let count = self.items().count();
				if count > 0 {
					let ahead = if key == MenuKey::Down { 1 } else { count - 1 };
					self.point_at((self.chosen + ahead) % count);
					cx.notify();
				}
			}
			MenuKey::Right => self.go_in(cx),
			MenuKey::Enter => self.choose(window, cx),
			MenuKey::Tab => {
				let tabs = self.tabs(cx);
				let at = tabs.iter().position(|(tab, _)| *tab == self.tab);
				let next = tabs[(at.unwrap_or(0) + 1) % tabs.len()].0;
				self.turn_to(next, window, cx);
			}
			// The field already left the name.
			MenuKey::Escape => {}
		}
	}

	fn tabs(&self, cx: &App) -> Vec<(Tab, &'static str)> {
		let state = self.state.read(cx);
		let has_bots = self.bots(&state.world.bots).next().is_some();
		let has_agents = has_bots || !state.agents.mine.is_empty();
		[
			(Tab::All, text::everything(cx), true),
			(Tab::Files, text::files(cx), self.beside != Beside::Nothing),
			(Tab::Agents, text::agents(cx), has_agents),
			(Tab::Tasks, text::tasks(cx), true),
			(Tab::Web, text::web(cx), true),
		]
		.into_iter()
		.filter_map(|(tab, name, is_there)| is_there.then_some((tab, name)))
		.collect()
	}

	fn turn_to(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
		self.tab = tab;
		self.chosen = 0;
		self.places = None;
		self.tell_field(cx);
		self.ask(window, cx);
		cx.notify();
	}

	/// To the lines of a file, and there to take more than one.
	fn go_in(&mut self, cx: &mut Context<Self>) {
		if let Some(lines) = &mut self.lines {
			lines.take_more();
			cx.notify();
			return;
		}
		let Some((path, chosen)) = self.chosen_item().and_then(Item::lines) else {
			return;
		};
		let path = path.to_owned();
		self.lines = Some(Lines::new(path.clone(), chosen));
		let beside = self.beside;
		self.state
			.read(cx)
			.send(Command::Reach(Reach::Lines { beside, path }));
		self.tell_field(cx);
		cx.notify();
	}

	fn leave_lines(&mut self, cx: &mut Context<Self>) {
		self.lines = None;
		self.tell_field(cx);
		cx.notify();
	}

	fn lines_of(&self, path: &str, cx: &App) -> Read {
		let read = self.state.read(cx).reach.lines.as_ref()?;
		(read.beside == self.beside && read.path == path).then(|| read.lines.clone())
	}

	fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let (brought, key) = if let Some(lines) = &self.lines {
			let count = self
				.lines_of(&lines.path, cx)
				.flatten()
				.map_or(0, |lines| lines.len());
			let key = self
				.project(cx)
				.map(|project| key_of_file(project, &lines.path));
			(lines.brought(count), key.unwrap_or_default())
		} else if self.asked.as_ref() != Some(&self.answered) {
			self.is_hurried = true;
			return;
		} else {
			let item = self.chosen_item();
			let key = item.map(|item| item.key.clone()).unwrap_or_default();
			(item.map(|item| item.brought.clone()), key)
		};
		let Some(brought) = brought else {
			return;
		};
		self.state.read(cx).used(key);
		let mention = mention::mention(&brought, cx);
		self.field
			.update(cx, |field, cx| field.insert_mention(mention, window, cx));
	}
}

/// What brings things to the message, for the composer of a [`Bring`]: its menu and the voice.
pub fn actions(composer: Composer, bring: &Entity<Bring>, cx: &App) -> Composer {
	let field = bring.read(cx).field.clone();
	composer
		.action(button(bring, cx))
		.when(can_dictate(), |composer| {
			composer.action(
				icon_button("dictate", IconName::Microphone, task_text::dictate(cx))
					.size(30., 14.)
					.hint(HintSide::Above, HintAlign::Right)
					.on_click(move |_, window, cx| {
						field.update(cx, |field, cx| field.dictate(window, cx));
					}),
			)
		})
}

impl Bring {
	/// Puts the keyboard in the writer with the menu open, as typing «@» there does.
	fn come_to_write(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let is_open = self.is_open();
		let field = self.field.clone();
		field.focus_handle(cx).focus(window, cx);
		if !is_open {
			field.update(cx, |field, cx| field.start_query('@', window, cx));
		}
	}
}

/// What opens the menu with the mouse.
fn button(bring: &Entity<Bring>, cx: &App) -> impl IntoElement + use<> {
	let (is_open, field) = (bring.read(cx).is_open(), bring.read(cx).field.clone());
	let button = icon_button("bring", IconName::Mention, task_text::bring(cx))
		.size(30., 14.)
		.key(keys::name(&BringHere, cx))
		.hint(HintSide::Above, HintAlign::Right)
		.background(if is_open {
			cx.theme().fill_3
		} else {
			gpui::transparent_black()
		})
		.on_click(move |_, window, cx| {
			field.focus_handle(cx).focus(window, cx);
			field.update(cx, |field, cx| {
				if is_open {
					field.end_query(cx);
				} else {
					field.start_query('@', window, cx);
				}
			});
		});
	keeps_keyboard(div()).child(button)
}

/// A click in `area` leaves the keyboard in the field: without it, the menu closes before the click.
fn keeps_keyboard(area: Div) -> Div {
	area.capture_any_mouse_down(|_, window, _| window.prevent_default())
}

/// Takes the files that are dropped on `area`, which is where the composer is.
pub fn takes_files(area: Div, bring: &Entity<Bring>) -> Div {
	let (bring, asked) = (bring.clone(), bring.clone());
	area.group(DROP)
		.on_action(move |_: &BringHere, window, cx| {
			asked.update(cx, |bring, cx| bring.come_to_write(window, cx));
		})
		.on_drop(move |paths: &ExternalPaths, window, cx| {
			bring.update(cx, |bring, cx| bring.take_files(paths, window, cx));
		})
}

/// Shows that what is being dragged can be dropped, around the composer.
pub fn lit_by_files(composer: Div, cx: &App) -> Div {
	let accent = cx.theme().accent;
	composer
		.rounded(px(16.))
		.group_drag_over::<ExternalPaths>(DROP, move |style| {
			style.shadow(vec![
				BoxShadow::new(px(0.), px(0.), accent).spread_radius(px(1.5)),
			])
		})
}

const DROP: &str = "takes-files";

fn hints(cx: &App) -> Div {
	let theme = cx.theme();
	div()
		.flex_none()
		.flex()
		.items_center()
		.gap(px(16.))
		.h(px(33.))
		.mt(px(6.))
		.px(px(10.))
		.border_t_1()
		.border_color(theme.line_1)
		.small()
		.text_color(theme.text_3)
}

impl Bring {
	/// What a key does, which also does it with the mouse.
	fn hint(
		&self,
		id: &'static str,
		key: &str,
		name: &str,
		act: fn(&mut Self, &mut Window, &mut Context<Self>),
		cx: &Context<Self>,
	) -> Stateful<Div> {
		let ink = cx.theme().text_2;
		div()
			.id(id)
			.role(Role::Button)
			.hover(|style| style.text_color(ink))
			.child(format!("{key} {name}"))
			.on_click(cx.listener(move |this, _, window, cx| act(this, window, cx)))
	}

	fn render_tabs(&self, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let tabs = self.tabs(cx).into_iter().map(|(tab, name)| {
			let is_on = tab == self.tab;
			div()
				.id(name)
				.role(Role::Tab)
				.aria_label(name)
				.aria_selected(is_on)
				.flex_none()
				.h(px(26.))
				.px(px(10.))
				.flex()
				.items_center()
				.rounded(px(7.))
				.weight(500.)
				.text_color(theme.text_2)
				.map(|button| {
					if is_on {
						button.bg(theme.fill_3).text_color(theme.text_1)
					} else {
						button.hover(|style| style.bg(theme.fill_1))
					}
				})
				.child(name)
				.on_click(cx.listener(move |this, _, window, cx| this.turn_to(tab, window, cx)))
		});
		div()
			.flex_none()
			.flex()
			.items_center()
			.gap(px(2.))
			.pt(px(2.))
			.px(px(2.))
			.pb(px(8.))
			.mb(px(4.))
			.border_b_1()
			.border_color(theme.line_1)
			.children(tabs)
			.child(
				div()
					.ml_auto()
					.min_w_0()
					.truncate()
					.pr(px(8.))
					.small()
					.text_color(theme.text_3)
					.child(format!("⇥ {}", text::change(cx))),
			)
	}

	fn render_item(&self, item: &Item, index: usize, cx: &mut Context<Self>) -> Stateful<Div> {
		let is_chosen = index == self.chosen;
		div()
			.id(index)
			.role(Role::ListBoxOption)
			.aria_label(item.name().clone())
			.aria_selected(is_chosen)
			.flex_none()
			.flex()
			.items_center()
			.gap(px(10.))
			.h(px(34.))
			.px(px(10.))
			.rounded(px(8.))
			.when(is_chosen, |row| row.bg(cx.theme().fill_3))
			.children(item.render(is_chosen, cx))
			.on_mouse_move(cx.listener(move |this, _, _, cx| {
				if this.chosen != index {
					this.chosen = index;
					cx.notify();
				}
			}))
			.on_click(cx.listener(move |this, _, window, cx| {
				this.chosen = index;
				this.choose(window, cx);
			}))
	}

	fn render_list(&self, cx: &mut Context<Self>) -> Stateful<Div> {
		let theme = cx.theme();
		let mut rows: Vec<AnyElement> = Vec::new();
		let mut index = 0;
		let last = self.groups.len().saturating_sub(1);
		for (place, group) in self.groups.iter().enumerate() {
			rows.extend(group.name.map(|name| {
				div()
					.flex_none()
					.h(px(26.))
					.px(px(10.))
					.type_size(12., 26.)
					.weight(500.)
					.text_color(theme.text_3)
					.child(name)
					.into_any_element()
			}));
			let end = index + group.items.len();
			for item in &group.items {
				let is_last = index + 1 == end && place != last;
				let row = self.render_item(item, index, cx);
				rows.push(row.when(is_last, |row| row.mb(px(6.))).into_any_element());
				index += 1;
			}
		}
		let nothing: Option<SharedString> = self.groups.is_empty().then(|| {
			let asked = self.asked.as_deref().unwrap_or_default().trim();
			match self.tab {
				Tab::Web => text::write_address(cx).into(),
				_ if asked.is_empty() => text::nothing_to_bring(cx).into(),
				_ => text::nothing(asked, cx).into(),
			}
		});
		div()
			.id("bring")
			.role(Role::ListBox)
			.aria_label(task_text::bring(cx))
			.min_h_0()
			.max_h(px(442.))
			.overflow_y_scroll()
			.track_scroll(&self.scroll)
			.flex()
			.flex_col()
			.children(rows)
			.children(nothing.map(|nothing| {
				div()
					.flex_none()
					.h(px(34.))
					.px(px(10.))
					.flex()
					.items_center()
					.text_color(theme.text_3)
					.child(nothing)
			}))
	}
}

impl Render for Bring {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		if !self.is_open() {
			return div();
		}
		let menu = keeps_keyboard(float(cx))
			.min_h_0()
			.flex()
			.flex_col()
			.p(px(6.))
			.rounded(px(14.));
		if let Some(lines) = &self.lines {
			return menu.child(self.render_lines(lines, cx));
		}
		let is_asked = self
			.asked
			.as_deref()
			.is_some_and(|it| !it.trim().is_empty());
		let has_lines = self
			.chosen_item()
			.is_some_and(|item| item.lines().is_some());
		menu.when(!is_asked || self.tab != Tab::All, |menu| {
			menu.child(self.render_tabs(cx))
		})
		.child(self.render_list(cx))
		.when(is_asked && !self.groups.is_empty(), |menu| {
			menu.child(
				hints(cx)
					.child(self.hint("bring-it", "⏎", text::bring_it(cx), Self::choose, cx))
					.when(has_lines, |hints| {
						hints.child(self.hint(
							"choose-lines",
							"→",
							text::choose_lines(cx),
							|this, _, cx| this.go_in(cx),
							cx,
						))
					}),
			)
		})
	}
}
