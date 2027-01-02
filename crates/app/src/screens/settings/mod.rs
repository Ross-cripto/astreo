//! What the person chooses for the whole app: a dialog with a page for each thing.
//!
//! A page is a file here with a view of its own, made in [`open`]. While it is not built its `BUILT`
//! is false and the menu does not have it.

mod computer;
mod devices;
mod general;
mod harness;
mod keys;
mod limits;
mod look;
mod memory;
mod notices;
mod permissions;
mod secrets;
#[cfg(test)]
mod tests;
mod usage;

pub use general::model_name;

use std::{cell::Cell, rc::Rc};

use astreo_engine::{Agent, Command, Settings};
use astreo_ui::{
	ActiveTheme, Field, FieldEvent, IconName, TextExt, field_area, icon, icon_button, seek,
	take_sought,
};
use gpui::{
	AnyElement, AnyView, App, Context, Entity, FocusHandle, Focusable, KeyDownEvent, Keystroke,
	Modifiers, Render, Role, ScrollHandle, SharedString, Subscription, Window, canvas, div,
	prelude::*, px,
};
use smallvec::SmallVec;

use crate::{
	AppState, Changed,
	backgrounds::{reveal, walk},
	chrome,
	look::agent_name,
	state::SettingsPage,
	text::settings as words,
};

const WIDTH: f32 = 1040.;
const HEIGHT: f32 = 768.;
/// What is left around the dialog in a window smaller than it.
const MARGIN: f32 = 24.;

pub struct SettingsView {
	state: Entity<AppState>,
	page: SettingsPage,
	view: AnyView,
	scroll: ScrollHandle,
	find: Entity<Field>,
	/// Which of what was found opens with enter.
	found: usize,
	focus: FocusHandle,
	/// The keyboard moved to something that may be out of sight.
	moved: Rc<Cell<bool>>,
	_subscriptions: [Subscription; 2],
}

/// A line of the menu: a page, or a setting of one when the person looks for it.
struct Entry {
	page: SettingsPage,
	icon: IconName,
	name: SharedString,
	is_setting: bool,
}

impl SettingsView {
	pub fn new(
		page: SettingsPage,
		state: Entity<AppState>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let find = cx.new(|cx| {
			Field::new(window, cx)
				.placeholder(words::find(cx))
				.role(Role::SearchInput)
		});
		let subscriptions = [
			cx.subscribe(&state, |this, _, event, cx| {
				if matches!(event, Changed::Computer | Changed::Settings) {
					// In the language there is now.
					let find = words::find(cx);
					this.find
						.update(cx, |field, cx| field.set_placeholder(find, cx));
					cx.notify();
				}
			}),
			cx.subscribe_in(&find, window, |this, _, event, window, cx| match event {
				FieldEvent::Changed => {
					this.found = 0;
					cx.notify();
				}
				FieldEvent::Sent => this.open_found(window, cx),
				_ => {}
			}),
		];
		Self {
			view: open(page, &state, window, cx),
			page,
			state,
			scroll: ScrollHandle::new(),
			find,
			found: 0,
			focus: cx.focus_handle(),
			moved: Rc::default(),
			_subscriptions: subscriptions,
		}
	}

	pub fn show(&mut self, page: SettingsPage, window: &mut Window, cx: &mut Context<Self>) {
		if self.page == page {
			return;
		}
		self.page = page;
		self.view = open(page, &self.state, window, cx);
		self.scroll = ScrollHandle::new();
		cx.notify();
	}

	fn go(&self, entry: &Entry, cx: &mut Context<Self>) {
		let page = entry.page;
		if entry.is_setting {
			seek(entry.name.clone(), cx);
		}
		self.state.update(cx, |state, cx| {
			state.leave_project_permissions(cx);
			state.show_layer(Some(crate::Layer::Settings(page)), cx);
		});
	}

	fn open_found(&mut self, _: &mut Window, cx: &mut Context<Self>) {
		let query = self.find.read(cx).text().to_string();
		if let Some(entry) = self.entries(&query, cx).get(self.found) {
			self.go(entry, cx);
		}
	}

