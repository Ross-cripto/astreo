//! Finds a project, a task, a file or something to do, from anywhere.

pub mod orders;

use std::{cmp::Reverse, rc::Rc, sync::Arc, time::SystemTime};

use astreo_engine::{Command, Project, ProjectId, Reach, Task, TaskState, World, reach::Beside};
use astreo_ui::{
	ActiveTheme, Field, FieldEvent, IconName, TextExt, agent_mark,
	field_actions::{Motion, Move},
	float, icon, marked, seek, tile,
};
use gpui::{
	AnyElement, App, Context, Div, Entity, FocusHandle, Focusable, Render, Role, ScrollHandle,
	Stateful, Subscription, Window, div, prelude::*, px, white,
};

#[cfg(test)]
mod tests;

use self::orders::{Act, Order, orders};
use crate::{
	AppState, Changed, ProjectPage, Screen, SettingsPage,
	find::{self, Finder, Hit, Label, Place, Question, Shelf, bytes_of},
	look,
	reach::{Setting, Thing, key_of_bot, key_of_project, key_of_task},
	screens::settings::listed,
	state::{Layer, Side},
	text::search as text,
};

pub struct Search {
	state: Entity<AppState>,
	field: Entity<Field>,
	orders: Vec<Arc<Order>>,
	finder: Finder,
	/// What can be found besides the files, until something of it changes.
	known: Option<Arc<Known>>,
	answer: Answer,
	rows: Vec<Row>,
	/// The group that shows all it has.
	opened: Option<Kind>,
	/// Which of the rows that can be chosen.
	chosen: usize,
	/// Enter came before the answer to what is written.
	is_hurried: bool,
	scroll: ScrollHandle,
	width: f32,
	/// How far from the top of the window it is, so it does not move as it grows.
	top: f32,
	_subscriptions: [Subscription; 2],
}

/// In the order they show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
	Project,
	Task,
	File,
	Bot,
	Setting,
	Order,
	/// Of any kind, what was used last.
	Recent,
}

const KINDS: [Kind; 6] = [
	Kind::Project,
	Kind::Task,
	Kind::File,
	Kind::Bot,
	Kind::Setting,
	Kind::Order,
];

/// How many of a kind show until it is opened, and then.
const FEW: usize = 3;
const MANY: usize = 100;
/// What was used last is a list of its own.
const RECENT: usize = 6;
/// A kind that matches much worse than the best goes after the others.
const FAR: f32 = 0.7;

#[derive(Default)]
struct Answer {
	to: String,
	groups: Vec<Group>,
}

struct Group {
	kind: Kind,
	hits: Vec<Rc<Hit<Thing>>>,
	total: usize,
}

enum Row {
	Head(Kind),
	Found(Rc<Hit<Thing>>),
	More(Kind, usize),
	Nothing,
	/// Makes a task of what was written.
	NewTask(ProjectId),
}

/// The shelves of all but the files.
struct Known {
	places: Vec<(Kind, Arc<Shelf<Thing>>, f32)>,
}

impl Focusable for Search {
	fn focus_handle(&self, cx: &App) -> FocusHandle {
		self.field.focus_handle(cx)
	}
}

