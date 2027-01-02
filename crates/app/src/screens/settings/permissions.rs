//! When an agent has to hand in a plan, and what it may do without asking.

use astreo_engine::{Command, Origin, Permissions, ProjectId, limits::Scope, plan::Delicate};
use astreo_ui::{
	ActiveTheme, ButtonKind, Field, FieldEvent, button, edge, field_area, form_box, form_row,
	form_row_with, section, switch, tile,
};
use gpui::{
	App, Context, Entity, Focusable, Render, Role, SharedString, Subscription, Window, div,
	prelude::*, px,
};

use super::{follow, page};
use crate::{
	AppState, Changed, look, screens::project::harness::unreadable, text::settings as words,
};

pub(super) const BUILT: bool = true;

/// No plan is so large that more would mean something.
const MOST_FILES: usize = 999;

pub(super) struct PermissionsPage {
	state: Entity<AppState>,
	files: Entity<Field>,
	/// It was left with something that is not a number of files.
	wrong: bool,
	_subscriptions: [Subscription; 3],
}

type Pick = fn(&mut Permissions) -> &mut bool;

impl PermissionsPage {
	pub(super) fn new(
		state: Entity<AppState>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let text = permissions(&state, cx).files.to_string();
		let files = cx.new(|cx| {
			let mut field = Field::new(window, cx)
				.label(words::how_many_files(cx))
				.centered();
			field.set_text(&text, window, cx);
			field
		});
		let subscriptions = [
			follow(&state, cx),
			cx.subscribe_in(&state, window, |this, _, event, window, cx| {
				let focused = this.files.focus_handle(cx).is_focused(window);
				if matches!(event, Changed::Settings | Changed::Harness) {
					if !focused && !this.wrong {
						this.write_files(window, cx);
					}
					cx.notify();
				}
			}),
			cx.subscribe_in(&files, window, |this, _, event, window, cx| {
				match event {
					FieldEvent::Changed => this.wrong = false,
					FieldEvent::Sent | FieldEvent::Blurred => this.read_files(window, cx),
					FieldEvent::Cancelled => {
						this.wrong = false;
						this.write_files(window, cx);
					}
					_ => return,
				}
				cx.notify();
			}),
		];
		Self {
			state,
			files,
			wrong: false,
			_subscriptions: subscriptions,
		}
	}

	fn read_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let written = files(&self.files.read(cx).text());
		self.wrong = written.is_none();
		if let Some(files) = written {
			if permissions(&self.state, cx).files != files {
				change(&self.state, cx, |permissions| permissions.files = files);
			}
			let text = files.to_string();
			self.files
				.update(cx, |field, cx| field.set_text(&text, window, cx));
		}
	}

	/// As the engine has it.
	fn write_files(&self, window: &mut Window, cx: &mut Context<Self>) {
		let text = permissions(&self.state, cx).files.to_string();
		self.files
			.update(cx, |field, cx| field.set_text(&text, window, cx));
	}

	fn plan(&self, permissions: &Permissions, cx: &App) -> impl IntoElement + use<> {
		let theme = cx.theme();
		let asks = |delicate: Delicate, name: &'static str| {
			switch(
				name,
				name,
				permissions.asks_for(delicate),
				changes(&self.state, move |permissions, on| {
					permissions.ask_for(delicate, on);
				}),
			)
		};
		let data = words::stored_data(cx);
		let rest = [
			(Delicate::Payments, words::payments(cx)),
			(Delicate::SignIn, words::access(cx)),
			(Delicate::Library, words::new_library(cx)),
		];
		let number = field_area(&self.files, cx)
			.flex()
			.items_center()
			.w(px(44.))
			.h(px(26.))
			.px(px(4.))
			.rounded(px(7.))
			.bg(theme.fill_2)
			.when(self.wrong, |area| {
				area.shadow(edge(theme.bad)).text_color(theme.bad_ink)
			})
			.child(self.files.clone());
		let many = div()
			.flex_none()
			.flex()
			.items_center()
			.gap(px(10.))
			.child(number)
			.child(self.switch(
				"many-files",
				words::stop_at_many(cx),
				permissions,
				|permissions| &mut permissions.many_files,
			));
		section(words::asks_for_the_plan(cx))
			.note(words::the_rest_starts(cx))
			.child(
				form_box()
					.row(
						form_row_with(data, words::stored_data_is(cx), cx)
							.child(asks(Delicate::Data, data)),
					)
					.rows(rest.map(|(delicate, name)| form_row(name).child(asks(delicate, name))))
					.row(form_row(words::many_files(cx)).child(many)),
			)
	}

	/// `sends` is whether something can leave without the person, which to a project of others never does.
	fn alone(&self, permissions: &Permissions, sends: bool, cx: &App) -> impl IntoElement + use<> {
		let open_pull = words::open_pull(cx);
		section(words::without_asking(cx)).child(
			form_box()
				.rows(sends.then(|| {
					form_row_with(open_pull, words::merging_is_yours(cx), cx).child(self.switch(
						"open-pull",
						open_pull,
						permissions,
						|permissions| &mut permissions.opens_pull,
					))
				}))
				.row(form_row(words::start_web_of_project(cx)).child(self.switch(
					"start-web",
					words::start_web(cx),
					permissions,
					|permissions| &mut permissions.starts_web,
				)))
				.row(form_row(words::search_web(cx)).child(self.switch(
					"search-web",
					words::search_web(cx),
					permissions,
					|permissions| &mut permissions.searches,
				))),
		)
	}

	/// The hosts that the person gave to all the tasks of a project, if there are any.
	fn hosts(&self, project: ProjectId, cx: &App) -> Option<impl IntoElement + use<>> {
		let hosts = self.state.read(cx).harnesses.hosts_of(project);
		let rows = hosts.enumerate().map(|(index, host)| {
			let (state, host) = (self.state.clone(), host.clone());
			let remove = button(("remove-host", index), words::remove(cx))
				.kind(ButtonKind::Bare)
				.height(28.)
				.color(cx.theme().bad_ink)
				.name(words::remove_device(&host, cx));
			form_row(host.clone()).child(div().mr(px(-10.)).child(remove.on_click(
				move |_, _, cx| {
					let host = host.clone();
					state.read(cx).send(Command::CloseHost { project, host });
				},
			)))
		});
		let rows: Vec<_> = rows.collect();
		(!rows.is_empty()).then(|| section(words::can_get_into(cx)).child(form_box().rows(rows)))
	}

	/// The last one that was taken away, while it can come back.
	fn undo(&self, project: ProjectId, cx: &App) -> Option<impl IntoElement + use<>> {
		let state = self.state.read(cx);
		let (of, host) = state.harnesses.closed_host.as_ref()?;
		let state = self.state.clone();
		let undo = || {
			div()
				.id("removed-host")
				.role(Role::Status)
				.flex()
				.items_center()
				.gap(px(6.))
				.text_color(cx.theme().text_3)
				.child(
					// The longest host would push the rest out of the page.
					div()
						.max_w(px(220.))
						.truncate()
						.child(words::removed_host(host, cx)),
				)
				.child(
					button("undo-host", words::undo(cx))
						.kind(ButtonKind::Bare)
						.height(28.)
						.on_click(move |_, _, cx| state.read(cx).send(Command::UndoCloseHost)),
				)
		};
		(*of == project).then(undo)
	}

	fn switch(
		&self,
		id: &'static str,
		name: &'static str,
		permissions: &Permissions,
		pick: Pick,
	) -> impl IntoElement + use<> {
		let on = *pick(&mut permissions.clone());
		switch(
			id,
			name,
			on,
			changes(&self.state, move |permissions, on| *pick(permissions) = on),
		)
	}
}