	fn move_found(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
		let query = self.find.read(cx).text().to_string();
		let count = self.entries(&query, cx).len();
		if query.trim().is_empty() || count == 0 {
			return;
		}
		self.found = match event.keystroke.key.as_str() {
			"down" => (self.found + 1) % count,
			"up" => (self.found + count - 1) % count,
			_ => return,
		};
		cx.stop_propagation();
		cx.notify();
	}

	/// Tab goes around what the dialog has, and never out of it.
	fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
		let Keystroke { key, modifiers, .. } = &event.keystroke;
		if key == "tab" && (!modifiers.modified() || *modifiers == Modifiers::shift()) {
			walk(&self.focus, event, window, cx);
			self.moved.set(true);
			cx.notify();
		}
	}

	/// Goes after the page, when it is known where everything in it is.
	fn reveal_moved(&self) -> impl IntoElement + use<> {
		let (moved, scroll) = (self.moved.clone(), self.scroll.clone());
		canvas(
			move |_, window, cx| {
				if let Some(sought) = take_sought(cx) {
					reveal(sought, &scroll, window);
				}
				let moved = moved.take();
				let Some(focused) = window.focused_bounds().filter(|_| moved) else {
					return;
				};
				// The menu is beside what scrolls.
				if focused.left() >= scroll.bounds().left() {
					reveal(focused, &scroll, window);
				}
			},
			|_, (), _, _| {},
		)
		.absolute()
		.size_0()
	}

	/// Every page, or what has the words of the query.
	fn entries(&self, query: &str, cx: &App) -> Vec<Entry> {
		let query = plain(query.trim());
		let pages = groups(&self.state, cx)
			.into_iter()
			.flat_map(|group| group.1);
		if query.is_empty() {
			return pages.collect();
		}
		let (mut named, mut inside) = (Vec::new(), Vec::new());
		for entry in pages {
			let (page, icon) = (entry.page, entry.icon);
			let settings = settings_of(page, &self.state, cx);
			inside.extend(
				settings
					.into_iter()
					.filter(|name| plain(name).contains(&query))
					.map(|name| Entry {
						page,
						icon,
						name,
						is_setting: true,
					}),
			);
			if plain(&entry.name).contains(&query) {
				named.push(entry);
			}
		}
		named.append(&mut inside);
		named
	}

	fn menu(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
		let theme = cx.theme();
		let query = self.find.read(cx).text().to_string();
		let looking = !query.trim().is_empty();
		let rows: Vec<AnyElement> = if looking {
			let found = self.entries(&query, cx);
			if found.is_empty() {
				let none = div()
					.px(px(9.))
					.py(px(6.))
					.text_color(theme.text_3)
					.child(words::none_found(cx));
				vec![none.into_any_element()]
			} else {
				let rows = found.into_iter().enumerate();
				rows.map(|(ix, entry)| self.entry(ix, entry, ix == self.found, cx))
					.collect()
			}
		} else {
			let mut rows = Vec::new();
			for (title, entries) in groups(&self.state, cx) {
				if let Some(title) = title.filter(|_| !entries.is_empty()) {
					let title = div()
						.flex_none()
						.px(px(8.))
						.pt(px(12.))
						.pb(px(4.))
						.small()
						.weight(500.)
						.text_color(theme.text_3)
						.child(title);
					rows.push(title.into_any_element());
				}
				for entry in entries {
					let here = entry.page == self.page;
					rows.push(self.entry(rows.len(), entry, here, cx));
				}
			}
			rows
		};
		div()
			.id("menu")
			.role(Role::Navigation)
			.aria_label(words::settings(cx))
			.flex_none()
			.w(px(220.))
			.h_full()
			.px(px(12.))
			.py(px(14.))
			.flex()
			.flex_col()
			.gap(px(1.))
			.border_r_1()
			.border_color(theme.line_1)
			.overflow_y_scroll()
			.capture_key_down(cx.listener(Self::move_found))
			.child(
				field_area(&self.find, cx)
					.flex_none()
					.flex()
					.items_center()
					.gap(px(8.))
					.h(px(28.))
					.mb(px(6.))
					.px(px(9.))
					.rounded(px(7.))
					.bg(theme.fill_1)
					.shadow(astreo_ui::edge(theme.line_1))
					.child(icon(IconName::Search).size(13.).color(theme.text_3))
					.child(div().flex_1().min_w_0().child(self.find.clone())),
			)
			.children(rows)
	}

	fn entry(&self, ix: usize, entry: Entry, lit: bool, cx: &mut Context<Self>) -> AnyElement {
		let theme = cx.theme();
		div()
			.id(("entry", ix))
			.role(Role::Link)
			.aria_label(entry.name.clone())
			.tab_index(0)
			.flex_none()
			.flex()
			.items_center()
			.gap(px(11.))
			.h(px(28.))
			.pl(px(9.))
			.pr(px(8.))
			.rounded(px(7.))
			.map(|row| {
				if lit {
					row.bg(theme.fill_3).text_color(theme.text_1)
				} else {
					row.text_color(theme.text_2)
						.hover(|style| style.bg(theme.fill_1).text_color(theme.text_1))
				}
			})
			.focus_visible(|style| style.shadow(astreo_ui::edge(theme.accent)))
			.child(icon(entry.icon).size(14.).color(theme.text_3))
			.child(
				div()
					.flex_1()
					.min_w_0()
					.truncate()
					.child(entry.name.clone()),
			)
			.on_click(cx.listener(move |this, _, _, cx| this.go(&entry, cx)))
			.into_any_element()
	}
}

