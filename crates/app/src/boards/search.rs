//! The search, and what opens while writing `@`. Their drawings are only that piece, so each has an
//! engine of its own with what its drawing tells.

use std::{
	sync::Arc,
	time::{Duration, SystemTime},
};

use astreo_engine::{
	Agent, BoardData, ClosedTask, Command, Conversation, Data, Engine, ProjectId, Reach, Task,
	TaskId, TaskState, Written, sample,
};
use astreo_ui::{ActiveTheme, TextExt};
use gpui::{
	AnyView, App, AppContext, Context, Entity, FocusHandle, Focusable, Render, Window, div,
	prelude::*, px,
};

use super::{Board, board, your_turn};
use crate::{
	AppState, Changed,
	actions::{ShowTerminal, TASK},
	bring::mention,
	screens::{search::Search, task::chat::Chat},
};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

pub(super) fn boards() -> Vec<Board> {
	let sized = |name, size, set| Board {
		size,
		..board(name, set)
	};
	vec![
		sized("Buscar", (668., 500.), |workspace, window, cx| {
			let now = workspace.read(cx).state().read(cx).now;
			search("recet", 620., now, window, cx);
		}),
		sized("VacioListas", (1440., 548.), |workspace, window, cx| {
			let now = workspace.read(cx).state().read(cx).now;
			search("facturas", 420., now, window, cx);
			let under = your_turn::section(now, window, cx);
			if let Some(root) = window.root::<Alone>().flatten() {
				root.update(cx, |root, _| root.under = Some(under));
			}
		}),
		sized("LlamarAgente", (760., 960.), |workspace, window, cx| {
			let now = workspace.read(cx).state().read(cx).now;
			let data = said(sample::calling(), now);
			chat(data, "@".into(), now, window, cx);
		}),
		sized("LlamarBuscar", (760., 560.), |workspace, window, cx| {
			let now = workspace.read(cx).state().read(cx).now;
			let (before, writing) = sample::looking_for();
			let mut data = said(before, now);
			// Its drawing counts more changes in that file than the one of the changes.
			for changes in data.changes.values_mut() {
				for file in &mut Arc::make_mut(changes).files {
					if file.path.ends_with("/Foto.tsx") {
						let file = Arc::make_mut(file);
						(file.added, file.removed) = (12, 4);
					}
				}
			}
			// And it has one task about photos.
			data.board.closed.clear();
			chat(data, writing, now, window, cx);
		}),
	]
}

/// What the drawing has, without the window around it.
struct Alone {
	view: Option<AnyView>,
	margin: (f32, f32),
	focus: FocusHandle,
	/// A piece of the window that its drawing shows under.
	under: Option<AnyView>,
}

impl Render for Alone {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme();
		let (sides, ends) = self.margin;
		div()
			.track_focus(&self.focus)
			.key_context(TASK)
			.size_full()
			.px(px(sides))
			.py(px(ends))
			.bg(theme.page)
			.sans()
			.type_size(13., 16.)
			.text_color(theme.text_1)
			.children(self.view.clone())
			.children(self.under.clone().map(|under| {
				div()
					.absolute()
					.left(px(24.))
					.top(px(182.))
					.w(px(420.))
					.h(px(342.))
					.child(under)
			}))
	}
}

/// Starts an engine with that, and makes the view when it has told what there is: in the window
/// nobody opens one before.
fn alone<V: Render>(
	data: Data,
	now: SystemTime,
	margin: (f32, f32),
	window: &mut Window,
	cx: &mut App,
	make: impl FnOnce(Entity<AppState>, &mut Window, &mut App) -> Entity<V> + 'static,
) {
	let state = crate::start(Engine::start(data), cx);
	state.update(cx, |state, cx| state.set_now(now, cx));
	let root = window.replace_root(cx, |window, cx| {
		let focus = cx.focus_handle();
		focus.focus(window, cx);
		Alone {
			view: None,
			margin,
			focus,
			under: None,
		}
	});
	let mut make = Some((state.clone(), make));
	let heard = window.subscribe(&state, cx, move |_, event, window, cx| {
		if matches!(event, Changed::World)
			&& let Some((state, make)) = make.take()
		{
			let view = make(state, window, cx);
			root.update(cx, |root, cx| {
				root.view = Some(view.into());
				cx.notify();
			});
		}
	});
	heard.detach();
}

