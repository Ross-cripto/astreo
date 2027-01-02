//! The keys of each project, which no agent sees.

use std::{
	collections::{HashMap, HashSet},
	sync::Arc,
};

use astreo_engine::{
	AskedKey, Command, Failure, Key, KeyCommand, KeyFailure, Project, ProjectId, TaskId, key_hosts,
	key_name, key_value, sandbox::KeyId,
};
use astreo_ui::{
	ActiveTheme, ButtonKind, Field, FieldEvent, HintAlign, HintSide, IconName, TextExt, agent_mark,
	arrow, button, dot, edge, field_actions, field_area, form_box, icon, icon_button, menu_item,
	select, sought, spot, tile,
};
use gpui::{
	App, Context, Div, Entity, FocusHandle, Focusable, Render, Role, SharedString, Stateful,
	Subscription, Window, div, prelude::*, px,
};

use super::page;
use crate::{
	AppState, Changed, Screen,
	look::{self, mark},
	text::{common, failure, secrets as text, settings as words},
};

/// The menu has the page once it is built.
pub(super) const BUILT: bool = true;

/// The keys start where the name of their project does.
const INSIDE: f32 = 44.;
const MOST_ROWS: usize = 6;

pub(super) struct SecretsPage {
	state: Entity<AppState>,
	/// The projects that the person opened or closed.
	open: HashMap<ProjectId, bool>,
	/// Those that waited for the person since the page opened. They stay where they were found.
	waited: HashSet<ProjectId>,
	form: Option<Form>,
	/// What opened or held what goes away can't keep the keyboard.
	focus: FocusHandle,
	/// Of the buttons of each key, which are in sight while the keyboard is in them.
	buttons: HashMap<KeyId, FocusHandle>,
	_subscription: Subscription,
}

#[derive(Clone, PartialEq)]
enum What {
	New,
	Asked { task: TaskId, name: String },
	Change(KeyId),
}

/// A key that is being written.
struct Form {
	what: What,
	project: ProjectId,
	name: Entity<Field>,
	hosts: Entity<Field>,
	value: Entity<Field>,
	wrong: Option<(Part, SharedString)>,
	_subscriptions: [Subscription; 3],
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
	Name,
	Hosts,
	Value,
}

impl SecretsPage {
	pub(super) fn new(
		state: Entity<AppState>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		// The key that is looked for may be in a project that is folded.
		let sought = sought(cx);
		let keys = state.read(cx).keys.keys.iter();
		let found = keys.filter(|key| sought.as_ref().is_some_and(|name| **name == *key.name));
		let open = found.map(|key| (key.project, true)).collect();
		Self {
			_subscription: cx.subscribe_in(&state, window, |this, _, event, _, cx| {
				if matches!(event, Changed::Keys | Changed::World) {
					this.forget_old_form(cx);
				}
				if matches!(
					event,
					Changed::Keys | Changed::World | Changed::Failure | Changed::Time
				) {
					cx.notify();
				}
			}),
			state,
			open,
			waited: HashSet::new(),
			form: None,
			focus: cx.focus_handle(),
			buttons: HashMap::new(),
		}
	}

	/// What it is about can go while it is being written.
	fn forget_old_form(&mut self, cx: &App) {
		let state = self.state.read(cx);
		let is_there = |form: &Form| match &form.what {
			What::New => state.world.project(form.project).is_some(),
			What::Asked { task, name } => {
				let mut asked = state.keys.asked.iter();
				asked.any(|asked| (asked.task, &asked.name) == (*task, name))
			}
			What::Change(id) => state.keys.keys.iter().any(|key| key.id == *id),
		};
		if self.form.as_ref().is_some_and(|form| !is_there(form)) {
			self.form = None;
		}
	}

