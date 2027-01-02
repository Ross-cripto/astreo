//! The keys of each action, and how to change them.

use astreo_ui::{
	ActiveTheme, HintAlign, HintSide, IconName, TextExt, form_box, icon_button, keycap, section,
	spot,
};
use gpui::{
	App, Context, Entity, Keystroke, Render, Role, SharedString, Stateful, Subscription, Window,
	div, prelude::*, px,
};

use super::{changes, follow, page};
use crate::{
	AppState, chrome,
	keys::{self, Refusal},
	text::settings as words,
};

type Word = fn(&App) -> &'static str;

/// An action with a name for the person. It is in the page once something binds it: the keys here
/// are only for comparing the page with its drawing before that.
struct Line {
	action: &'static str,
	name: Word,
	drawn: Option<&'static str>,
}

const fn line(action: &'static str, name: Word, drawn: &'static str) -> Line {
	Line {
		action,
		name,
		drawn: Some(drawn),
	}
}

struct Group {
	title: Word,
	lines: &'static [Line],
}

const LEFT: &[Group] = &[
	Group {
		title: words::everywhere,
		lines: &[
			line("astreo::NewTask", words::new_task, "secondary-n"),
			line("astreo::Search", words::search, "secondary-k"),
			line("astreo::ToggleSidebar", words::hide_sidebar, "secondary-b"),
			line("astreo::OpenSettings", words::settings, "secondary-,"),
			Line {
				action: "astreo::ChooseBackground",
				name: words::background,
				drawn: None,
			},
		],
	},
	Group {
		title: words::writing,
		lines: &[
			line("field::Send", words::send, "enter"),
			line("field::Newline", words::new_line, "shift-enter"),
			line("astreo::Bring", words::bring, "@"),
			line("astreo::StopAgent", words::stop_agent, "escape"),
		],
	},
];

const RIGHT: &[Group] = &[
	Group {
		title: words::the_panel,
		lines: &[
			Line {
				action: "astreo::TogglePanel",
				name: words::hide_panel,
				drawn: None,
			},
			line("astreo::ShowChanges", words::changes, "secondary-1"),
			line("astreo::ShowAudit", words::audit, "secondary-2"),
			line("astreo::ShowFiles", words::code, "secondary-3"),
			line("astreo::ShowPreview", words::preview, "secondary-4"),
			line("astreo::ShowTerminal", words::terminal, "secondary-t"),
		],
	},
	Group {
		title: words::reading,
		lines: &[
			line("astreo::NextFile", words::next_file, "j"),
			line("astreo::PreviousFile", words::previous_file, "k"),
			line("astreo::MarkRead", words::read, "v"),
			line("astreo::FindInChanges", words::search, "secondary-f"),
			line(
				"astreo::SendComments",
				words::send_comments,
				"secondary-enter",
			),
		],
	},
];

impl Line {
	fn keys(&self, cx: &App) -> Option<Keystroke> {
		if chrome::is_drawing(cx) {
			keys::read(self.drawn?, cx)
		} else {
			keys::of(self.action, cx)
		}
	}
}

pub(super) struct KeysPage {
	state: Entity<AppState>,
	recording: Option<Recording>,
	_subscription: Subscription,
}

/// An action that waits for its new keys.
struct Recording {
	action: &'static str,
	/// What was wrong with the last ones.
	refusal: Option<Refusal>,
	_keys: Subscription,
}