/// A Saturday, as what closed on Thursday did not close yesterday.
pub(super) fn saturday(now: SystemTime) -> SystemTime {
	let days = std::iter::successors(Some(now), |day| Some(*day - DAY));
	let is_saturday = |day: &SystemTime| {
		let day = jiff::Timestamp::try_from(*day).expect("it is a day of this year");
		let day = day.to_zoned_datetime(jiff::tz::TimeZone::system());
		day.weekday() == jiff::civil::Weekday::Saturday
	};
	let found = days.take(7).find(is_saturday);
	found.expect("a week has one")
}

/// The search with that written, in a page with nothing else.
fn search(text: &str, width: f32, now: SystemTime, window: &mut Window, cx: &mut App) {
	let now = saturday(now);
	let mut data = sample::data(now);
	let closed = |title: &str, days| ClosedTask {
		task: Arc::new(Task {
			id: TaskId(101),
			project: ProjectId(1),
			title: title.into(),
			agent: Agent::Claude,
			state: TaskState::Done,
			changed_at: now - DAY * days,
			branch: None,
		}),
		at: now - DAY * days,
		card: Arc::default(),
	};
	data.board = BoardData {
		closed: vec![closed("Ordenar las recetas por tiempo", 2)],
		..BoardData::default()
	};
	// Its drawing has no tests among the files.
	for files in data.files.values_mut() {
		*files = files
			.iter()
			.filter(|file| !file.path.contains(".test."))
			.cloned()
			.collect();
	}
	// In the window something takes this action, and here there is no window.
	cx.on_action(|_: &ShowTerminal, _| {});
	let text = text.to_owned();
	alone(
		data,
		now,
		(24., 0.),
		window,
		cx,
		move |state, window, cx| {
			state.update(cx, |state, cx| state.start_in(ProjectId(1), cx));
			let view = cx.new(|cx| Search::new(state, window, cx));
			view.update(cx, |search, cx| {
				search.set_place(width, 24., cx);
				let field = search.field().clone();
				field.update(cx, |field, cx| field.set_text(&text, window, cx));
			});
			view
		},
	);
}

fn said(said: Conversation, now: SystemTime) -> Data {
	let mut data = sample::data(now);
	data.conversations.insert(sample::PDF, Arc::new(said));
	data
}

/// The conversation of a task while the person writes in it.
fn chat(data: Data, writing: Written, now: SystemTime, window: &mut Window, cx: &mut App) {
	// The caret only shows in the window that has the keyboard.
	window.activate_window();
	alone(data, now, (6., 6.), window, cx, move |state, window, cx| {
		// The ones called last go first.
		for agent in ["agent:3", "agent:1"] {
			let used = Reach::Used(agent.into());
			state.read(cx).send(Command::Reach(used));
		}
		state.read(cx).send(Command::OpenTask(sample::PDF));
		let view = cx.new(|cx| Chat::new(sample::PDF, state, window, cx));
		let field = view.update(cx, |chat, cx| {
			chat.set_framed(cx);
			chat.field().clone()
		});
		field.focus_handle(cx).focus(window, cx);
		// A name is only looked for in a field that is there to be seen.
		let written = window.spawn(cx, async move |cx| {
			cx.update(|window, cx| {
				let pieces = mention::pieces(&writing, cx);
				field.update(cx, |field, cx| field.set_pieces(pieces, window, cx));
			})
			.ok();
		});
		written.detach();
		view
	});
}
