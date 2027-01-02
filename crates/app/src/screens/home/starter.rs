//! The box where the person says what to do, with what the task starts with: its project, its
//! agent and the branch it is copied from.

use std::{cell::Cell, rc::Rc, sync::Arc};

use astreo_engine::{
	Agent, Available, Bases, Command, GitError, ProjectId, Start, Written, reach::Beside,
};
use astreo_ui::{
	ActiveTheme, Composer, Field, FieldEvent, HintAlign, HintSide, IconName, MenuItem, TextExt,
	agent_mark, composer, icon, icon_button, menu, menu_item, pill, tile,
};
use gpui::{
	AnyElement, App, Context, Div, Entity, FocusHandle, Focusable, Hsla, Pixels, Render, Role,
	SharedString, Stateful, Subscription, Window, canvas, deferred, div, prelude::*, px,
};

use crate::{
	AppState, Changed, Screen,
	bring::{self, Bring, mention},
	chrome::is_drawing,
	look,
	projects::told_apart,
	screens::task::branch_name,
	state::ProjectPage,
	text::{halt, home as text, sidebar, task, usage},
};

pub struct Starter {
	state: Entity<AppState>,
	/// The only project it starts tasks in. Without one, the person chooses.
	only: Option<ProjectId>,
	/// The project of what is in the field.
	shown: Option<ProjectId>,
	/// What the person chose, which may not be there any more.
	agent: Option<Agent>,
	model: Option<Arc<str>>,
	base: Start,
	field: Entity<Field>,
	bring: Entity<Bring>,
	/// It goes as soon as what was pasted is there.
	is_going: bool,
	/// Where the composer ends, which says the room there is under it.
	bottom: Rc<Cell<Pixels>>,
	_subscriptions: [Subscription; 4],
}

/// The room what can be brought always has, though part of it is out of the window.
const LEAST_ROOM: f32 = 160.;

impl Focusable for Starter {
	fn focus_handle(&self, cx: &App) -> FocusHandle {
		self.field.focus_handle(cx)
	}
}

impl Starter {
	pub fn new(
		only: Option<ProjectId>,
		state: Entity<AppState>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let field = cx.new(|cx| {
			Field::new(window, cx)
				.placeholder(text::placeholder(cx))
				.label(text::placeholder(cx))
				.type_size(14., 20.)
				.rows(1, 10)
				.enter_sends()
				.triggers("@/")
		});
		let beside = only.map_or(Beside::Nothing, Beside::Project);
		let bring = cx.new(|cx| Bring::new(state.clone(), field.clone(), beside, window, cx));
		let subscriptions = [
			cx.subscribe_in(&state, window, |this, _, event, window, cx| match event {
				Changed::World | Changed::Start => this.follow(window, cx),
				Changed::Screen if this.is_in_sight(cx) => {
					this.look(cx);
					this.follow(window, cx);
				}
				Changed::Usage | Changed::Time => cx.notify(),
				Changed::Settings => {
					let placeholder = text::placeholder(cx);
					this.field
						.update(cx, |field, cx| field.set_placeholder(placeholder, cx));
				}
				_ => {}
			}),
			cx.subscribe_in(&field, window, |this, _, event, window, cx| match event {
				FieldEvent::Sent => this.send(window, cx),
				FieldEvent::Changed => this.keep_draft(cx),
				_ => {}
			}),
			cx.observe_in(&bring, window, |this: &mut Self, _, window, cx| {
				if std::mem::take(&mut this.is_going) {
					this.send(window, cx);
				}
				cx.notify();
			}),
			// The branch may be another and there may be an agent more when the person comes back.
			cx.observe_window_activation(window, |this, window, cx| {
				if window.is_window_active() && this.is_in_sight(cx) {
					this.look(cx);
				}
			}),
		];
		let mut this = Self {
			state,
			only,
			shown: None,
			agent: None,
			model: None,
			base: Start::DefaultBranch,
			field,
			bring,
			is_going: false,
			bottom: Rc::default(),
			_subscriptions: subscriptions,
		};
		this.follow(window, cx);
		this
	}

	pub fn write(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
		self.field
			.update(cx, |field, cx| field.set_text(text, window, cx));
		self.keep_draft(cx);
		self.field.focus_handle(cx).focus(window, cx);
	}

	fn is_in_sight(&self, cx: &App) -> bool {
		let screen = self.state.read(cx).screen;
		match self.only {
			Some(project) => screen == Screen::Project(project, ProjectPage::Tasks),
			None => screen == Screen::Home,
		}
	}