/// The pages of the menu in their groups, each with its name if it has one.
fn groups(state: &Entity<AppState>, cx: &App) -> Vec<(Option<SharedString>, Vec<Entry>)> {
	use SettingsPage::*;
	let drawing = chrome::is_drawing(cx);
	let computer = &state.read(cx).computer;
	let entry = |page, icon, name: &'static str, built: bool| {
		(built || drawing).then(|| Entry {
			page,
			icon,
			name: name.into(),
			is_setting: false,
		})
	};
	let names: Vec<_> = computer
		.programs
		.iter()
		.map(|program| program.agent)
		.filter(|agent| *agent != Agent::Cursor)
		.map(agent_name)
		.collect();
	let agents = match names[..] {
		[] => words::agents_group(cx).into(),
		[one] => one.to_owned(),
		[one, other, ..] => words::two(one, other, cx),
	};
	let has_devices = !computer.devices.is_empty();
	let machines = if has_devices {
		words::computer_and_devices(cx)
	} else {
		words::computer_group(cx)
	};
	let group = |title: Option<SharedString>, entries: Vec<Option<Entry>>| {
		(title, entries.into_iter().flatten().collect())
	};
	vec![
		group(
			None,
			vec![
				entry(General, IconName::Settings, words::general(cx), true),
				entry(Look, IconName::Half, words::look(cx), true),
				entry(Notices, IconName::Bell, words::notices(cx), true),
				entry(Keys, IconName::Slash, words::keys(cx), true),
			],
		),
		group(
			Some(agents.into()),
			vec![
				entry(Usage, IconName::Bars, words::usage(cx), usage::BUILT),
				entry(
					Harness,
					IconName::Harness,
					words::harness(cx),
					harness::BUILT,
				),
				entry(
					Permissions,
					IconName::Tasks,
					words::permissions(cx),
					permissions::BUILT,
				),
				entry(Limits, IconName::Shield, words::limits(cx), limits::BUILT),
				entry(Memory, IconName::Note, words::memory(cx), memory::BUILT),
			],
		),
		group(
			Some(machines.into()),
			vec![
				entry(Secrets, IconName::Key, words::secrets(cx), secrets::BUILT),
				entry(Computer, IconName::Terminal, words::computer(cx), true),
				entry(Devices, IconName::Devices, words::devices(cx), has_devices),
			],
		),
	]
}

/// A page of the menu, for whoever looks for it from outside.
pub struct Listed {
	pub page: SettingsPage,
	pub icon: IconName,
	pub name: SharedString,
	/// The names of what can be changed in it.
	pub settings: Vec<SharedString>,
}

/// The pages there are now.
pub fn listed(state: &Entity<AppState>, cx: &App) -> Vec<Listed> {
	let entries = groups(state, cx).into_iter().flat_map(|group| group.1);
	entries
		.map(|entry| (entry.page, entry.icon, entry.name))
		.map(|(page, icon, name)| Listed {
			page,
			icon,
			name,
			settings: settings_of(page, state, cx),
		})
		.collect()
}

