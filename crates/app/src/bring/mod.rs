//! What is brought into a message: the menu that opens while writing `@` or `/`, and what is pasted
//! or dropped.
//!
//! Any composer can have one: it makes a [`Bring`] for its field, draws it over the composer, puts
//! [`actions`] before its own and sends [`Bring::written`].

mod item;
mod lines;
pub mod mention;
#[cfg(test)]
mod tests;

use std::{
	collections::{HashSet, VecDeque},
	sync::Arc,
	time::SystemTime,
};

use astreo_engine::{
	AgentRequest, Bot, BotId, Brought, Changes, Command, Fate, ProjectId, Reach, TaskId, TaskState,
	Written,
	reach::{Beside, Dropped, Who, is_address},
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
	item::{Around, Item},
	lines::{Lines, Read},
};
use crate::{
	AppState, Changed,
	actions::Bring as BringHere,
	find::{Finder, Group as Found, Label, Place, Question, Shelf, bytes_of},
	keys,
	reach::{Thing, key_of_bot, key_of_file, key_of_task},
	text::{agents as words, search as text, task as task_text},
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

/// What the menu has.
impl Bring {
	/// The person wrote more of a name, or left it.
	fn hear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let query = self.field.read(cx).query();
		let Some(query) = query else {
			self.close(cx);
			return;
		};
		if self.asked.is_none() {
			self.look_around(cx);
		}
		self.asked = Some(query.text);
		self.lines = None;
		self.ask(window, cx);
	}

	fn close(&mut self, cx: &mut Context<Self>) {
		self.finder.turn();
		self.asked = None;
		self.groups.clear();
		self.lines = None;
		self.tab = Tab::All;
		self.is_hurried = false;
		self.tell_field(cx);
		cx.notify();
	}

	/// Asks the engine for what there is now.
	fn look_around(&mut self, cx: &mut Context<Self>) {
		let first = self.project(cx);
		let state = self.state.read(cx);
		if let Some(task) = self.task() {
			state.send(Command::Reach(Reach::FromTask(task)));
		}
		if !self.has_asked_for_all {
			self.has_asked_for_all = true;
			state.send(Command::Reach(Reach::Everything { first }));
			if !state.agents.ready {
				state.send(Command::Agents(AgentRequest::Open));
			}
		}
		self.places = None;
	}

	fn ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let Some(asked) = self.asked.clone() else {
			return;
		};
		let turn = self.finder.turn();
		let words = asked.trim();
		if words.is_empty() || self.tab == Tab::Web {
			let groups = self.at_rest(words, cx);
			self.show(asked, groups, window, cx);
			return;
		}
		let places = match &self.places {
			Some(places) => places.clone(),
			None => {
				let places = self.places_to_look(cx);
				self.places = Some(places.clone());
				places
			}
		};
		let question = Question {
			shelves: places.to_vec(),
			text: asked.clone(),
			recent: self.state.read(cx).reach.recent.clone(),
			now: SystemTime::now(),
			most: MANY,
		};
		let found = cx.background_spawn(async move { turn.find(&question) });
		cx.spawn_in(window, async move |this, cx| {
			let Some(found) = found.await else {
				return;
			};
			this.update_in(cx, |this, window, cx| {
				let groups = this.found(&asked, found, cx);
				this.show(asked, groups, window, cx);
			})
			.ok();
		})
		.detach();
	}

	fn show(
		&mut self,
		asked: String,
		groups: Vec<Group>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		let before = (self.answered == asked && self.chosen > 0)
			.then(|| self.chosen_item().map(|item| item.brought.clone()))
			.flatten();
		self.groups = groups;
		self.answered = asked;
		let same = before.and_then(|before| self.items().position(|item| item.brought == before));
		match same {
			Some(index) => self.chosen = index,
			None => self.point_at(0),
		}
		self.tell_field(cx);
		if std::mem::take(&mut self.is_hurried) {
			self.choose(window, cx);
		}
		cx.notify();
	}

	/// The keys are for the menu while there is one.
	fn tell_field(&self, cx: &mut Context<Self>) {
		let (is_open, has_lines) = (self.is_open(), self.lines.is_some());
		let is_web = self.tab == Tab::Web;
		self.field.update(cx, |field, cx| {
			field.set_menu_open(is_open);
			field.set_menu_keeps_escape(has_lines);
			field.set_query_has_spaces(is_web, cx);
			cx.notify();
		});
	}

	fn changes(&self, cx: &App) -> Arc<Changes> {
		self.task()
			.map(|task| self.state.read(cx).changes(task))
			.unwrap_or_default()
	}

	/// The agents the person has, the last called first.
	fn agents(&self, cx: &App) -> Vec<Brought> {
		let state = self.state.read(cx);
		let mine = state.agents.mine.iter().map(|agent| Brought::Bot {
			who: Who::Agent(agent.id),
			name: words::name(&agent.title, cx),
			purpose: words::summary(&agent.title, cx),
			shape: agent.face.shape,
			color: agent.face.color,
		});
		let mut mine: Vec<_> = mine.collect();
		let recent = &state.reach.recent;
		recent.sort(&mut mine, |agent| Thing::Bring(agent.clone()).key());
		mine
	}

	/// The files of the copy of the task, or those of the project while it has none.
	fn all_files(&self, cx: &App) -> Option<Arc<Shelf<Thing>>> {
		let files = &self.state.read(cx).reach;
		files
			.files(self.beside)
			.or_else(|| files.files(Beside::Project(self.project(cx)?)))
	}

	/// What can be brought of the task itself.
	fn of_the_task(&self, cx: &App) -> Vec<Brought> {
		let Some(task) = self.task() else {
			return Vec::new();
		};
		let at_hand = self.state.read(cx).reach.at_hand(task);
		let has_changes = !self.changes(cx).files.is_empty();
		[
			has_changes.then_some(Brought::Changes),
			at_hand.preview.then_some(Brought::Preview),
			at_hand.terminal.then_some(Brought::Terminal),
		]
		.into_iter()
		.flatten()
		.collect()
	}

	/// What shows before anything is looked for. What the web has, only the agent can look for.
	fn at_rest(&self, words: &str, cx: &App) -> Vec<Group> {
		let state = self.state.read(cx);
		let changes = self.changes(cx);
		let at_hand = self.task().map(|task| state.reach.at_hand(task));
		let around = Around {
			state,
			changes: &changes,
			at_hand: &at_hand.unwrap_or_default(),
			is_found: false,
		};
		let group = |name: &'static str, things: Vec<Thing>| Group {
			name: Some(name),
			items: things
				.iter()
				.filter_map(|thing| Item::new(thing, &around, cx))
				.collect(),
		};
		let brought = |all: Vec<Brought>| all.into_iter().map(Thing::Bring).collect::<Vec<_>>();
		let helpers = || brought(self.agents(cx));
		let bots = || {
			self.bots(&state.world.bots)
				.cloned()
				.map(Thing::Bot)
				.collect::<Vec<_>>()
		};
		let mut groups = match self.tab {
			Tab::All => {
				let (mut helpers, mut bots) = (helpers(), bots());
				helpers.truncate(FEW);
				bots.truncate(if helpers.is_empty() { FEW } else { 0 });
				let mut tasks = self.other_tasks(true, cx);
				tasks.truncate(FEW);
				vec![
					group(text::of_this_task(cx), brought(self.of_the_task(cx))),
					group(text::files(cx), self.files(&changes, FEW, cx)),
					group(text::agents(cx), helpers),
					group(text::bots(cx), bots),
					group(text::other_tasks(cx), tasks),
				]
			}
			Tab::Files => vec![group(text::files(cx), self.files(&changes, MANY, cx))],
			Tab::Agents => vec![
				group(text::agents(cx), helpers()),
				group(text::bots(cx), bots()),
			],
			Tab::Tasks => vec![group(text::tasks(cx), self.other_tasks(false, cx))],
			Tab::Web if words.is_empty() => Vec::new(),
			Tab::Web => {
				let what = words.to_owned();
				vec![group(text::web(cx), brought(vec![Brought::Web { what }]))]
			}
		};
		groups.retain(|group| !group.items.is_empty());
		if self.tab != Tab::All && groups.len() == 1 {
			// The tab already says it.
			groups[0].name = None;
		}
		groups
	}

	/// The files the task changed, and then those used last and the rest.
	fn files(&self, changes: &Changes, most: usize, cx: &App) -> Vec<Thing> {
		let state = self.state.read(cx);
		let there = || {
			changes
				.files
				.iter()
				.filter(|file| file.fate != Fate::Removed)
		};
		let mut sizes: Vec<_> = there().map(|file| file.added + file.removed).collect();
		sizes.sort_unstable_by(|a, b| b.cmp(a));
		// With little room, those with more to see, in the order of the changes.
		let least = sizes.get(most - 1).copied().unwrap_or(0);
		let mut files: Vec<_> = there()
			.filter(|file| file.added + file.removed >= least)
			.take(most)
			.map(|file| {
				let path = file.path.clone();
				Thing::Bring(Brought::File { path })
			})
			.collect();
		if let Some(shelf) = self
			.all_files(cx)
			.filter(|_| files.is_empty() || most == MANY)
		{
			let changed: HashSet<&str> = there().map(|file| &*file.path).collect();
			let others = shelf.lately(&state.reach.recent, SystemTime::now(), most);
			let others = others.into_iter().filter(
				|thing| !matches!(thing, Thing::File(at) if changed.contains(&*at.file().path)),
			);
			files.extend(others.take(most - files.len().min(most)));
		}
		files
	}

	/// The last that moved first, and before them those of this project.
	fn other_tasks(&self, only_here: bool, cx: &App) -> Vec<Thing> {
		let world = &self.state.read(cx).world;
		let (this, project) = (self.task(), self.project(cx));
		let mut tasks: Vec<_> = world
			.tasks()
			.filter(|task| Some(task.id) != this)
			.filter(|task| {
				!only_here || (Some(task.project) == project && task.state != TaskState::Done)
			})
			.cloned()
			.collect();
		tasks.sort_by_key(|task| {
			(
				Some(task.project) != project,
				std::cmp::Reverse(task.changed_at),
			)
		});
		tasks.truncate(MANY);
		tasks.into_iter().map(Thing::Task).collect()
	}

	fn places_to_look(&self, cx: &App) -> Arc<[Place<Thing>]> {
		let state = self.state.read(cx);
		let (world, project) = (&state.world, self.project(cx));
		let is_in = |tab: Tab| self.tab == Tab::All || self.tab == tab;
		let mut places = Vec::new();
		let mut put = |shelf: Shelf<Thing>, pull: f32| {
			places.push(Place {
				shelf: Arc::new(shelf),
				group: 0,
				pull,
			});
		};
		let add = |shelf: &mut Shelf<Thing>, name: &str, more: &str, key: &str, rank, thing| {
			let label = Label {
				name,
				more,
				key,
				rank,
			};
			shelf.add(label, thing);
		};
		if self.tab == Tab::All {
			let mut shelf = Shelf::default();
			for brought in self.of_the_task(cx) {
				let name = match brought {
					Brought::Changes => text::the_changes(cx),
					Brought::Preview => text::the_preview(cx),
					_ => text::the_terminal(cx),
				};
				add(&mut shelf, name, "", "", 0, Thing::Bring(brought));
			}
			put(shelf, OF_THE_TASK);
		}
		if is_in(Tab::Files) {
			let mut shelf = Shelf::default();
			let changes = self.changes(cx);
			for file in changes
				.files
				.iter()
				.filter(|file| file.fate != Fate::Removed)
			{
				let name = mention::name_of(&file.path);
				let key = project.map(|project| key_of_file(project, &file.path));
				let path = file.path.clone();
				let thing = Thing::Bring(Brought::File { path });
				let key = key.unwrap_or_default();
				add(&mut shelf, name, &file.path, &key, name.len() as u32, thing);
			}
			put(shelf, OF_THE_TASK);
			let mut shelf = Shelf::default();
			let at_hand = self.task().map(|task| state.reach.at_hand(task));
			for named in &at_hand.unwrap_or_default().names {
				let thing = Thing::Bring(Brought::Name {
					name: named.name.to_string(),
					path: named.path.to_string(),
					first: named.first,
					last: named.last,
				});
				add(&mut shelf, &named.name, "", "", 100, thing);
			}
			put(shelf, OF_THE_TASK);
		}
		if is_in(Tab::Agents) {
			let (mut helpers, mut bots) = (Shelf::default(), Shelf::default());
			for brought in self.agents(cx) {
				if let Brought::Bot { name, purpose, .. } = &brought {
					let thing = Thing::Bring(brought.clone());
					let key = thing.key();
					add(&mut helpers, name, purpose, &key, 200, thing);
				}
			}
			for bot in self.bots(&world.bots) {
				let (key, thing) = (key_of_bot(bot.id), Thing::Bot(bot.clone()));
				add(&mut bots, &bot.name, &bot.purpose, &key, 200, thing);
			}
			put(helpers, IN_THE_PROJECT);
			put(bots, 0.);
		}
		if is_in(Tab::Tasks) {
			let (mut here, mut elsewhere) = (Shelf::default(), Shelf::default());
			let open = world.tasks().filter(|task| Some(task.id) != self.task());
			let open = open.map(|task| Thing::Task(task.clone()));
			let closed = state.reach.closed.iter().cloned().map(Thing::Closed);
			for (index, thing) in open.chain(closed).enumerate() {
				let (Thing::Task(task) | Thing::Closed(task)) = &thing else {
					continue;
				};
				let task = task.clone();
				let more = world.project(task.project).map_or("", |it| &it.name);
				let shelf = if Some(task.project) == project {
					&mut here
				} else {
					&mut elsewhere
				};
				let (key, rank) = (key_of_task(task.id), 300 + index as u32);
				add(shelf, &task.title, more, &key, rank, thing);
			}
			put(here, 0.);
			put(elsewhere, -IN_THE_PROJECT);
		}
		if is_in(Tab::Files)
			&& let Some(shelf) = self.all_files(cx)
		{
			places.push(Place {
				shelf,
				group: 0,
				pull: 0.,
			});
		}
		places.into()
	}

	fn found(&self, asked: &str, found: Vec<Found<Thing>>, cx: &App) -> Vec<Group> {
		let state = self.state.read(cx);
		let changes = self.changes(cx);
		let at_hand = self.task().map(|task| state.reach.at_hand(task));
		let around = Around {
			state,
			changes: &changes,
			at_hand: &at_hand.unwrap_or_default(),
			is_found: true,
		};
		let mut items: Vec<Item> = Vec::new();
		for hit in found.into_iter().flat_map(|group| group.hits) {
			let Some(item) = Item::new(&hit.thing, &around, cx) else {
				continue;
			};
			// The files the task changed are also among the rest.
			if !items.iter().any(|other| other.brought == item.brought) {
				let marks = bytes_of(item.name(), &hit.marks);
				items.push(item.marked(marks));
			}
		}
		let what = asked.trim();
		if self.tab == Tab::All && is_address(what) {
			let page = Thing::Bring(Brought::Web { what: what.into() });
			items.extend(Item::new(&page, &around, cx));
		}
		if items.is_empty() {
			return Vec::new();
		}
		vec![Group { name: None, items }]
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