	fn project(&self, cx: &App) -> Option<ProjectId> {
		let state = self.state.read(cx);
		self.only
			.or_else(|| state.home_project().map(|project| project.id))
	}

	/// Shows what was being written for the project there is now.
	fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let project = self.project(cx);
		if self.shown != project {
			self.shown = project;
			self.base = Start::DefaultBranch;
			let beside = project.map_or(Beside::Nothing, Beside::Project);
			self.bring
				.update(cx, |bring, cx| bring.set_beside(beside, cx));
			self.look(cx);
		}
		let draft = project.map_or(Written::default(), |project| {
			self.state.read(cx).draft(project)
		});
		if mention::written(self.field.read(cx).pieces()) != draft {
			let pieces = mention::pieces(&draft, cx);
			self.field
				.update(cx, |field, cx| field.set_pieces(pieces, window, cx));
		}
		cx.notify();
	}

	/// Asks for what can change outside Astreo.
	fn look(&self, cx: &App) {
		let state = self.state.read(cx);
		if let Some(project) = self.shown {
			state.send(Command::LookAtBases(project));
		}
		if state
			.available
			.as_ref()
			.is_none_or(|agents| agents.is_empty())
		{
			state.send(Command::FindAgents);
		}
	}

	fn keep_draft(&mut self, cx: &mut Context<Self>) {
		let Some(project) = self.shown else { return };
		let text = mention::written(self.field.read(cx).pieces());
		self.state
			.update(cx, |state, _| state.set_draft(project, text));
	}

	/// Another project for what is already written, unless something was waiting there.
	pub fn choose_project(&mut self, project: ProjectId, cx: &mut Context<Self>) {
		let before = self.shown;
		self.state.update(cx, |state, cx| {
			if let Some(before) = before
				&& before != project
				&& state.draft(project).is_empty()
			{
				let text = state.draft(before).for_another_project();
				state.set_draft(project, text);
				state.set_draft(before, Written::default());
			}
			state.start_in(project, cx);
		});
	}

	/// After choosing something, what follows is writing.
	fn write_on(&self, window: &mut Window, cx: &mut Context<Self>) {
		self.field.focus_handle(cx).focus(window, cx);
		cx.notify();
	}

	/// The agents that are here and can work in the project.
	fn agents(&self, cx: &App) -> Option<Vec<Available>> {
		let state = self.state.read(cx);
		let project = self.shown.and_then(|id| state.world.project(id));
		let origin = project.map(|project| project.origin).unwrap_or_default();
		let fits = |available: &&Available| origin.takes(available.agent);
		let agents = state.available.as_ref()?.iter();
		Some(agents.filter(fits).cloned().collect())
	}

	/// The agent and the model the task would start with, or `None` when there is no agent.
	fn agent(&self, cx: &App) -> Option<(Agent, Option<astreo_engine::agent::Model>)> {
		let state = self.state.read(cx);
		let writes = &state.settings.roles.writes;
		let wanted = self.agent.unwrap_or(writes.agent);
		// Until the engine has looked, nobody knows that it is not there.
		let Some(agents) = self.agents(cx) else {
			return Some((wanted, None));
		};
		let agent = agents
			.iter()
			.find(|available| available.agent == wanted)
			.or(agents.first())?;
		let of_role = (writes.model.as_deref()).filter(|_| writes.agent == agent.agent);
		let find = |id: &str| agent.models.iter().find(|model| *model.id == *id);
		let model = (self.model.as_deref().and_then(find))
			.or_else(|| of_role.and_then(find))
			.or(agent.models.first());
		Some((agent.agent, model.cloned()))
	}

	fn base(&self, bases: Option<&Bases>) -> Start {
		let Some(bases) = bases else {
			return self.base.clone();
		};
		let has_default = bases.default.is_some() || bases.checked_out.is_none();
		match &self.base {
			Start::Branch(name) if bases.others.contains(name) => self.base.clone(),
			Start::CheckedOut if bases.checked_out.is_some() => Start::CheckedOut,
			_ if has_default => Start::DefaultBranch,
			_ => Start::CheckedOut,
		}
	}

	fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let bring = self.bring.read(cx);
		if bring.is_waiting() {
			self.is_going = true;
			return;
		}
		let text = bring.written(cx);
		let (Some(project), Some((agent, model))) = (self.shown, self.agent(cx)) else {
			return;
		};
		if text.is_empty() {
			return;
		}
		let bases = self.state.read(cx).bases(project);
		let base = self.base(bases.and_then(|bases| bases.as_ref().ok()));
		self.state.update(cx, |state, _| {
			state.send(Command::NewTask {
				project,
				text,
				agent,
				model: model.map(|model| model.id),
				base,
			});
			state.set_draft(project, Written::default());
		});
		self.field.update(cx, |field, cx| field.clear(window, cx));
	}

	fn project_choice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
		let world = self.state.read(cx).world.clone();
		let chosen = world.project(self.shown?)?;
		let theme = cx.theme();
		let trigger = div()
			.id("project")
			.role(Role::Button)
			.aria_label(chosen.name.clone())
			.tab_index(0)
			.flex()
			.items_center()
			.gap(px(7.))
			.h(px(28.))
			.px(px(9.))
			.rounded(px(8.))
			.hover(|style| style.bg(theme.fill_1))
			.focus_visible(|style| style.bg(theme.fill_2))
			.child(tile(look::tile(chosen.look), 16.))
			.child(div().max_w(px(180.)).truncate().child(chosen.name.clone()))
			.child(icon(IconName::ChevronDown).size(11.).color(theme.text_3));
		let this = cx.weak_entity();
		let items = world.projects.iter().map(|project| {
			let (id, this) = (project.id, this.clone());
			let item = menu_item(project.name.clone(), move |window, cx| {
				this.update(cx, |this, cx| {
					this.choose_project(id, cx);
					this.write_on(window, cx);
				})
				.ok();
			})
			.start(tile(look::tile(project.look), 16.))
			.chosen(id == chosen.id);
			match told_apart(&world, project) {
				Some(place) => item.note(place),
				None => item,
			}
		});
		let state = self.state.clone();
		let add = menu_item(sidebar::add_project(cx), move |_, cx| {
			state.update(cx, |state, cx| state.choose_project(cx));
		})
		.start(centered(icon(IconName::Plus).color(theme.text_3)));
		Some(
			menu("home-project", text::project(cx), trigger)
				.items(items)
				.item(add)
				.width(220.)
				.into_any_element(),
		)
	}

	/// Said before the task starts: it will wait until its account renews.
	fn stopped(&self, cx: &App) -> Option<Div> {
		let (agent, _) = self.agent(cx)?;
		let state = self.state.read(cx);
		let account =
			(state.accounts.iter()).find(|known| known.agent == agent && known.stopped)?;
		let words = usage::say_stopped(account, look::agent_name(agent), state.now, cx);
		Some(warning(words, cx.theme().warn_ink))
	}

	fn model_choice(&self, cx: &mut Context<Self>) -> AnyElement {
		let theme = cx.theme();
		let Some((agent, model)) = self.agent(cx) else {
			return warning(text::no_agents(cx), theme.warn_ink).into_any_element();
		};
		let mark = |agent| agent_mark(look::mark(agent), 13., false, cx).into_any_element();
		let name = match &model {
			Some(model) => model.name.clone(),
			None => look::agent_name(agent).to_owned(),
		};
		let agents = self.agents(cx).unwrap_or_default();
		let this = cx.weak_entity();
		let items: Vec<MenuItem> = agents
			.iter()
			.flat_map(choices)
			.map(|(its, its_model, name)| {
				let this = this.clone();
				let chosen = its == agent && its_model == model.as_ref().map(|m| m.id.clone());
				menu_item(name, move |window, cx| {
					this.update(cx, |this, cx| {
						(this.agent, this.model) = (Some(its), its_model.clone());
						this.write_on(window, cx);
					})
					.ok();
				})
				.start(mark(its))
				.chosen(chosen)
			})
			.collect();
		if items.len() < 2 {
			return div()
				.flex_none()
				.flex()
				.items_center()
				.gap(px(6.))
				.h(px(26.))
				.weight(500.)
				.child(mark(agent))
				.child(name)
				.into_any_element();
		}
		div()
			.flex_none()
			.ml(px(-4.))
			.child(
				menu(
					"home-model",
					text::model(cx),
					pill("model", name, Some(mark(agent)), cx),
				)
				.items(items),
			)
			.into_any_element()
	}

	/// What is in the way of a copy, and what puts it right.
	fn mend(
		&self,
		id: &'static str,
		said: &'static str,
		does: &'static str,
		cx: &App,
		act: impl Fn(&mut AppState, &mut Context<AppState>) + 'static,
	) -> AnyElement {
		let (theme, state) = (cx.theme(), self.state.clone());
		warning(said, theme.warn_ink)
			.id(id)
			.role(Role::Button)
			.aria_label(does)
			.tab_index(0)
			.h(px(28.))
			.px(px(7.))
			.mx(px(-7.))
			.rounded(px(8.))
			.cursor_pointer()
			.hover(|style| style.bg(theme.fill_1))
			.focus_visible(|style| style.bg(theme.fill_2))
			.on_click(move |_, _, cx| state.update(cx, |state, cx| act(state, cx)))
			.into_any_element()
	}

	/// The branch the task is copied from, or why there can't be a copy. In the home it only shows
	/// when there is something to choose.
	fn base_choice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
		let theme = cx.theme();
		let id = self.shown?;
		let state = self.state.read(cx);
		let bases = match state.bases(id)? {
			Ok(bases) => bases.clone(),
			Err(GitError::Gone) => {
				let (said, does) = (halt::no_folder(cx), text::find_folder(cx));
				return Some(self.mend("find-folder", said, does, cx, move |state, cx| {
					state.find_project(id, cx);
				}));
			}
			Err(missing @ (GitError::NotARepository | GitError::NoCommits)) => {
				let does = match missing {
					GitError::NoCommits => halt::first_commit(cx),
					_ => halt::begin_git(cx),
				};
				return Some(self.mend("begin-git", does, does, cx, move |state, _| {
					state.send(Command::BeginGit(id));
				}));
			}
			Err(failure) => {
				return Some(warning(why(failure, cx), theme.warn_ink).into_any_element());
			}
		};
		let base = self.base(Some(&bases));
		let branch = match &base {
			Start::CheckedOut => bases.checked_out.as_ref(),
			Start::DefaultBranch => bases.default.as_ref(),
			Start::Branch(name) => Some(name),
		}?;
		let label = || {
			branch_name(text::new_copy_of(branch, cx), cx)
				.flex_initial()
				.min_w_0()
				.max_w(px(230.))
				.overflow_hidden()
		};
		let first = [&bases.default, &bases.checked_out].into_iter().flatten();
		if first.count() + bases.others.len() < 2 {
			return self.only.map(|_| label().into_any_element());
		}
		let trigger = div()
			.id("base")
			.role(Role::Button)
			.aria_label(text::new_copy_of(branch, cx))
			.tab_index(0)
			.flex()
			.items_center()
			.gap(px(5.))
			.h(px(28.))
			.px(px(7.))
			.mx(px(-7.))
			.rounded(px(8.))
			.hover(|style| style.bg(theme.fill_1))
			.focus_visible(|style| style.bg(theme.fill_2))
			.child(label())
			.child(icon(IconName::ChevronDown).size(11.).color(theme.text_3));
		let this = cx.weak_entity();
		let item = |name: &str, start: Start| {
			let (this, is_chosen) = (this.clone(), start == base);
			menu_item(name.to_owned(), move |window, cx| {
				this.update(cx, |this, cx| {
					this.base = start.clone();
					this.write_on(window, cx);
				})
				.ok();
			})
			.start(icon(IconName::Branch).size(13.).color(theme.text_3))
			.chosen(is_chosen)
		};
		let default = bases.default.as_ref();
		let checked_out = bases.checked_out.as_ref();
		let others = bases.others.iter();
		Some(
			menu("home-base", text::base(cx), trigger)
				.items(default.map(|name| item(name, Start::DefaultBranch)))
				.items(
					checked_out
						.map(|name| item(name, Start::CheckedOut).note(text::checked_out(cx))),
				)
				.items(others.map(|name| item(name, Start::Branch(name.clone()))))
				.width(220.)
				.into_any_element(),
		)
	}
}