impl Search {
	pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
		let before = window.focused(cx);
		let orders = orders(state.read(cx), before.as_ref(), window, cx);
		let field = cx.new(|cx| {
			Field::new(window, cx)
				.placeholder(text::placeholder(cx))
				.label(text::search_everything(cx))
				.role(Role::SearchInput)
				.type_size(16., 22.)
		});
		let subscriptions = [
			cx.subscribe_in(&state, window, |this, _, event, window, cx| match event {
				Changed::World | Changed::Settings | Changed::Computer | Changed::Reach => {
					this.known = None;
					this.ask(window, cx);
				}
				Changed::Time => cx.notify(),
				_ => {}
			}),
			cx.subscribe_in(&field, window, |this, _, event, window, cx| match event {
				FieldEvent::Changed => {
					this.opened = None;
					this.is_hurried = false;
					this.ask(window, cx);
				}
				FieldEvent::Sent => this.choose(window, cx),
				_ => {}
			}),
		];
		let first = state.read(cx).project_in_sight();
		state
			.read(cx)
			.send(Command::Reach(Reach::Everything { first }));
		let mut this = Self {
			state,
			field,
			orders: orders.into_iter().map(Arc::new).collect(),
			finder: Finder::default(),
			known: None,
			answer: Answer::default(),
			rows: Vec::new(),
			opened: None,
			chosen: 0,
			is_hurried: false,
			scroll: ScrollHandle::new(),
			width: 620.,
			top: 120.,
			_subscriptions: subscriptions,
		};
		this.ask(window, cx);
		this
	}

	/// Looks for what is written, out of this thread. What shows stays until the answer is here.
	fn ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let state = self.state.read(cx);
		let text = self.field.read(cx).text();
		let is_empty = text.trim().is_empty();
		let in_sight = state.project_in_sight();
		let known = self.known.clone();
		let (world, closed) = (state.world.clone(), state.reach.closed.clone());
		let orders = self.orders.clone();
		let settings = settings(&self.state, cx);
		let group_of = move |kind: Kind| if is_empty { 0 } else { kind as usize };
		let files: Vec<_> = state
			.world
			.projects
			.iter()
			.filter_map(|project| {
				Some(Place {
					shelf: state.reach.files(Beside::Project(project.id))?,
					group: group_of(Kind::File),
					pull: if in_sight == Some(project.id) {
						HERE
					} else {
						0.
					},
				})
			})
			.collect();
		let (recent, now) = (state.reach.recent.clone(), SystemTime::now());
		let turn = self.finder.turn();
		let asked = text.clone();
		let found = cx.background_spawn(async move {
			let known = known.unwrap_or_else(|| {
				Arc::new(Known::new(&world, &closed, &orders, &settings, in_sight))
			});
			let places = known.places.iter().map(|(kind, shelf, pull)| Place {
				shelf: shelf.clone(),
				group: group_of(*kind),
				pull: *pull,
			});
			let question = Question {
				shelves: places.chain(files).collect(),
				text: asked,
				recent,
				now,
				most: MANY,
			};
			Some((known, turn.find(&question)?))
		});
		cx.spawn_in(window, async move |this, cx| {
			let Some((known, groups)) = found.await else {
				return;
			};
			this.update_in(cx, |this, window, cx| {
				this.known = Some(known);
				this.answered(text, groups, cx);
				if std::mem::take(&mut this.is_hurried) {
					this.choose(window, cx);
				}
			})
			.ok();
		})
		.detach();
	}

	fn answered(&mut self, to: String, groups: Vec<find::Group<Thing>>, cx: &mut Context<Self>) {
		// Results that arrive later don't take away what the person went down to.
		let kept = (to == self.answer.to && self.chosen > 0)
			.then(|| self.chosen_row().and_then(Row::key))
			.flatten();
		let is_empty = to.trim().is_empty();
		let kinds = if is_empty {
			&[Kind::Recent][..]
		} else {
			&KINDS
		};
		let groups = kinds.iter().zip(groups).map(|(kind, group)| Group {
			kind: *kind,
			hits: group.hits.into_iter().map(Rc::new).collect(),
			total: group.total,
		});
		let mut groups: Vec<Group> = groups.collect();
		if is_empty {
			self.set_out_nothing_asked(&mut groups, cx);
		}
		groups.retain(|group| !group.hits.is_empty());
		let value = |group: &Group| group.hits.iter().map(|hit| hit.value).fold(0., f32::max);
		let best = groups.iter().map(value).fold(0., f32::max);
		groups.sort_by_key(|group| value(group) < best * FAR);
		self.answer = Answer { to, groups };
		self.set_out(cx);
		let same = kept.and_then(|key| {
			let mut rows = self.rows.iter().filter(|row| row.can_be_chosen());
			rows.position(|row| row.key().as_ref() == Some(&key))
		});
		match same {
			Some(index) => self.chosen = index,
			None => self.point_at(0, cx),
		}
		cx.notify();
	}

	/// Before anything is written: what was used last, or the tasks that moved last, and what can be
	/// done.
	fn set_out_nothing_asked(&self, groups: &mut Vec<Group>, cx: &App) {
		let state = self.state.read(cx);
		let here = state.screen;
		if let Some(recent) = groups.first_mut() {
			recent.hits.retain(|hit| {
				!matches!(hit.thing, Thing::Order(_)) && screen_of(&hit.thing) != Some(here)
			});
			recent.hits.truncate(RECENT);
			recent.total = recent.hits.len();
		}
		if groups.iter().all(|group| group.hits.is_empty()) {
			let mut tasks: Vec<_> = state
				.world
				.tasks()
				.filter(|task| here != Screen::Task(task.id))
				.cloned()
				.collect();
			tasks.sort_by_key(|task| Reverse(task.changed_at));
			tasks.truncate(RECENT);
			groups.push(Group {
				kind: Kind::Task,
				total: tasks.len(),
				hits: tasks
					.into_iter()
					.map(|task| plain(Thing::Task(task)))
					.collect(),
			});
		}
		let mut others = self.orders.iter();
		// One project is enough to start a task while nothing says which.
		let start = others
			.next()
			.filter(|order| matches!(order.act, Act::StartTask(_)));
		let orders = self
			.orders
			.iter()
			.filter(|order| !matches!(order.act, Act::StartTask(_)));
		let hits: Vec<_> = start
			.into_iter()
			.chain(orders)
			.map(|order| plain(Thing::Order(order.clone())))
			.collect();
		groups.push(Group {
			kind: Kind::Order,
			total: hits.len(),
			hits,
		});
	}

	/// Puts what was found in rows.
	fn set_out(&mut self, cx: &App) {
		let mut rows = Vec::new();
		for group in &self.answer.groups {
			rows.push(Row::Head(group.kind));
			let all = self.opened == Some(group.kind)
				|| self.answer.to.trim().is_empty()
				// A row to see one more would take its place.
				|| group.total <= FEW + 1;
			let few = if all { group.hits.len() } else { FEW };
			rows.extend(group.hits.iter().take(few).cloned().map(Row::Found));
			if !all {
				rows.push(Row::More(group.kind, group.total - few));
			}
		}
		if rows.is_empty() {
			rows.push(Row::Nothing);
			let state = self.state.read(cx);
			let project = state
				.project_in_sight()
				.or_else(|| Some(state.world.projects.first()?.id));
			rows.extend(project.map(Row::NewTask));
		}
		self.rows = rows;
	}

	fn chosen_row(&self) -> Option<&Row> {
		let mut rows = self.rows.iter().filter(|row| row.can_be_chosen());
		rows.nth(self.chosen)
	}

	/// Chooses a row and brings it into sight.
	fn point_at(&mut self, index: usize, cx: &mut Context<Self>) {
		self.chosen = index;
		let mut places = (0..self.rows.len()).filter(|place| self.rows[*place].can_be_chosen());
		if let Some(place) = places.nth(index) {
			// With the first one, the name of its group too.
			self.scroll
				.scroll_to_item(if index == 0 { 0 } else { place });
		}
		cx.notify();
	}

	fn step(&mut self, down: bool, cx: &mut Context<Self>) {
		let count = self.rows.iter().filter(|row| row.can_be_chosen()).count();
		if count > 0 {
			let ahead = if down { 1 } else { count - 1 };
			self.point_at((self.chosen + ahead) % count, cx);
		}
	}

	fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		// What shows is what was found for the word before, so it is done when the answer is here.
		if self.answer.to != self.field.read(cx).text() {
			self.is_hurried = true;
			return;
		}
		match self.chosen_row() {
			Some(Row::More(kind, _)) => {
				self.opened = Some(*kind);
				self.set_out(cx);
				cx.notify();
			}
			Some(Row::NewTask(project)) => {
				let (project, text) = (*project, self.answer.to.trim().to_owned());
				self.state.update(cx, |state, cx| {
					state.show_layer(None, cx);
					state.write_task(project, text, cx);
				});
			}
			Some(Row::Found(hit)) => {
				let hit = hit.clone();
				self.go(&hit.thing, window, cx);
			}
			_ => {}
		}
	}

	fn go(&self, thing: &Thing, window: &mut Window, cx: &mut Context<Self>) {
		let action = self.state.update(cx, |state, cx| {
			// Opening the others already counts.
			if let Thing::File(_) | Thing::Setting(_) | Thing::Order(_) = thing {
				state.used(thing.key());
			}
			let layer = match thing {
				Thing::Setting(setting) => Some(Layer::Settings(setting.page)),
				_ => None,
			};
			if let Thing::Setting(setting) = thing
				&& setting.inside.is_some()
			{
				seek(setting.name.clone(), cx);
			}
			state.show_layer(layer, cx);
			match thing {
				Thing::Closed(task) => state.reopen(task.id),
				Thing::File(at) => state.open_file(at.project, at.file().path.to_string(), cx),
				Thing::Order(order) => match &order.act {
					Act::StartTask(project) => state.start_in(*project, cx),
					Act::Dispatch(action) => return Some(action()),
				},
				Thing::Project(_) | Thing::Task(_) | Thing::Bot(_) => {
					if let Some(screen) = screen_of(thing) {
						let side = match thing {
							Thing::Bot(_) => Side::Bots,
							_ => Side::Projects,
						};
						state.show_side(side, cx);
						state.open(screen, cx);
					}
				}
				Thing::Setting(_) | Thing::Bring(_) => {}
			}
			None
		});
		if let Some(action) = action {
			// The keyboard is back where it was by then.
			window.defer(cx, move |window, cx| window.dispatch_action(action, cx));
		}
	}

	/// Where it goes and how wide it is, when it is not in a window of its own.
	#[cfg(feature = "sample")]
	pub fn set_place(&mut self, width: f32, top: f32, cx: &mut Context<Self>) {
		(self.width, self.top) = (width, top);
		cx.notify();
	}

	#[cfg(feature = "sample")]
	pub fn field(&self) -> &Entity<Field> {
		&self.field
	}
}