/// The names of what can be changed in a page, to find it.
fn settings_of(page: SettingsPage, state: &Entity<AppState>, cx: &App) -> Vec<SharedString> {
	match page {
		SettingsPage::General => general::settings(state, cx),
		SettingsPage::Look => look::settings(cx),
		SettingsPage::Notices => notices::settings(state, cx),
		SettingsPage::Keys => keys::settings(cx),
		SettingsPage::Secrets => secrets::settings(state, cx),
		SettingsPage::Memory => memory::settings(cx),
		SettingsPage::Computer => computer::settings(state, cx),
		SettingsPage::Permissions => permissions::settings(cx),
		SettingsPage::Limits => limits::settings(state, cx),
		_ => Vec::new(),
	}
}

fn open(
	page: SettingsPage,
	state: &Entity<AppState>,
	window: &mut Window,
	cx: &mut App,
) -> AnyView {
	let state = state.clone();
	match page {
		SettingsPage::General => cx.new(|cx| general::GeneralPage::new(state, cx)).into(),
		SettingsPage::Look => cx.new(|cx| look::LookPage::new(state, window, cx)).into(),
		SettingsPage::Notices => cx
			.new(|cx| notices::NoticesPage::new(state, window, cx))
			.into(),
		SettingsPage::Keys => cx.new(|cx| keys::KeysPage::new(state, cx)).into(),
		SettingsPage::Usage => cx.new(|cx| usage::UsagePage::new(state, cx)).into(),
		SettingsPage::Harness => cx
			.new(|cx| harness::HarnessPage::new(state, window, cx))
			.into(),
		SettingsPage::Permissions => cx
			.new(|cx| permissions::PermissionsPage::new(state, window, cx))
			.into(),
		SettingsPage::Limits => cx.new(|cx| limits::LimitsPage::new(state, cx)).into(),
		SettingsPage::Memory => cx
			.new(|cx| memory::MemoryPage::new(state, window, cx))
			.into(),
		SettingsPage::Secrets => cx
			.new(|cx| secrets::SecretsPage::new(state, window, cx))
			.into(),
		SettingsPage::Computer => cx.new(|cx| computer::ComputerPage::new(state, cx)).into(),
		SettingsPage::Devices => cx.new(|cx| devices::DevicesPage::new(state, cx)).into(),
	}
}

/// Without capitals or accents, to find «límite» with «limite».
fn plain(text: &str) -> String {
	text.chars()
		.flat_map(char::to_lowercase)
		.map(|letter| match letter {
			'á' | 'à' => 'a',
			'é' | 'è' => 'e',
			'í' => 'i',
			'ó' | 'ò' => 'o',
			'ú' | 'ü' => 'u',
			'ñ' => 'n',
			other => other,
		})
		.collect()
}

impl Focusable for SettingsView {
	fn focus_handle(&self, _: &App) -> FocusHandle {
		self.focus.clone()
	}
}

impl Render for SettingsView {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme();
		let room = window.viewport_size();
		let fit = |most: f32, room: gpui::Pixels| px(most).min(room - px(MARGIN * 2.));
		let state = self.state.clone();
		div()
			.id("settings")
			.role(Role::Dialog)
			.aria_label(words::settings(cx))
			.track_focus(&self.focus)
			.on_key_down(cx.listener(Self::key_down))
			.relative()
			.flex()
			.w(fit(WIDTH, room.width))
			.h(fit(HEIGHT, room.height))
			.rounded(px(16.))
			.bg(theme.pane)
			.shadow(theme.shadow.to_vec())
			.overflow_hidden()
			.child(self.menu(cx))
			.child(
				div()
					.relative()
					.flex_1()
					.min_w_0()
					.h_full()
					.child(
						div()
							.id(("page", self.page as usize))
							.size_full()
							.overflow_y_scroll()
							.track_scroll(&self.scroll)
							.px(px(44.))
							.pt(px(28.))
							.child(self.view.clone()),
					)
					.child(self.reveal_moved())
					.child(
						div().absolute().top(px(10.)).right(px(10.)).child(
							icon_button("close-settings", IconName::Close, words::close(cx))
								.hint(astreo_ui::HintSide::Below, astreo_ui::HintAlign::Right)
								.on_click(move |_, _, cx| {
									state.update(cx, |state, cx| state.show_layer(None, cx));
								}),
						),
					),
			)
	}
}