impl Render for Starter {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let writer = composer(text::placeholder(cx))
			.field(&self.field)
			.child(self.model_choice(cx))
			.children(
				self.only
					.is_none()
					.then(|| self.project_choice(cx))
					.flatten(),
			)
			.children(self.base_choice(cx))
			.children(self.stopped(cx));
		let writer = bring::actions(writer, &self.bring, cx).action(
			send_button(cx).on_click(cx.listener(|this, _, window, cx| this.send(window, cx))),
		);
		let room = window.viewport_size().height - self.bottom.get() - px(24.);
		let bottom = self.bottom.clone();
		let measure = canvas(
			move |bounds, _, _| bottom.set(bounds.bottom()),
			|_, (), _, _| {},
		);
		let menu = div()
			.absolute()
			.top_full()
			.left_0()
			.right_0()
			.pt(px(8.))
			.max_h(room.max(px(LEAST_ROOM)))
			.flex()
			.flex_col()
			.child(self.bring.clone());
		bring::takes_files(div(), &self.bring)
			.relative()
			.child(measure.absolute().inset_0())
			.child(bring::lit_by_files(div(), cx).child(writer))
			.child(deferred(menu).with_priority(1))
	}
}

/// What brings things to the message, where there is nothing to write in: only in the drawings.
pub fn with_actions(writer: Composer, cx: &App) -> Composer {
	if !is_drawing(cx) {
		return writer;
	}
	let action = |id: &'static str, glyph, name| {
		icon_button(id, glyph, name)
			.size(30., 14.)
			.hint(HintSide::Above, HintAlign::Right)
	};
	writer
		.action(action("bring", IconName::Mention, task::bring(cx)).key("@"))
		.action(action("dictate", IconName::Microphone, task::dictate(cx)))
}