	fn write(
		&mut self,
		what: What,
		project: ProjectId,
		hosts: &str,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		let is_new = what == What::New;
		let field = |make: &dyn Fn(Field, &App) -> Field,
		             window: &mut Window,
		             cx: &mut Context<Self>| {
			let field = cx.new(|cx| make(Field::new(window, cx), cx));
			let hears = cx.subscribe_in(
				&field,
				window,
				|this, field, event, window, cx| match event {
					// One that was wrong is also emptied, and then what was wrong has to be read.
					FieldEvent::Changed if !field.read(cx).is_empty() => this.clear_wrong(cx),
					FieldEvent::Sent => this.save(window, cx),
					_ => {}
				},
			);
			(field, hears)
		};
		let (name, name_hears) = field(
			&|field, cx| field.label(text::name(cx)).placeholder(text::name_like(cx)),
			window,
			cx,
		);
		// A long one goes on in another row: its end says whose it is, so it has to be in sight.
		let (hosts, hosts_hear) = field(
			&|field, cx| {
				field
					.label(text::only_for(cx))
					.placeholder("api.stripe.com")
					.rows(1, MOST_ROWS)
					.enter_sends()
					.text_to_edit(hosts)
			},
			window,
			cx,
		);
		let keeps = matches!(what, What::Change(_));
		let (value, value_hears) = field(
			&|field, cx| {
				let field = field.label(text::key(cx)).secret();
				if keeps {
					field.placeholder(text::as_it_is(cx))
				} else {
					field
				}
			},
			window,
			cx,
		);
		let first = if is_new { &name } else { &value };
		window.focus(&first.focus_handle(cx), cx);
		self.form = Some(Form {
			what,
			project,
			name,
			hosts,
			value,
			wrong: None,
			_subscriptions: [name_hears, hosts_hear, value_hears],
		});
		cx.notify();
	}

	fn clear_wrong(&mut self, cx: &mut Context<Self>) {
		if let Some(form) = &mut self.form
			&& form.wrong.take().is_some()
		{
			cx.notify();
		}
	}

