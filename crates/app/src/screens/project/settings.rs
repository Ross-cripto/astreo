//! What can be done with a project as a whole, behind the button of its bar.

use astreo_engine::{Command, ProjectId};
use astreo_ui::{
	ActiveTheme, ButtonKind, Field, FieldEvent, HintAlign, HintSide, IconButton, IconName, TextExt,
	button, field_area, float, icon_button, menu, menu_item,
};
use gpui::{
	AnyElement, App, Context, Entity, FocusHandle, Focusable, IntoElement, KeyDownEvent,
	RenderOnce, Role, Subscription, Window, anchored, deferred, div, prelude::*, px,
};

use crate::{
	AppState,
	backgrounds::walk,
	text::{project as text, settings as words},
};

#[derive(IntoElement)]
pub struct ProjectSettings {
	state: Entity<AppState>,
	project: ProjectId,
	button: Option<IconButton>,
}

pub fn project_settings(state: &Entity<AppState>, project: ProjectId) -> ProjectSettings {
	ProjectSettings {
		state: state.clone(),
		project,
		button: None,
	}
}

impl ProjectSettings {
	/// What opens it, where it is not in the bar of the project.
	pub fn button(mut self, button: IconButton) -> Self {
		self.button = Some(button);
		self
	}
}

/// What a choice of the menu needs to know before it does anything.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ask {
	Name,
	Removal,
}

struct Asking {
	ask: Option<Ask>,
	name: Entity<Field>,
	focus: FocusHandle,
	/// Where the keyboard goes back to.
	before: Option<FocusHandle>,
	_sent: Subscription,
}

impl Asking {
	fn new(
		state: Entity<AppState>,
		project: ProjectId,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let label = text::name_of_project(cx);
		let name = cx.new(|cx| {
			Field::new(window, cx)
				.label(label)
				.type_size(13., 18.)
				.enter_sends()
		});
		let sent = cx.subscribe_in(&name, window, move |this, _, event, window, cx| {
			if matches!(event, FieldEvent::Sent) {
				this.rename(&state, project, window, cx);
			}
		});
		Self {
			ask: None,
			name,
			focus: cx.focus_handle(),
			before: None,
			_sent: sent,
		}
	}

	fn open(&mut self, ask: Ask, name: &str, window: &mut Window, cx: &mut Context<Self>) {
		self.ask = Some(ask);
		self.before = window.focused(cx);
		match ask {
			Ask::Name => {
				self.name.update(cx, |field, cx| {
					field.set_text(name, window, cx);
					field.select_all(window, cx);
				});
				self.name.focus_handle(cx).focus(window, cx);
			}
			Ask::Removal => self.focus.focus(window, cx),
		}
		cx.notify();
	}

	fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		self.ask = None;
		if let Some(before) = self.before.take() {
			before.focus(window, cx);
		}
		cx.notify();
	}

	fn rename(
		&mut self,
		state: &Entity<AppState>,
		project: ProjectId,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		let name = self.name.read(cx).text().trim().to_owned();
		if !name.is_empty() {
			state
				.read(cx)
				.send(Command::RenameProject { project, name });
		}
		self.close(window, cx);
	}
}

impl RenderOnce for ProjectSettings {
	fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
		let Self {
			state,
			project,
			button,
		} = self;
		let asking = window.use_keyed_state(("project-settings-ask", project.0 as u64), cx, {
			let state = state.clone();
			move |window, cx| Asking::new(state, project, window, cx)
		});
		let world = state.read(cx).world.clone();
		// The system of this computer can't open what is in another.
		let is_device = state.read(cx).is_device();
		let known = world.project(project);
		let name = known.map(|known| known.name.clone()).unwrap_or_default();
		let folder = known
			.filter(|known| !known.missing && !is_device)
			.map(|known| known.path.clone());

		let ask = |what: Ask| {
			let (asking, name) = (asking.clone(), name.clone());
			move |window: &mut Window, cx: &mut App| {
				asking.update(cx, |asking, cx| asking.open(what, &name, window, cx));
			}
		};
		let show = if cfg!(target_os = "macos") {
			text::show_in_finder(cx)
		} else {
			text::show_folder(cx)
		};
		let label = text::settings_of(&name, cx);
		let button = button.unwrap_or_else(|| {
			icon_button("project-settings", IconName::Settings, label.clone())
				.hint(HintSide::Below, HintAlign::Right)
		});
		let choices = menu("project-menu", label, button)
			.place(HintSide::Below, HintAlign::Right)
			.item(menu_item(text::rename(cx), ask(Ask::Name)))
			.item(menu_item(words::permissions(cx), {
				let state = state.clone();
				move |_, cx| state.update(cx, |state, cx| state.open_permissions(project, cx))
			}))
			.items(folder.map(|folder| menu_item(show, move |_, cx| cx.reveal_path(&folder))))
			.item(menu_item(text::remove(cx), ask(Ask::Removal)).danger());