impl Row {
	fn can_be_chosen(&self) -> bool {
		!matches!(self, Self::Head(_) | Self::Nothing)
	}

	fn key(&self) -> Option<String> {
		match self {
			Self::Found(hit) => Some(hit.thing.key()),
			_ => None,
		}
	}
}

/// Something that was not looked for.
fn plain(thing: Thing) -> Rc<Hit<Thing>> {
	Rc::new(Hit {
		thing,
		marks: Vec::new(),
		value: 1.,
	})
}

fn screen_of(thing: &Thing) -> Option<Screen> {
	match thing {
		Thing::Project(project) => Some(Screen::Project(project.id, ProjectPage::default())),
		Thing::Task(task) => Some(Screen::Task(task.id)),
		Thing::Bot(bot) => Some(Screen::Bot(bot.id)),
		_ => None,
	}
}

/// What goes before between things that match as well: what is open, and in the project in sight.
const HERE: f32 = 0.15;
const OPEN: f32 = 0.1;

impl Known {
	fn new(
		world: &World,
		closed: &[Arc<Task>],
		orders: &[Arc<Order>],
		settings: &[(Arc<Setting>, String)],
		in_sight: Option<ProjectId>,
	) -> Self {
		let mut projects = Shelf::default();
		for project in &world.projects {
			let label = Label {
				name: &project.name,
				more: "",
				key: &key_of_project(project.id),
				rank: 0,
			};
			projects.add(label, Thing::Project(project.clone()));
		}
		let mut places = vec![(Kind::Project, Arc::new(projects), 0.)];
		let mut open: Vec<_> = world.tasks().cloned().collect();
		open.sort_by_key(|task| Reverse(task.changed_at));
		for (tasks, make, pull) in [
			(&open[..], Thing::Task as fn(_) -> _, OPEN),
			(closed, Thing::Closed as fn(_) -> _, 0.),
		] {
			let (mut here, mut elsewhere) = (Shelf::default(), Shelf::default());
			for (rank, task) in tasks.iter().enumerate() {
				let project = world.project(task.project);
				let label = Label {
					name: &task.title,
					more: project.map_or("", |project| &project.name),
					key: &key_of_task(task.id),
					rank: rank as u32,
				};
				let shelf = if in_sight == Some(task.project) {
					&mut here
				} else {
					&mut elsewhere
				};
				shelf.add(label, make(task.clone()));
			}
			places.push((Kind::Task, Arc::new(here), pull + HERE));
			places.push((Kind::Task, Arc::new(elsewhere), pull));
		}
		let mut bots = Shelf::default();
		for bot in &world.bots {
			let label = Label {
				name: &bot.name,
				more: &bot.purpose,
				key: &key_of_bot(bot.id),
				rank: 0,
			};
			bots.add(label, Thing::Bot(bot.clone()));
		}
		let mut pages = Shelf::default();
		for (rank, (setting, more)) in settings.iter().enumerate() {
			let thing = Thing::Setting(setting.clone());
			let key = thing.key();
			let label = Label {
				name: &setting.name,
				more,
				key: &key,
				rank: rank as u32,
			};
			pages.add(label, thing);
		}
		let mut to_do = Shelf::default();
		for (rank, order) in orders.iter().enumerate() {
			let thing = Thing::Order(order.clone());
			let key = thing.key();
			let label = Label {
				name: &order.name,
				more: "",
				key: &key,
				rank: rank as u32,
			};
			to_do.add(label, thing);
		}
		places.extend([
			(Kind::Bot, Arc::new(bots), 0.),
			(Kind::Setting, Arc::new(pages), 0.),
			(Kind::Order, Arc::new(to_do), 0.),
		]);
		Self { places }
	}
}