	fn close_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		self.form = None;
		window.focus(&self.focus, cx);
		cx.notify();
	}

	fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let Some(form) = &mut self.form else {
			return;
		};
		match form.read(&self.state, window, cx) {
			Ok(command) => {
				self.open.insert(form.project, true);
				self.form = None;
				window.focus(&self.focus, cx);
				self.state.update(cx, |state, cx| {
					state.send(Command::Key(command));
					if matches!(state.failure, Some(Failure::Key(_))) {
						state.forget_failure(cx);
					}
				});
			}
			Err((part, why)) => {
				let field = match part {
					Part::Name => &form.name,
					Part::Hosts => &form.hosts,
					Part::Value => &form.value,
				};
				window.focus(&field.focus_handle(cx), cx);
				form.wrong = Some((part, why));
			}
		}
		cx.notify();
	}

	fn add(
		&self,
		projects: &[Arc<Project>],
		cx: &mut Context<Self>,
	) -> Option<impl IntoElement + use<>> {
		let here = match self.state.read(cx).screen {
			Screen::Project(project, _) => Some(project),
			Screen::Task(task) => {
				let world = &self.state.read(cx).world;
				world.task(task).map(|task| task.project)
			}
			_ => None,
		};
		let first = here.or(projects.first().map(|project| project.id))?;
		let add = button("add-key", text::add(cx))
			.icon(IconName::Plus)
			.height(28.)
			.on_click(cx.listener(move |this, _, window, cx| {
				this.write(What::New, first, "", window, cx);
			}));
		Some(add)
	}

	/// The last one that was taken out, while it can come back.
	fn undo(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
		let theme = cx.theme();
		let state = self.state.clone();
		let name = self.state.read(cx).keys.removed.as_ref()?.name.clone();
		let undo = div()
			.id("removed-key")
			.role(Role::Status)
			.flex()
			.items_center()
			.gap(px(6.))
			.text_color(theme.text_3)
			.child(text::removed(&name, cx))
			.child(
				button("undo-key", text::undo(cx))
					.kind(ButtonKind::Bare)
					.height(28.)
					.on_click(move |_, _, cx| {
						state.read(cx).send(Command::Key(KeyCommand::UndoRemove));
					}),
			);
		Some(undo)
	}

	fn failed(&self, cx: &App) -> Option<impl IntoElement + use<>> {
		let theme = cx.theme();
		let problem = self.state.read(cx).failure.as_ref()?;
		if !matches!(problem, Failure::Key(_)) {
			return None;
		}
		let (what, detail) = failure::say(problem, cx);
		let state = self.state.clone();
		let failed = div()
			.id("key-failed")
			.role(Role::Alert)
			.flex_none()
			.flex()
			.items_center()
			.gap(px(10.))
			.py(px(8.))
			.pl(px(14.))
			.pr(px(6.))
			.rounded(px(10.))
			.bg(theme.warn_soft)
			.child(icon(IconName::Warning).color(theme.warn_ink))
			.child(
				div()
					.flex_1()
					.min_w_0()
					.child(what)
					.children(detail.map(|detail| {
						div()
							.mt(px(1.))
							.small()
							.text_color(theme.text_2)
							.child(detail)
					})),
			)
			.child(
				icon_button("forget-key-failure", IconName::Close, failure::close(cx))
					.size(28., 13.)
					.hint(HintSide::Below, HintAlign::Right)
					.on_click(move |_, _, cx| {
						state.update(cx, |state, cx| state.forget_failure(cx));
					}),
			);
		Some(failed)
	}

	fn project(
		&self,
		project: &Project,
		count: usize,
		asks: bool,
		open: bool,
		cx: &mut Context<Self>,
	) -> Stateful<Div> {
		let theme = cx.theme();
		let id = project.id;
		div()
			.id(("project-keys", id.0 as u64))
			.role(Role::Button)
			.aria_label(project.name.clone())
			.aria_expanded(open)
			.tab_index(0)
			.flex_none()
			.flex()
			.items_center()
			.gap(px(11.))
			.pl(px(13.))
			.pr(px(12.))
			.focus_visible(|style| style.bg(theme.fill_1))
			.child(tile(look::tile(project.look), 20.))
			.child(
				div()
					.flex_1()
					.min_w_0()
					.truncate()
					.child(project.name.clone()),
			)
			.child(
				div()
					.flex_none()
					.flex()
					.items_center()
					.gap(px(12.))
					.tabular()
					.text_color(theme.text_2)
					.children(asks.then(|| dot(theme.warn, 6.)))
					.child(count.to_string())
					.child(div().text_color(theme.text_3).child(arrow(
						("arrow", id.0 as u64),
						open,
						12.,
					))),
			)
			.on_click(cx.listener(move |this, _, _, cx| {
				this.open.insert(id, !open);
				cx.notify();
			}))
	}

	fn asked(&self, asked: &AskedKey, project: ProjectId, cx: &mut Context<Self>) -> Stateful<Div> {
		let theme = cx.theme();
		let world = self.state.read(cx).world.clone();
		let task = world.task(asked.task);
		let what = What::Asked {
			task: asked.task,
			name: asked.name.clone(),
		};
		let is_open = self.form.as_ref().is_some_and(|form| form.what == what);
		let host = asked.host.clone();
		let put = button(
			SharedString::from(format!("put-{}-{}", asked.task.0, asked.name)),
			text::put_it(cx),
		)
		.name(format!("{} {}", text::put_it(cx), asked.name))
		.height(28.)
		.padding(12.)
		.background(theme.warn_soft)
		.color(theme.warn_ink)
		.on_click(cx.listener(move |this, _, window, cx| {
			this.write(what.clone(), project, &host, window, cx);
		}));
		let id = asked.task;
		div()
			.id(SharedString::from(format!("asked-{}-{}", id.0, asked.name)))
			.flex_none()
			.flex()
			.items_center()
			.gap(px(16.))
			.h(px(49.))
			.pl(px(INSIDE))
			.pr(px(8.))
			.bg(theme.warn_ground)
			.child(key_name_cell(&asked.name))
			.child(div().flex_1().min_w_0().flex().children(task.map(|task| {
				div()
					.id(SharedString::from(format!("asks-{}-{}", id.0, asked.name)))
					.role(Role::Link)
					.aria_label(text::asks(&task.title, cx))
					.tab_index(0)
					.min_w_0()
					.flex()
					.items_center()
					.gap(px(8.))
					.rounded(px(5.))
					.text_color(theme.warn_ink)
					.cursor_pointer()
					.focus_visible(|style| style.shadow(edge(theme.accent)))
					.child(agent_mark(mark(task.agent), 14., false, cx))
					.child(div().min_w_0().truncate().child(task.title.clone()))
					.on_click(cx.listener(move |this, _, _, cx| {
						this.state.update(cx, |state, cx| {
							state.show_layer(None, cx);
							state.open(Screen::Task(id), cx);
						});
					}))
			})))
			.child(
				div()
					.flex_none()
					.flex()
					.justify_end()
					.w(px(82.))
					.when(!is_open, |end| end.child(put)),
			)
	}

	fn key(&self, key: &Key, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
		let theme = cx.theme();
		let (id, project) = (key.id, key.project);
		let group = SharedString::from(format!("key-{id}"));
		let now = self.state.read(cx).now;
		let used = key.used.map(|used| common::ago(used, now, cx));
		let hosts = key.hosts.join("\n");
		let act = |act: &'static str, glyph, name: String| {
			icon_button(SharedString::from(format!("{act}-{id}")), glyph, name)
				.size(28., 13.)
				.hint(HintSide::Above, HintAlign::Right)
		};
		let change = act("change", IconName::Pencil, text::change(&key.name, cx)).on_click(
			cx.listener(move |this, _, window, cx| {
				this.write(What::Change(id), project, &hosts, window, cx);
			}),
		);
		let remove = act("remove", IconName::Close, text::remove(&key.name, cx)).on_click(
			cx.listener(move |this, _, window, cx| {
				window.focus(&this.focus, cx);
				(this.state.read(cx)).send(Command::Key(KeyCommand::Remove(id)));
			}),
		);
		let buttons = self.buttons.get(&id);
		let shown = buttons.is_some_and(|buttons| buttons.contains_focused(window, cx));
		div()
			.id(group.clone())
			.group(group.clone())
			.relative()
			.flex_none()
			.flex()
			.items_center()
			.gap(px(16.))
			.min_h(px(41.))
			.py(px(10.))
			.pl(px(INSIDE))
			.pr(px(14.))
			.child(spot(key.name.clone()))
			.child(key_name_cell(&key.name))
			.child(
				div()
					.flex_1()
					.min_w_0()
					.flex()
					.flex_col()
					.text_color(theme.text_2)
					.children(key.hosts.iter().cloned()),
			)
			.child(
				div()
					.flex_none()
					.w(px(76.))
					.text_right()
					.small()
					.text_color(theme.text_3)
					.when(shown, |time| time.opacity(0.))
					.group_hover(group.clone(), |style| style.opacity(0.))
					.children(used),
			)
			.child(
				div()
					.absolute()
					.top(px(6.))
					.right(px(8.))
					.flex()
					.when(!shown, |buttons| {
						buttons
							.opacity(0.)
							.group_hover(group, |style| style.opacity(1.))
					})
					.when_some(buttons, |div, buttons| div.track_focus(buttons))
					.child(change)
					.child(remove),
			)
	}

	fn form(&self, inside: bool, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
		let form = self.form.as_ref()?;
		let theme = cx.theme();
		let is_new = form.what == What::New;
		let field =
			|part: Part, name: &'static str, field: &Entity<Field>| {
				let wrong = (form.wrong.as_ref())
					.filter(|(wrong, _)| *wrong == part)
					.map(|(_, why)| why.clone());
				let area = field_area(field, cx)
					.px(px(9.))
					.py(px(6.))
					.rounded(px(7.))
					.bg(theme.fill_2)
					.when(wrong.is_some(), |area| area.shadow(edge(theme.bad)))
					.child(field.clone());
				let area = if part == Part::Value {
					area
				} else {
					area.mono().text_px(12.5)
				};
				line(name, cx).child(div().flex_1().min_w_0().child(area).children(wrong.map(
					|why| {
						div()
							.mt(px(4.))
							.small()
							.text_color(theme.bad_ink)
							.child(why)
					},
				)))
			};
		let refused = match &form.what {
			What::Asked { task, name } => Some((*task, name.clone())),
			_ => None,
		};
		let state = self.state.clone();
		let refuse = refused.map(|(task, name)| {
			button("refuse-key", text::refuse(cx))
				.kind(ButtonKind::Bare)
				.height(28.)
				.on_click(move |_, _, cx| {
					let (task, name) = (task, name.clone());
					state
						.read(cx)
						.send(Command::Key(KeyCommand::Refuse { task, name }));
				})
		});
		let fields = div()
			.id("key-form")
			.flex_none()
			.flex()
			.flex_col()
			.gap(px(8.))
			.py(px(12.))
			.pl(px(if inside { INSIDE } else { 14. }))
			.pr(px(14.))
			.on_action(cx.listener(|this, _: &field_actions::Cancel, window, cx| {
				this.close_form(window, cx)
			}))
			.when(is_new, |fields| {
				fields
					.child(line(text::project(cx), cx).child(self.choose_project(form.project, cx)))
					.child(field(Part::Name, text::name(cx), &form.name))
			})
			.child(field(Part::Hosts, text::only_for(cx), &form.hosts))
			.child(field(Part::Value, text::key(cx), &form.value))
			.child(
				div()
					.flex()
					.items_center()
					.gap(px(6.))
					.mt(px(4.))
					// Its words start where those of the fields do.
					.children(refuse.map(|refuse| div().ml(px(-10.)).child(refuse)))
					.child(div().flex_1())
					.child(
						button("cancel-key", text::cancel(cx))
							.kind(ButtonKind::Bare)
							.height(28.)
							.on_click(
								cx.listener(|this, _, window, cx| this.close_form(window, cx)),
							),
					)
					.child(
						button("save-key", text::save(cx))
							.kind(ButtonKind::Main)
							.height(28.)
							.on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
					),
			);
		Some(fields)
	}

	fn choose_project(&self, chosen: ProjectId, cx: &Context<Self>) -> impl IntoElement + use<> {
		let world = self.state.read(cx).world.clone();
		let name = world.project(chosen).map(|project| project.name.clone());
		let this = cx.entity();
		select(
			"key-project",
			text::project(cx),
			name.unwrap_or_default(),
			cx,
		)
		.place(HintSide::Below, HintAlign::Left)
		.items(world.projects.iter().map(|project| {
			let (this, id) = (this.clone(), project.id);
			menu_item(project.name.clone(), move |_, cx| {
				this.update(cx, |this, cx| {
					if let Some(form) = &mut this.form {
						form.project = id;
						form.wrong = None;
						cx.notify();
					}
				});
			})
			.start(tile(look::tile(project.look), 16.))
			.chosen(id == chosen)
		}))
	}

	fn rows(&self, window: &Window, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
		let (world, keys) = {
			let state = self.state.read(cx);
			(state.world.clone(), state.keys.clone())
		};
		let of = |project: &Project| {
			let asked = (keys.asked.iter())
				.filter(|asked| project.tasks.iter().any(|task| task.id == asked.task))
				.collect::<Vec<_>>();
			let keys = keys.keys.iter().filter(|key| key.project == project.id);
			(asked, keys.collect::<Vec<_>>())
		};
		let mut projects: Vec<_> = (world.projects.iter())
			.map(|project| (project, of(project)))
			.filter(|(_, (asked, keys))| !asked.is_empty() || !keys.is_empty())
			.collect();
		// Who waits for the person goes first.
		projects.sort_by_key(|(project, _)| !self.waited.contains(&project.id));
		let alone = projects.len() == 1;
		let writes = self.form.as_ref().map(|form| &form.what);
		let mut rows = Vec::new();
		for (project, (asked, keys)) in projects {
			let asks = !asked.is_empty();
			let open = self
				.open
				.get(&project.id)
				.copied()
				.unwrap_or(alone || self.waited.contains(&project.id));
			let first = rows.is_empty();
			let row = self.project(project, keys.len(), asks, open, cx);
			rows.push(row.h(px(if first { 44. } else { 45. })));
			if !open {
				continue;
			}
			for asked in asked {
				rows.push(self.asked(asked, project.id, cx));
				if matches!(writes, Some(What::Asked { task, name }) if (*task, name) == (asked.task, &asked.name))
				{
					rows.extend(self.form(true, cx));
				}
			}
			for key in keys {
				rows.push(self.key(key, window, cx));
				if matches!(writes, Some(What::Change(id)) if *id == key.id) {
					rows.extend(self.form(true, cx));
				}
			}
		}
		rows
	}
}