/// What every page is: its name, what can be done with all of it, and its groups under it.
#[derive(IntoElement)]
struct Page {
	title: SharedString,
	about: Option<SharedString>,
	mark: Option<AnyElement>,
	actions: SmallVec<[AnyElement; 2]>,
	gap: f32,
	fills: bool,
	children: SmallVec<[AnyElement; 4]>,
	end: Option<AnyElement>,
}

fn page(title: impl Into<SharedString>) -> Page {
	Page {
		title: title.into(),
		about: None,
		mark: None,
		actions: SmallVec::new(),
		gap: 24.,
		fills: false,
		children: SmallVec::new(),
		end: None,
	}
}

impl Page {
	/// A line under the name.
	fn about(mut self, about: impl Into<SharedString>) -> Self {
		self.about = Some(about.into());
		self
	}

	/// What stays at the bottom of the dialog, or after all the rest when it does not fit.
	fn end(mut self, end: impl IntoElement) -> Self {
		self.end = Some(end.into_any_element());
		self
	}

	/// Something small after the name.
	fn mark(mut self, mark: impl IntoElement) -> Self {
		self.mark = Some(mark.into_any_element());
		self
	}

	fn action(mut self, action: impl IntoElement) -> Self {
		self.actions.push(action.into_any_element());
		self
	}

	/// The room between its groups. Without it, 24.
	fn gap(mut self, gap: f32) -> Self {
		self.gap = gap;
		self
	}

	/// It is as tall as the dialog, for a page with something that scrolls inside.
	fn fills(mut self) -> Self {
		self.fills = true;
		self
	}
}

impl ParentElement for Page {
	fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
		self.children.extend(elements);
	}
}

impl RenderOnce for Page {
	fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
		let about = self.about.map(|about| {
			div()
				.mt(px(4.))
				.type_size(13., 19.)
				.text_color(cx.theme().text_2)
				.child(about)
		});
		div()
			.flex()
			.flex_col()
			.when(self.end.is_some(), |page| page.min_h_full())
			.when(self.fills, |page| page.h_full())
			.child(
				div()
					.flex_none()
					.flex()
					.items_center()
					.gap(px(10.))
					.min_h(px(28.))
					.mb(px(18.))
					.child(
						div()
							.child(div().type_size(20., 26.).weight(600.).child(self.title))
							.children(about),
					)
					.children(self.mark)
					.child(
						div()
							.ml_auto()
							.flex()
							.items_center()
							.gap(px(8.))
							.children(self.actions),
					),
			)
			.child(
				div()
					.flex_none()
					.flex()
					.flex_col()
					.gap(px(self.gap))
					.when(self.fills, |groups| groups.flex_1().min_h_0())
					// So the last group does not end against the edge when the page scrolls.
					.pb(px(28.))
					.children(self.children),
			)
			.children(
				self.end
					.map(|end| div().flex_none().mt_auto().pb(px(28.)).child(end)),
			)
	}
}

/// Draws the page again when what it shows may have changed.
fn follow<V: 'static>(state: &Entity<AppState>, cx: &mut Context<V>) -> Subscription {
	cx.subscribe(state, |_, _, event, cx| {
		if matches!(
			event,
			Changed::Settings | Changed::Computer | Changed::World | Changed::Time
		) {
			cx.notify();
		}
	})
}

/// What a control does with what was chosen in it.
fn changes<T: 'static>(
	state: &Entity<AppState>,
	set: impl Fn(&mut Settings, T) + 'static,
) -> impl Fn(T, &mut Window, &mut App) + 'static {
	let state = state.clone();
	move |value, _, cx| {
		state
			.read(cx)
			.change_settings(|settings| set(settings, value));
	}
}

/// Asks the engine for something.
fn sends(
	state: &Entity<AppState>,
	command: impl Fn() -> Command + 'static,
) -> impl Fn(&mut Window, &mut App) + 'static {
	let state = state.clone();
	move |_, cx| state.read(cx).send(command())
}