/// The settings, each with what else it is looked for by.
fn settings(state: &Entity<AppState>, cx: &App) -> Vec<(Arc<Setting>, String)> {
	let mut all = Vec::new();
	let mut parts = Vec::new();
	for listed in listed(state, cx) {
		let (page, icon) = (listed.page, listed.icon);
		let mut more = text::setting_words(page, cx).to_owned();
		if page == SettingsPage::Keys {
			// These are called like the actions, which are what the person wants most of the time.
			for name in &listed.settings {
				more.push(' ');
				more.push_str(name);
			}
		} else {
			parts.extend(listed.settings.into_iter().map(|name| {
				let inside = Some(listed.name.clone());
				let setting = Setting {
					page,
					icon,
					name,
					inside,
				};
				(Arc::new(setting), listed.name.to_string())
			}));
		}
		let setting = Setting {
			page,
			icon,
			name: listed.name,
			inside: None,
		};
		all.push((Arc::new(setting), more));
	}
	all.append(&mut parts);
	all
}

/// What shows of something that was found.
struct Shown {
	start: AnyElement,
	name: String,
	detail: String,
	end: String,
}

impl Shown {
	fn new(thing: &Thing, state: &AppState, cx: &App) -> Self {
		let theme = cx.theme();
		let plain = |name: IconName| icon(name).color(theme.text_3).into_any_element();
		let project = |id| state.world.project(id).map(|project| project.name.clone());
		match thing {
			Thing::Project(project) => Self {
				start: tile(look::tile(project.look), 18.).into_any_element(),
				name: project.name.clone(),
				detail: how_it_goes(project, cx),
				end: String::new(),
			},
			Thing::Task(task) | Thing::Closed(task) => {
				let is_closed = matches!(thing, Thing::Closed(_));
				Self {
					start: agent_mark(look::mark(task.agent), 15., is_closed, cx)
						.into_any_element(),
					name: task.title.clone(),
					detail: project(task.project).unwrap_or_default(),
					end: text::when(task.changed_at, state.now, cx),
				}
			}
			Thing::File(at) => {
				let (folder, name) = at.parts();
				let project = project(at.project).unwrap_or_default();
				Self {
					start: plain(IconName::File),
					name: name.to_owned(),
					detail: if folder.is_empty() {
						project
					} else {
						format!("{project} · {folder}")
					},
					end: String::new(),
				}
			}
			Thing::Bot(bot) => Self {
				start: look::bot(bot, 18., true).into_any_element(),
				name: bot.name.clone(),
				detail: bot.purpose.clone(),
				end: String::new(),
			},
			Thing::Setting(setting) => Self {
				start: plain(setting.icon),
				name: setting.name.to_string(),
				detail: setting.inside.as_deref().unwrap_or_default().to_owned(),
				end: String::new(),
			},
			Thing::Order(order) => Self {
				start: plain(order.icon),
				name: order.name.clone(),
				detail: String::new(),
				end: order.keys.clone().unwrap_or_default(),
			},
			Thing::Bring(_) => Self {
				start: div().into_any_element(),
				name: String::new(),
				detail: String::new(),
				end: String::new(),
			},
		}
	}
}