pub fn send_button(cx: &App) -> astreo_ui::IconButton {
	let theme = cx.theme();
	icon_button("send", IconName::Enter, task::send(cx))
		.size(30., 14.)
		.radius(15.)
		.background(theme.fill_3)
		.color(theme.text_1)
		.hint(HintSide::Above, HintAlign::Right)
}

/// Why a task can't have a copy of its project, in the words its conversation would use.
fn why(failure: &GitError, cx: &App) -> &'static str {
	match failure {
		GitError::NoGit => halt::no_git(cx),
		GitError::NotARepository => halt::no_repository(cx),
		GitError::NoCommits => halt::no_commits(cx),
		GitError::NotOwned => halt::not_owned(cx),
		GitError::Gone => halt::no_folder(cx),
		GitError::Busy => halt::git_busy(cx),
		_ => halt::no_copy(cx),
	}
}

fn warning(words: impl Into<SharedString>, color: Hsla) -> Div {
	div()
		.flex_none()
		.flex()
		.items_center()
		.gap(px(5.))
		.text_color(color)
		.whitespace_nowrap()
		.child(icon(IconName::Warning).size(13.))
		.child(words.into())
}

fn centered(content: impl IntoElement) -> Div {
	div()
		.flex()
		.items_center()
		.justify_center()
		.size(px(16.))
		.child(content)
}