		let open = asking.read(cx).ask;
		let question = open.map(|what| match what {
			Ask::Name => rename(&asking, &state, project, cx),
			Ask::Removal => remove(&asking, &state, project, &name, cx),
		});
		div()
			.relative()
			.flex_none()
			.child(choices)
			.children(question.map(|question| over(&asking, question, cx)))
	}
}

fn rename(
	asking: &Entity<Asking>,
	state: &Entity<AppState>,
	project: ProjectId,
	cx: &App,
) -> AnyElement {
	let theme = cx.theme();
	let field = asking.read(cx).name.clone();
	let (asking, state) = (asking.clone(), state.clone());
	div()
		.flex()
		.items_center()
		.gap(px(8.))
		.child(
			field_area(&field, cx)
				.flex_1()
				.min_w_0()
				.px(px(9.))
				.py(px(5.))
				.rounded(px(7.))
				.bg(theme.fill_2)
				.child(field),
		)
		.child(
			button("rename", text::rename_do(cx))
				.kind(ButtonKind::Main)
				.height(28.)
				.on_click(move |_, window, cx| {
					asking.update(cx, |asking, cx| asking.rename(&state, project, window, cx));
				}),
		)
		.into_any_element()
}

fn remove(
	asking: &Entity<Asking>,
	state: &Entity<AppState>,
	project: ProjectId,
	name: &str,
	cx: &App,
) -> AnyElement {
	let theme = cx.theme();
	let (keep, asking, state) = (asking.clone(), asking.clone(), state.clone());
	div()
		.flex()
		.flex_col()
		.child(
			div()
				.type_size(14., 19.)
				.weight(600.)
				.child(text::remove_question(name, cx)),
		)
		.child(
			div()
				.mt(px(4.))
				.line_height(px(18.))
				.text_color(theme.text_2)
				.child(text::remove_keeps(cx)),
		)
		.child(
			div()
				.flex()
				.justify_end()
				.gap(px(6.))
				.mt(px(14.))
				.child(
					button("keep-project", text::cancel(cx))
						.kind(ButtonKind::Bare)
						.height(28.)
						.on_click(move |_, window, cx| {
							keep.update(cx, |asking, cx| asking.close(window, cx));
						}),
				)
				.child(
					button("remove-project", text::remove_do(cx))
						.kind(ButtonKind::Danger)
						.height(28.)
						.on_click(move |_, window, cx| {
							asking.update(cx, |asking, cx| asking.close(window, cx));
							state.update(cx, |state, cx| state.remove_project(project, cx));
						}),
				),
		)
		.into_any_element()
}

/// Under the button, over everything else.
fn over(asking: &Entity<Asking>, question: AnyElement, cx: &App) -> impl IntoElement + use<> {
	let theme = cx.theme();
	let (keys, out) = (asking.clone(), asking.clone());
	let question = float(cx)
		.id("project-question")
		.role(Role::Dialog)
		.track_focus(&asking.read(cx).focus)
		.occlude()
		.w(px(320.))
		.p(px(12.))
		.rounded(px(10.))
		.sans()
		.type_size(13., 16.)
		.weight(400.)
		.text_color(theme.text_1)
		.child(question)
		.on_mouse_down_out(move |_, window, cx| {
			out.update(cx, |asking, cx| asking.close(window, cx));
		})
		.on_key_down(move |event: &KeyDownEvent, window, cx| {
			if event.keystroke.key == "escape" {
				cx.stop_propagation();
				keys.update(cx, |asking, cx| asking.close(window, cx));
			} else if event.keystroke.key == "tab" {
				let focus = keys.read(cx).focus.clone();
				walk(&focus, event, window, cx);
			}
		});
	div()
		.absolute()
		.size_0()
		.top_full()
		.right_0()
		.mt(px(5.))
		.child(
			deferred(
				anchored()
					.anchor(gpui::Anchor::TopRight)
					.snap_to_window_with_margin(px(8.))
					.child(question),
			)
			.with_priority(2),
		)
}