/// «1 te toca, 1 trabajando».
fn how_it_goes(project: &Project, cx: &App) -> String {
	let count = |is: fn(&TaskState) -> bool| {
		let tasks = project.tasks.iter();
		tasks.filter(|task| is(&task.state)).count()
	};
	let waiting = count(|state| matches!(state, TaskState::Waiting(_)));
	let working = count(|state| matches!(state, TaskState::Working { .. }));
	let parts = [
		(waiting > 0).then(|| text::your_turn(waiting, cx)),
		(working > 0).then(|| text::working(working, cx)),
	];
	parts.into_iter().flatten().collect::<Vec<_>>().join(", ")
}

impl Search {
	/// A row that can be chosen, with its keys and its mouse.
	fn row(&self, index: usize, cx: &mut Context<Self>) -> Stateful<Div> {
		let is_chosen = index == self.chosen;
		div()
			.id(("found", index))
			.role(Role::ListBoxOption)
			.aria_selected(is_chosen)
			.flex_none()
			.flex()
			.items_center()
			.mx(px(6.))
			.when(is_chosen, |row| row.bg(cx.theme().fill_3))
			// Moving, and not being there, so the rows that come under the pointer don't count.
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

	fn found(&self, hit: &Hit<Thing>, index: usize, cx: &mut Context<Self>) -> Stateful<Div> {
		let theme = cx.theme();
		let is_chosen = index == self.chosen;
		let quiet = if is_chosen { theme.live } else { theme.text_3 };
		let shown = Shown::new(&hit.thing, self.state.read(cx), cx);
		let marks = bytes_of(&shown.name, &hit.marks);
		let end = (!shown.end.is_empty()).then_some(shown.end);
		let mut detail = div().min_w_0().truncate();
		// The name is the last to be cut.
		detail.style().flex_shrink = Some(1000.);
		self.row(index, cx)
			.aria_label(shown.name.clone())
			.h(px(34.))
			.px(px(10.))
			.gap(px(10.))
			.rounded(px(8.))
			.child(
				div()
					.flex_none()
					.w(px(18.))
					.flex()
					.justify_center()
					.child(shown.start),
			)
			.child(marked(shown.name, marks))
			.child(detail.small().text_color(quiet).child(shown.detail))
			.child(
				div()
					.ml_auto()
					.flex_none()
					.flex()
					.gap(px(8.))
					.small()
					.text_color(quiet)
					.children(end)
					.when(is_chosen, |end| end.child("⏎")),
			)
	}

	fn render_row(&self, row: &Row, index: usize, cx: &mut Context<Self>) -> AnyElement {
		let theme = cx.theme();
		match row {
			Row::Head(kind) => div()
				.flex_none()
				.pt(px(10.))
				.px(px(16.))
				.pb(px(5.))
				.small()
				.weight(500.)
				.text_color(theme.text_3)
				.child(kind.name(cx))
				.into_any_element(),
			Row::Found(hit) => self.found(hit, index, cx).into_any_element(),
			Row::More(_, count) => {
				let color = if index == self.chosen {
					theme.text_1
				} else {
					theme.text_2
				};
				self.row(index, cx)
					.aria_label(text::more(*count, cx))
					.h(px(34.))
					.px(px(10.))
					.gap(px(10.))
					.rounded(px(8.))
					.text_color(color)
					.child(
						div()
							.flex_none()
							.w(px(18.))
							.flex()
							.justify_center()
							.child(icon(IconName::ChevronDown).size(12.).color(theme.text_3)),
					)
					.child(text::more(*count, cx))
					.into_any_element()
			}
			Row::Nothing => div()
				.flex_none()
				.pt(px(14.))
				.px(px(16.))
				.pb(px(6.))
				.small()
				.text_color(theme.text_2)
				.child(
					div()
						.truncate()
						.child(text::nothing(self.answer.to.trim(), cx)),
				)
				.into_any_element(),
			Row::NewTask(_) => self
				.row(index, cx)
				.aria_label(format!("{} {}", text::new_task(cx), self.answer.to.trim()))
				.h(px(44.))
				.pl(px(10.))
				.pr(px(12.))
				.gap(px(11.))
				.rounded(px(9.))
				.child(
					div()
						.flex_none()
						.size(px(22.))
						.flex()
						.items_center()
						.justify_center()
						.rounded_full()
						.bg(theme.accent_fill)
						.child(icon(IconName::Plus).size(12.).stroke(1.8).color(white())),
				)
				// Apart, because a text is cut by the width of its normal letters.
				.child(
					div()
						.min_w_0()
						.flex()
						.type_size(14., 20.)
						.child(div().flex_none().child(format!("{} ", text::new_task(cx))))
						.child(
							div()
								.min_w_0()
								.truncate()
								.weight(600.)
								.child(self.answer.to.trim().to_owned()),
						),
				)
				.child(
					div()
						.ml_auto()
						.flex_none()
						.child(icon(IconName::Enter).color(theme.text_2)),
				)
				.into_any_element(),
		}
	}
}

impl Kind {
	fn name(self, cx: &App) -> &'static str {
		match self {
			Self::Project => text::projects(cx),
			Self::Task => text::tasks(cx),
			Self::File => text::files(cx),
			Self::Bot => text::bots(cx),
			Self::Setting => text::settings(cx),
			Self::Order => text::orders(cx),
			Self::Recent => text::recent(cx),
		}
	}
}

