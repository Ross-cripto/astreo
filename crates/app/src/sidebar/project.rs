//! The row of a project: its menu, its name while it is changed, and moving it.

use std::{sync::Arc, time::Duration};

use astreo_engine::{Command, Origin, Project, ProjectId};
use astreo_ui::{
	ActiveTheme, Field, FieldEvent, HintAlign, HintSide, IconName, TextExt, field_area, float,
	icon, icon_button, menu, menu_item, tile,
};
use gpui::{
	AnyElement, App, Context, DragMoveEvent, Entity, Focusable, MouseButton, Pixels, Render,
	Subscription, Window, div, prelude::*, px,
};

use super::{
	Look, Sidebar,
	rows::{self, Row},
};
use crate::{
	Screen, look,
	projects::told_apart,
	text::{home, settings as words, sidebar as text},
};

/// How near an edge of the list a dragged project makes it scroll.
const EDGE: Pixels = px(28.);

pub struct Renaming {
	pub project: ProjectId,
	field: Entity<Field>,
	_subscription: Subscription,
}

/// A project on its way to another place.
#[derive(Clone)]
pub struct Dragged(Arc<Project>);

impl Render for Dragged {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		float(cx)
			.flex()
			.items_center()
			.gap(px(8.))
			.h(px(30.))
			.max_w(px(220.))
			.px(px(8.))
			.rounded(px(7.))
			.sans()
			.type_size(13., 16.)
			.weight(600.)
			.text_color(cx.theme().text_1)
			.child(tile(look::tile(self.0.look), 20.))
			.child(div().min_w_0().truncate().child(self.0.name.clone()))
	}
}

impl Sidebar {
	pub(super) fn project_row(
		&self,
		project: &Arc<Project>,
		look: Look,
		cx: &mut Context<Self>,
	) -> impl IntoElement + use<> {
		let theme = cx.theme();
		let id = project.id;
		let screen = self.in_view(cx);
		let selected = matches!(screen, Screen::Project(open, _) if open == id);
		let has_open = match screen {
			Screen::Task(task) => project.tasks.iter().any(|known| known.id == task),
			_ => false,
		};
		let folded = project.tasks.is_empty() || self.folded.contains(&id);
		let chevron = if folded {
			IconName::ChevronRight
		} else {
			IconName::ChevronDown
		};
		let quiet = || {
			div()
				.flex_none()
				.flex()
				.items_center()
				.gap(px(4.))
				.small()
				.weight(400.)
				.text_color(theme.text_3)
		};
		// Both do not fit, and without its folder there is nothing in the box.
		let boxed = (project.origin == Origin::Others && !project.missing).then(|| {
			quiet()
				.child(icon(IconName::Box).size(12.))
				.child(text::boxed(cx))
		});
		let place = told_apart(&self.world, project).map(|place| {
			quiet()
				.flex_initial()
				.min_w_0()
				.child(div().truncate().child(place))
		});
		let missing = project.missing.then(|| quiet().child(text::no_folder(cx)));

		let fold = div()
			.id(("fold", id.0 as u64))
			.flex_none()
			.ml(px(-3.))
			.child(icon(chevron).size(12.).color(theme.text_3))
			.when(!project.tasks.is_empty(), |fold| {
				fold.on_click(cx.listener(move |this, _, _, cx| {
					cx.stop_propagation();
					this.set_folded(id, !folded, cx);
				}))
			});
		let name = match self.renaming.as_ref().filter(|now| now.project == id) {
			Some(renaming) => field_area(&renaming.field, cx)
				.flex_1()
				.min_w_0()
				.ml(px(-5.))
				.px(px(5.))
				.py(px(3.))
				.rounded(px(5.))
				.bg(theme.pane)
				.border_1()
				.border_color(theme.accent)
				.child(renaming.field.clone())
				.into_any_element(),
			None => div()
				.min_w_0()
				.truncate()
				.when(project.missing, |name| name.text_color(theme.text_3))
				.child(project.name.clone())
				.into_any_element(),
		};
		let is_named = self.renaming.as_ref().is_some_and(|now| now.project == id);

		let has_menu = self.menu_of == Some(id) && self.menu.is_open(cx);
		let near = look.active || has_menu;
		let hidden = |shown: bool, button: AnyElement| {
			div()
				.flex_none()
				.when(!shown, |button| {
					button
						.opacity(0.)
						.group_hover("project", |style| style.opacity(1.))
				})
				.child(button)
		};
		let add = icon_button(
			("new-task-in", id.0 as u64),
			IconName::Plus,
			text::new_task_in(&project.name, cx),
		)
		.size(22., 13.)
		.tab_stop(look.active)
		.hint(HintSide::Below, HintAlign::Right)
		.on_click(cx.listener(move |this, _, _, cx| {
			this.state.update(cx, |state, cx| state.start_in(id, cx));
		}));

		div()
			.group("project")
			.flex()
			.items_center()
			.h(px(30.))
			.pr(px(3.))
			.rounded(px(7.))
			.when(selected, |head| head.bg(theme.fill_3))
			.when(!selected, |head| {
				head.hover(|style| style.bg(theme.fill_2))
					.when(has_menu, |head| head.bg(theme.fill_2))
			})
			.on_mouse_down(
				MouseButton::Right,
				cx.listener(move |this, _, window, cx| {
					// The list would take the keyboard from the menu.
					window.prevent_default();
					this.open_menu(id, window, cx);
				}),
			)
			.child(
				self.stop(("project", id.0 as u64), project.name.clone(), look, cx)
					.aria_level(1)
					.aria_expanded(!folded)
					.aria_selected(selected)
					.flex_1()
					.min_w_0()
					.flex()
					.items_center()
					.gap(px(8.))
					.h(px(30.))
					.pl(px(6.))
					.rounded(px(7.))
					.weight(600.)
					.child(
						div()
							.flex_none()
							.when(project.missing, |tile| tile.opacity(0.5))
							.child(tile(look::tile(project.look), 20.)),
					)
					.child(name)
					.when(!is_named, |name| {
						name.child(fold)
							.children(place)
							.children(boxed)
							.children(missing)
							.on_drag(Dragged(project.clone()), |dragged, _, _, cx| {
								cx.new(|_| dragged.clone())
							})
					}),
			)
			.child(hidden(near, self.more_button(project, look, has_menu, cx)))
			.child(hidden(has_open || selected || near, add.into_any_element()))
	}