impl Form {
	/// What was written, which leaves the field of the key empty. What is wrong has to be written again.
	fn read(
		&self,
		state: &Entity<AppState>,
		window: &mut Window,
		cx: &mut App,
	) -> Result<KeyCommand, (Part, SharedString)> {
		let why = |part, failure: KeyFailure, cx: &App| (part, text::failure(&failure, cx).0);
		let hosts = self.hosts.read(cx).text();
		let hosts = hosts.split([' ', ',', ';', '\n', '\t']);
		let hosts = key_hosts(hosts.filter(|host| !host.is_empty()));
		let name = match &self.what {
			What::New if self.name.read(cx).is_empty() => {
				return Err((Part::Name, text::no_name(cx).into()));
			}
			What::New => {
				let name = key_name(&self.name.read(cx).text());
				let name = name.map_err(|failure| why(Part::Name, failure, cx))?;
				let keys = &state.read(cx).keys.keys;
				if (keys.iter()).any(|key| key.project == self.project && key.name == name) {
					return Err(why(Part::Name, KeyFailure::TakenName, cx));
				}
				name
			}
			What::Asked { name, .. } => name.clone(),
			What::Change(_) => String::new(),
		};
		let hosts = hosts.map_err(|failure| why(Part::Hosts, failure, cx))?;
		if self.value.read(cx).is_empty() {
			return match self.what {
				What::Change(key) => Ok(KeyCommand::Change {
					key,
					hosts,
					value: None,
				}),
				_ => Err((Part::Value, text::no_value(cx).into())),
			};
		}
		let value = (self.value).update(cx, |field, cx| field.take_secret(window, cx));
		let value = key_value(&value).map_err(|failure| why(Part::Value, failure, cx))?;
		Ok(match self.what {
			What::Change(key) => KeyCommand::Change {
				key,
				hosts,
				value: Some(value),
			},
			_ => KeyCommand::Put {
				project: self.project,
				name,
				hosts,
				value,
			},
		})
	}
}

