//! What there is to bring: what is asked of the engine, and how the menu lists it.

use std::{collections::HashSet, sync::Arc, time::SystemTime};

use astreo_engine::{
	AgentRequest, Brought, Changes, Command, Fate, Reach, TaskState,
	reach::{Beside, Who, is_address},
};
use gpui::{App, Context, Window, prelude::*};

use super::{
	Bring, FEW, Group, IN_THE_PROJECT, MANY, OF_THE_TASK, Tab,
	item::{Around, Item},
	mention,
};
use crate::{
	find::{Group as Found, Label, Place, Question, Shelf, bytes_of},
	reach::{Thing, key_of_bot, key_of_file, key_of_task},
	text::{agents as words, search as text},
};

/// What the menu has.
impl Bring {
	/// The person wrote more of a name, or left it.
	pub(super) fn hear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

	pub(super) fn ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
	pub(super) fn tell_field(&self, cx: &mut Context<Self>) {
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