	fn more_button(
		&self,
		project: &Arc<Project>,
		look: Look,
		is_open: bool,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let id = project.id;
		let name = text::more_of(&project.name, cx);
		let more = icon_button(("project-more", id.0 as u64), IconName::More, name.clone())
			.size(22., 13.)
			.tab_stop(look.active)
			.hint(HintSide::Below, HintAlign::Right);
		if !is_open {
			return more
				.on_click(cx.listener(move |this, _, window, cx| this.open_menu(id, window, cx)))
				.into_any_element();
		}
		let this = cx.weak_entity();
		let act = |act: fn(&mut Self, ProjectId, &mut Window, &mut Context<Self>)| {
			let this = this.clone();
			move |window: &mut Window, cx: &mut App| {
				this.update(cx, |this, cx| act(this, id, window, cx)).ok();
			}
		};
		let alt = |key: &str| {
			if cfg!(target_os = "macos") {
				format!("⌥{key}")
			} else {
				format!("Alt+{key}")
			}
		};
		let can_go = |up| rows::step(&self.world, id, up).is_some();
		let mut items = vec![menu_item(
			text::new_task(cx),
			act(|this, id, _, cx| {
				this.state.update(cx, |state, cx| state.start_in(id, cx));
			}),
		)];
		if project.missing {
			items.push(menu_item(
				home::find_folder(cx),
				act(|this, id, _, cx| {
					this.state
						.update(cx, |state, cx| state.find_project(id, cx));
				}),
			));
		}
		items.push(menu_item(text::rename(cx), act(Self::rename)).note("F2"));
		items.push(menu_item(
			words::permissions(cx),
			act(|this, id, _, cx| {
				this.state
					.update(cx, |state, cx| state.open_permissions(id, cx));
			}),
		));
		if can_go(true) {
			let up = act(|this, id, _, cx| this.move_one(id, true, cx));
			items.push(menu_item(text::move_up(cx), up).note(alt("↑")));
		}
		if can_go(false) {
			let down = act(|this, id, _, cx| this.move_one(id, false, cx));
			items.push(menu_item(text::move_down(cx), down).note(alt("↓")));
		}
		items.push(
			menu_item(
				text::remove(cx),
				act(|this, id, _, cx| {
					this.state
						.update(cx, |state, cx| state.remove_project(id, cx));
				}),
			)
			.danger(),
		);
		menu(("project-menu", id.0 as u64), name, more)
			.handle(&self.menu)
			.place(HintSide::Below, HintAlign::Right)
			.items(items)
			.into_any_element()
	}

	pub(super) fn open_menu(
		&mut self,
		project: ProjectId,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		self.menu_of = Some(project);
		self.menu.open(window, cx);
		cx.notify();
	}

	pub(super) fn rename(
		&mut self,
		project: ProjectId,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		let Some(name) = self.world.project(project).map(|known| known.name.clone()) else {
			return;
		};
		let field = cx.new(|cx| {
			Field::new(window, cx)
				.label(text::rename(cx))
				.type_size(13., 16.)
				.text_to_edit(&name)
		});
		let subscription = cx.subscribe_in(&field, window, |this, _, event, window, cx| {
			let (keep, stay) = match event {
				FieldEvent::Sent => (true, true),
				FieldEvent::Blurred => (true, false),
				FieldEvent::Cancelled => (false, true),
				_ => return,
			};
			let Some(renaming) = this.renaming.take() else {
				return;
			};
			let name = renaming.field.read(cx).text().trim().to_owned();
			let project = renaming.project;
			let before = this.world.project(project).map(|known| known.name.as_str());
			if keep && !name.is_empty() && before != Some(name.as_str()) {
				let state = this.state.read(cx);
				state.send(Command::RenameProject { project, name });
			}
			if stay {
				this.focus.focus(window, cx);
			}
			cx.notify();
		});
		field.focus_handle(cx).focus(window, cx);
		self.renaming = Some(Renaming {
			project,
			field,
			_subscription: subscription,
		});
		cx.notify();
	}

