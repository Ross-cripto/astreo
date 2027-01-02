//! When an agent has to hand in a plan, and what it may do without asking.

use astreo_engine::{Permissions, plan::Delicate};
use astreo_ui::{
	ActiveTheme, Field, FieldEvent, edge, field_area, form_box, form_row, form_row_with, section,
	switch,
};
use gpui::{
	App, Context, Entity, Focusable, Render, SharedString, Subscription, Window, div, prelude::*,
	px,
};

use super::{changes, follow, page};
use crate::{AppState, Changed, chrome, text::settings as words};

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
		let text = state.read(cx).settings.permissions.files.to_string();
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
				if matches!(event, Changed::Settings) && !focused && !this.wrong {
					this.write_files(window, cx);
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
			let state = self.state.read(cx);
			if state.settings.permissions.files != files {
				state.change_settings(|settings| settings.permissions.files = files);
			}
			let text = files.to_string();
			self.files
				.update(cx, |field, cx| field.set_text(&text, window, cx));
		}
	}

	/// As the engine has it.
	fn write_files(&self, window: &mut Window, cx: &mut Context<Self>) {
		let text = self.state.read(cx).settings.permissions.files.to_string();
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
				changes(&self.state, move |settings, on| {
					settings.permissions.ask_for(delicate, on);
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

	fn alone(&self, permissions: &Permissions, cx: &App) -> impl IntoElement + use<> {
		let open_pull = words::open_pull(cx);
		section(words::without_asking(cx)).child(
			form_box()
				.row(
					form_row_with(open_pull, words::merging_is_yours(cx), cx).child(self.switch(
						"open-pull",
						open_pull,
						permissions,
						|permissions| &mut permissions.opens_pull,
					)),
				)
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
			changes(&self.state, move |settings, on| {
				*pick(&mut settings.permissions) = on;
			}),
		)
	}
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
		let permissions = self.state.read(cx).settings.permissions.clone();
		let mut about = words::for_all(cx).to_owned();
		// The engine keeps what each project has, and no screen changes it yet.
		if chrome::is_drawing(cx) {
			about = format!("{about} {}", words::each_can_change(cx));
		}
		page(words::permissions(cx))
			.about(about)
			.child(self.plan(&permissions, cx))
			.child(self.alone(&permissions, cx))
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