/// Of the project the page is about, or of all.
fn permissions(state: &Entity<AppState>, cx: &App) -> Permissions {
	let state = state.read(cx);
	state.permissions(state.permissions_of)
}

fn change(state: &Entity<AppState>, cx: &App, change: impl FnOnce(&mut Permissions)) {
	let state = state.read(cx);
	state.change_permissions(state.permissions_of, change);
}

fn changes(
	state: &Entity<AppState>,
	set: impl Fn(&mut Permissions, bool) + 'static,
) -> impl Fn(bool, &mut Window, &mut App) + 'static {
	let state = state.clone();
	move |on, _, cx| change(&state, cx, |permissions| set(permissions, on))
}

/// How many files the person wrote, if it is a number of them.
fn files(text: &str) -> Option<usize> {
	let files = text.trim().parse().ok()?;
	(1..=MOST_FILES).contains(&files).then_some(files)
}

pub(super) fn settings(cx: &App) -> Vec<SharedString> {
	[
		words::stored_data(cx),
		words::payments(cx),
		words::access(cx),
		words::new_library(cx),
		words::stop_at_many(cx),
		words::open_pull(cx),
		words::start_web_of_project(cx),
		words::search_web(cx),
	]
	.map(SharedString::from)
	.into()
}

impl Render for PermissionsPage {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let state = self.state.read(cx);
		let project = state
			.permissions_of
			.and_then(|project| state.world.project(project));
		let Some(project) = project else {
			let permissions = permissions(&self.state, cx);
			return page(words::permissions(cx))
				.about(format!(
					"{} {}",
					words::for_all(cx),
					words::each_can_change(cx)
				))
				.child(self.plan(&permissions, cx))
				.child(self.alone(&permissions, true, cx));
		};
		let mark = tile(look::tile(project.look), 20.);
		let back = self.state.clone();
		let of_project = page(format!("{} · {}", words::permissions(cx), project.name))
			.mark(mark)
			.action(
				div()
					.flex()
					.items_center()
					.gap(px(8.))
					.children(self.undo(project.id, cx))
					.child(
						button("all-projects", words::all_projects(cx))
							.height(28.)
							.on_click(move |_, _, cx| {
								back.update(cx, |state, cx| state.leave_project_permissions(cx));
							}),
					),
			);
		let broken = |error| {
			let here = Scope::Project(project.id);
			unreadable(error, here, &self.state, cx).py(px(24.))
		};
		if let Some(Err(error)) = state.harnesses.permissions.get(&project.id) {
			return of_project.child(broken(error));
		}
		let hosts = state.harnesses.hosts.get(&project.id);
		let unread = hosts.and_then(|hosts| hosts.as_ref().err()).map(broken);
		let permissions = permissions(&self.state, cx);
		let is_own = project.origin == Origin::Own;
		of_project
			.child(self.plan(&permissions, cx))
			.child(self.alone(&permissions, is_own, cx))
			.children(self.hosts(project.id, cx))
			.children(unread)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_number_of_files_is_one_that_can_be_reached() {
		assert_eq!(files(" 12 "), Some(12));
		for text in ["", "0", "-3", "1000", "doce", "1.5"] {
			assert_eq!(files(text), None, "{text}");
		}
	}
}