	pub(super) fn move_one(&mut self, project: ProjectId, up: bool, cx: &mut Context<Self>) {
		if let Some(to) = rows::step(&self.world, project, up) {
			let state = self.state.read(cx);
			state.send(Command::MoveProject { project, to });
		}
	}

	pub(super) fn on_drag(
		&mut self,
		event: &DragMoveEvent<Dragged>,
		_: &mut Window,
		cx: &mut Context<Self>,
	) {
		let project = event.drag(cx).0.clone();
		self.drag.pointer = event.event.position.y;
		self.aim(&project, cx);
		if self.pull() != px(0.) && !self.drag.scrolls {
			self.drag.scrolls = true;
			cx.spawn(async move |this, cx| {
				loop {
					cx.background_executor()
						.timer(Duration::from_millis(16))
						.await;
					let goes_on = this.update(cx, |this, cx| {
						let pull = this.pull();
						this.drag.scrolls = cx.has_active_drag() && pull != px(0.);
						if this.drag.scrolls {
							this.list.scroll_by(pull);
							this.aim(&project, cx);
						}
						this.drag.scrolls
					});
					if !goes_on.unwrap_or(false) {
						break;
					}
				}
			})
			.detach();
		}
	}

	pub(super) fn on_drop(&mut self, dragged: &Dragged, _: &mut Window, cx: &mut Context<Self>) {
		let project = dragged.0.id;
		let Some((_, before)) = self.drag.target.take().filter(|(id, _)| *id == project) else {
			return;
		};
		if let Some(to) = rows::place(&self.world, project, before) {
			let state = self.state.read(cx);
			state.send(Command::MoveProject { project, to });
		}
		cx.notify();
	}

	/// How much the list goes up or down because of where the pointer is.
	fn pull(&self) -> Pixels {
		let bounds = self.list.viewport_bounds();
		let (over, under) = (
			bounds.top() + EDGE - self.drag.pointer,
			self.drag.pointer - (bounds.bottom() - EDGE),
		);
		let fast = |inside: Pixels| (inside / 2.).min(px(14.));
		if over > px(0.) {
			-fast(over)
		} else if under > px(0.) {
			fast(under)
		} else {
			px(0.)
		}
	}

	/// Chooses the place nearest to the pointer, among those in sight.
	fn aim(&mut self, project: &Project, cx: &mut Context<Self>) {
		let places = self.lines.iter().enumerate().filter_map(|(ix, line)| {
			let Row::Project(other) = &line.row else {
				return None;
			};
			let bounds = self.list.bounds_for_item(ix)?;
			(other.origin == project.origin).then(|| (Some(other.id), bounds.top()))
		});
		let last = self.last_row(project.origin);
		let end = last.and_then(|ix| Some((None, self.list.bounds_for_item(ix)?.bottom())));
		let nearest = places
			.chain(end)
			.min_by_key(|(_, y)| (*y - self.drag.pointer).abs());
		self.drag.target = nearest
			.filter(|(before, _)| rows::place(&self.world, project.id, *before).is_some())
			.map(|(before, _)| (project.id, before));
		cx.notify();
	}

	/// The last row of a part of the list.
	fn last_row(&self, origin: Origin) -> Option<usize> {
		let others = (self.lines.iter()).position(|line| matches!(line.row, Row::OthersLabel));
		match (origin, others) {
			(Origin::Own, Some(label)) => label.checked_sub(1),
			_ => self.lines.len().checked_sub(1),
		}
	}

	/// Where the dragged project would go.
	pub(super) fn drop_line(&self, ix: usize, above: f32, cx: &App) -> Option<AnyElement> {
		let (project, before) = self.drag.target.filter(|_| cx.has_active_drag())?;
		let line = div()
			.absolute()
			.left(px(4.))
			.right(px(4.))
			.h(px(2.))
			.rounded(px(1.))
			.bg(cx.theme().accent);
		let line = match (&self.lines[ix].row, before) {
			(Row::Project(other), Some(before)) if other.id == before => {
				line.top(px(above / 2. - 1.))
			}
			(_, None) => {
				let origin = self.world.project(project)?.origin;
				if self.last_row(origin) != Some(ix) {
					return None;
				}
				line.bottom(px(-2.))
			}
			_ => return None,
		};
		Some(line.into_any_element())
	}
}