fn key_name_cell(name: &str) -> Div {
	div()
		.flex_1()
		.min_w_0()
		.truncate()
		.mono()
		.type_size(12.5, 18.)
		.child(name.to_owned())
}

fn line(name: &'static str, cx: &App) -> Div {
	div().flex().items_start().gap(px(12.)).child(
		div()
			.flex_none()
			.w(px(76.))
			.py(px(6.))
			.text_color(cx.theme().text_2)
			.child(name),
	)
}

pub(super) fn settings(state: &Entity<AppState>, cx: &App) -> Vec<SharedString> {
	let keys = &state.read(cx).keys.keys;
	keys.iter().map(|key| key.name.clone().into()).collect()
}

impl Render for SecretsPage {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let keys = self.state.read(cx).keys.clone();
		(self.buttons).retain(|id, _| keys.keys.iter().any(|key| key.id == *id));
		for key in &keys.keys {
			let buttons = self.buttons.entry(key.id);
			buttons.or_insert_with(|| cx.focus_handle());
		}
		let world = self.state.read(cx).world.clone();
		let asking = keys.asked.iter().filter_map(|asked| world.task(asked.task));
		self.waited.extend(asking.map(|task| task.project));
		let is_new = (self.form.as_ref()).is_some_and(|form| form.what == What::New);
		let new = is_new.then(|| self.form(false, cx)).flatten();
		let rows = self.rows(window, cx);
		let none = (rows.is_empty() && !is_new).then(|| {
			div()
				.flex()
				.items_center()
				.h(px(44.))
				.px(px(14.))
				.text_color(cx.theme().text_3)
				.child(text::none(cx))
		});
		let page = page(words::secrets(cx))
			.gap(12.)
			.action(
				div()
					.flex()
					.items_center()
					.gap(px(8.))
					.children(self.undo(cx))
					.children(self.add(&world.projects, cx).filter(|_| !is_new)),
			)
			.children(self.failed(cx))
			.children(new.map(|new| form_box().row(new)))
			.children((!rows.is_empty()).then(|| form_box().rows(rows)))
			.children(none.map(|none| form_box().row(none)));
		div().track_focus(&self.focus).child(page)
	}
}