/// Each thing that can be chosen in an agent: its models, or itself while they are not known.
fn choices(available: &Available) -> Vec<(Agent, Option<Arc<str>>, String)> {
	let agent = available.agent;
	if available.models.is_empty() {
		return vec![(agent, None, look::agent_name(agent).to_owned())];
	}
	available
		.models
		.iter()
		.map(|model| (agent, Some(model.id.clone()), model.name.clone()))
		.collect()
}

/// A row of a list of things to start with.
pub fn way_in(
	id: impl Into<gpui::ElementId>,
	glyph: IconName,
	glyph_size: f32,
	words: impl Into<gpui::SharedString>,
	cx: &App,
) -> Stateful<Div> {
	let theme = cx.theme();
	let words = words.into();
	div()
		.id(id)
		.role(Role::Button)
		.aria_label(words.clone())
		.tab_index(0)
		.flex()
		.items_center()
		.gap(px(13.))
		.min_h(px(48.))
		.pl(px(14.))
		.pr(px(12.))
		.type_size(14., 20.)
		.hover(|style| style.bg(theme.fill_1))
		.focus_visible(|style| style.bg(theme.fill_2))
		.child(
			div()
				.flex_none()
				.w(px(26.))
				.flex()
				.justify_center()
				.child(icon(glyph).size(glyph_size).color(theme.text_3)),
		)
		.child(div().flex_1().min_w_0().child(words))
		.child(icon(IconName::ChevronRight).size(13.).color(theme.text_3))
}

/// The rows of [`way_in`], in their box.
pub fn ways_in(rows: Vec<Stateful<Div>>, cx: &App) -> Div {
	let theme = cx.theme();
	let last = rows.len().saturating_sub(1);
	let rows = rows.into_iter().enumerate().map(|(ix, row)| {
		row.when(ix == 0, |row| row.rounded_t(px(14.)))
			.when(ix == last, |row| row.rounded_b(px(14.)))
			.when(ix > 0, |row| {
				row.min_h(px(49.)).border_t_1().border_color(theme.line_1)
			})
	});
	astreo_ui::card(cx)
		.rounded(px(14.))
		.bg(gpui::transparent_black())
		.mt(px(14.))
		.flex()
		.flex_col()
		.children(rows)
}