/// The header, with its line.
const HEADER: f32 = 51.;
/// What there is under the last row.
const BELOW: f32 = 8.;
/// What the list takes at most, and how far it stays from the bottom of the window.
const TALLEST: f32 = 560.;
const MARGIN: f32 = 24.;

impl Render for Search {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme();
		let view = window.viewport_size();
		let width = px(self.width).min(view.width - px(MARGIN * 2.));
		// In a low window it goes up rather than showing two rows.
		let top = px(self.top)
			.min(view.height * 0.14)
			.max(px(self.top.min(MARGIN)));
		let tallest = (view.height - top - px(HEADER + MARGIN)).min(px(TALLEST));
		let header = div()
			.flex_none()
			.flex()
			.items_center()
			.gap(px(10.))
			.h(px(HEADER))
			.px(px(16.))
			.border_b_1()
			.border_color(theme.line_1)
			.child(icon(IconName::Search).size(16.).color(theme.text_3))
			.child(div().flex_1().min_w_0().child(self.field.clone()))
			.child(
				div()
					.flex_none()
					.small()
					.text_color(theme.text_3)
					.child(text::escape(cx)),
			);
		let mut index = 0;
		let rows: Vec<_> = self
			.rows
			.iter()
			.map(|row| {
				let element = self.render_row(row, index, cx);
				index += usize::from(row.can_be_chosen());
				element
			})
			.collect();
		let below = match self.rows.last() {
			Some(Row::NewTask(_)) => 6.,
			_ => BELOW,
		};
		let list = div()
			.id("found")
			.role(Role::ListBox)
			.flex()
			.flex_col()
			.max_h(tallest)
			.overflow_y_scroll()
			.track_scroll(&self.scroll)
			.children(rows)
			.child(div().flex_none().h(px(below)));
		div()
			.id("search")
			.w(width)
			.h(view.height)
			.pt(top)
			.on_click(cx.listener(|this, _, _, cx| {
				this.state
					.update(cx, |state, cx| state.show_layer(None, cx));
			}))
			.child(
				float(cx)
					.id("search-panel")
					.flex()
					.flex_col()
					.overflow_hidden()
					.rounded(px(14.))
					.on_click(|_, _, cx| cx.stop_propagation())
					.on_action(
						cx.listener(|this, Move(motion): &Move, _, cx| match motion {
							Motion::Up => this.step(false, cx),
							Motion::Down => this.step(true, cx),
							_ => cx.propagate(),
						}),
					)
					.child(header)
					.when(!self.rows.is_empty(), |panel| panel.child(list)),
			)
	}
}