impl KeysPage {
	pub(super) fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
		Self {
			_subscription: follow(&state, cx),
			state,
			recording: None,
		}
	}

	fn record(&mut self, action: &'static str, cx: &mut Context<Self>) {
		let this = cx.weak_entity();
		// Before anyone else, so the keys of another action don't do what they do.
		let keys = cx.intercept_keystrokes(move |event, _, cx| {
			let taken = this.update(cx, |this, cx| this.press(&event.keystroke, cx));
			if taken.unwrap_or(false) {
				cx.stop_propagation();
			}
		});
		self.recording = Some(Recording {
			action,
			refusal: None,
			_keys: keys,
		});
		cx.notify();
	}

	fn stop_recording(&mut self, cx: &mut Context<Self>) {
		self.recording = None;
		cx.notify();
	}

	/// Returns whether the keys were for this.
	fn press(&mut self, pressed: &Keystroke, cx: &mut Context<Self>) -> bool {
		let Some(recording) = &mut self.recording else {
			return false;
		};
		cx.notify();
		let held = pressed.modifiers;
		let alone = !(held.platform || held.control || held.alt);
		match pressed.key.as_str() {
			"escape" if alone => {
				self.recording = None;
				return true;
			}
			// They move the keyboard to the next thing.
			"tab" if alone => {
				self.recording = None;
				return false;
			}
			_ => {}
		}
		let action = recording.action;
		match keys::choose(action, pressed, cx) {
			Ok(keys) => {
				self.recording = None;
				self.state.read(cx).change_settings(|settings| {
					match keys {
						Some(keys) => settings.keys.insert(action.into(), keys),
						None => settings.keys.remove(action),
					};
				});
			}
			Err(refusal) => recording.refusal = Some(refusal),
		}
		true
	}

	fn column(&self, groups: &'static [Group], cx: &mut Context<Self>) -> impl IntoElement + use<> {
		let sections: Vec<_> = groups
			.iter()
			.filter_map(|group| {
				let rows: Vec<_> = group
					.lines
					.iter()
					.filter_map(|line| Some(self.line(line, &line.keys(cx)?, cx)))
					.collect();
				let title = (group.title)(cx);
				(!rows.is_empty()).then(|| section(title).child(form_box().rows(rows)))
			})
			.collect();
		div()
			.flex_1()
			.min_w_0()
			.flex()
			.flex_col()
			.gap(px(24.))
			.children(sections)
	}

	fn line(
		&self,
		line: &'static Line,
		keys: &Keystroke,
		cx: &mut Context<Self>,
	) -> Stateful<gpui::Div> {
		let theme = cx.theme();
		let (action, name) = (line.action, (line.name)(cx));
		let recording = self
			.recording
			.as_ref()
			.filter(|recording| recording.action == action);
		let right = match recording {
			Some(recording) => {
				let (text, color) = match recording.refusal {
					None => (words::press_keys(cx).into(), theme.text_3),
					Some(refusal) => (refused(refusal, cx), theme.bad_ink),
				};
				div()
					.small()
					.flex()
					.items_center()
					.pr(px(5.))
					.text_color(color)
					.child(text)
			}
			None => div()
				.flex()
				.gap(px(4.))
				.children(keys::caps(keys).into_iter().map(|key| keycap(key, cx))),
		};
		div()
			.id(action)
			.role(Role::Button)
			.aria_label(words::change_keys(name, &keys::joined(keys), cx))
			.tab_index(0)
			.relative()
			.flex()
			.items_center()
			.gap(px(12.))
			.pl(px(14.))
			.pr(px(9.))
			.py(px(8.))
			.child(spot(name))
			.map(|row| {
				if recording.is_some() {
					row.bg(theme.accent_soft)
						.on_mouse_down_out(cx.listener(|this, _, _, cx| this.stop_recording(cx)))
				} else {
					row.hover(|style| style.bg(theme.fill_1))
						.focus_visible(|style| style.bg(theme.fill_2))
				}
			})
			.child(div().flex_1().min_w_0().truncate().child(name))
			.child(right.flex_none().h(px(22.)))
			.on_click(cx.listener(move |this, _, _, cx| {
				if this.recording.is_some() {
					this.stop_recording(cx);
				} else {
					this.record(action, cx);
				}
			}))
	}
}

fn refused(refusal: Refusal, cx: &App) -> SharedString {
	match refusal {
		Refusal::Writes => words::add_key(keys::held(), cx).into(),
		Refusal::Taken(other) => {
			let mut lines = LEFT.iter().chain(RIGHT).flat_map(|group| group.lines);
			match lines.find(|line| line.action == other) {
				Some(line) => words::keys_of((line.name)(cx), cx).into(),
				None => words::keys_taken(cx).into(),
			}
		}
	}
}

pub(super) fn settings(cx: &App) -> Vec<SharedString> {
	LEFT.iter()
		.chain(RIGHT)
		.flat_map(|group| group.lines)
		.filter(|line| line.keys(cx).is_some())
		.map(|line| (line.name)(cx).into())
		.collect()
}

impl Render for KeysPage {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let changed = !self.state.read(cx).settings.keys.is_empty() || chrome::is_drawing(cx);
		let undo = changes(&self.state, |settings, ()| settings.keys.clear());
		let undo = icon_button("as-they-came", IconName::Restore, words::as_they_came(cx))
			.radius(6.)
			.hint(HintSide::Below, HintAlign::Right)
			.on_click(move |_, window, cx| undo((), window, cx));
		page(words::keys(cx))
			.when(changed, |page| page.action(div().mr(px(4.)).child(undo)))
			.child(
				div()
					.flex()
					.items_start()
					.gap(px(20.))
					.child(self.column(LEFT, cx))
					.child(self.column(RIGHT, cx)),
			)
	}
}
