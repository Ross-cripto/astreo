//! What is pressed on the screen of a task, pressed.

use crate::testing::until;
use std::{sync::Arc, time::SystemTime};

use astreo_engine::{
	Command, Data, Desk, Engine, Entry, NoteId, PullCommand, Reaching, TaskDraft, Update,
	agent::{Mode, Model},
	sample,
};
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point, px, size};

use super::*;
use crate::{
	Screen, Workspace,
	text::{Language, set_language},
};

const ASKED: &str = "src/receta/Receta.tsx";
const NOTED: &str = "src/receta/Pasos.tsx";

/// Opens the task with a question of the sample, in a window.
fn open(
	cx: &mut TestAppContext,
	change: impl FnOnce(&mut Data),
) -> (Entity<AppState>, Entity<TaskScreen>, &mut VisualTestContext) {
	// The engine answers from its own thread.
	cx.executor().allow_parking();
	let mut data = sample::data(SystemTime::now());
	change(&mut data);
	let state = cx.update(|cx| {
		crate::prepare(cx);
		crate::start(Engine::start(data), cx)
	});
	let (workspace, cx) =
		cx.add_window_view(|window, cx| Workspace::new(state.clone(), window, cx));
	cx.simulate_resize(size(px(1440.), px(900.)));
	until(cx, "the task", |cx| {
		state.read_with(cx, |state, _| !state.world.projects.is_empty())
	});
	let here = Screen::Task(sample::PDF);
	cx.update(|_, cx| left::open_first(sample::PDF, cx));
	state.update(cx, |state, cx| state.open(here, cx));
	cx.run_until_parked();
	let screen: Entity<TaskScreen> =
		workspace.read_with(cx, |workspace, _| workspace.screen(here).unwrap());
	until(cx, "its terminal", |cx| {
		state.read_with(cx, |state, _| {
			!state.changes(sample::PDF).files.is_empty()
				&& !state.conversation(sample::PDF).entries.is_empty()
		})
	});
	state.read_with(cx, |state, _| state.catch_up());
	cx.run_until_parked();
	(state, screen, cx)
}

fn press(id: &'static str, cx: &mut VisualTestContext) {
	until(cx, "what is pressed", |cx| cx.debug_bounds(id).is_some());
	let bounds = cx.debug_bounds(id).expect("it is drawn");
	cx.simulate_mouse_move(bounds.center(), None, Modifiers::none());
	cx.simulate_click(bounds.center(), Modifiers::none());
	cx.run_until_parked();
}

#[gpui::test]
fn the_model_and_how_much_it_asks_are_chosen_under_the_conversation(cx: &mut TestAppContext) {
	let (state, _, cx) = open(cx, |_| {});
	let model = |id: &str| Model {
		id: id.into(),
		name: id.into(),
		description: String::new(),
	};
	let desk = Desk {
		model: Some("sonnet".into()),
		models: [model("sonnet"), model("opus")].into(),
		..Desk::default()
	};
	state.update(cx, |state, cx| {
		state.apply(Update::Desk(sample::PDF, Arc::new(desk)), cx);
	});
	press("task-model", cx);
	cx.simulate_keystrokes("home down enter");
	until(cx, "the file drawn", |cx| {
		state.read_with(cx, |state, _| {
			state.desk(sample::PDF).model.as_deref() == Some("opus")
		})
	});
	press("task-model", cx);
	cx.simulate_keystrokes("end enter");
	until(cx, "what it opens", |cx| {
		state.read_with(cx, |state, _| state.desk(sample::PDF).mode == Mode::Plan)
	});
}

#[gpui::test]
fn the_arrow_of_a_question_goes_to_its_line_in_the_changes(cx: &mut TestAppContext) {
	let (state, screen, cx) = open(cx, |_| {});
	let panel = screen.read_with(cx, |screen, _| screen.panel().clone());
	let changes = panel.read_with(cx, |panel, _| panel.changes().clone());
	// Somewhere else, so that it has to come.
	cx.update(|window, cx| {
		changes.update(cx, |changes, cx| {
			changes.show("pruebas/Receta.test.tsx", cx)
		});
		panel.update(cx, |panel, cx| panel.show(PanelView::Audit, window, cx));
	});
	cx.run_until_parked();
	press("open-about", cx);
	assert_eq!(
		panel.read_with(cx, |panel, _| panel.in_sight().0),
		PanelView::Changes
	);
	let asked = state.read_with(cx, |state, _| {
		let files = &state.changes(sample::PDF).files;
		files.iter().position(|file| file.path == ASKED).unwrap()
	});
	let (file, numbers) = changes.read_with(cx, |changes, _| changes.on_top());
	assert_eq!(file, asked);
	assert!(numbers.contains(&40), "{numbers:?}");
}

#[gpui::test]
fn a_yes_to_a_host_is_the_one_that_the_engine_waits_for(cx: &mut TestAppContext) {
	let (state, _, cx) = open(cx, |data| {
		let conversation = data.conversations.get_mut(&sample::PDF).unwrap();
		for entry in &mut Arc::make_mut(conversation).entries {
			if let Entry::Question(question) = Arc::make_mut(entry) {
				question.options = [Reaching::YES, Reaching::NO].map(str::to_owned).into();
				question.reaching = Some(Reaching {
					host: "docs.example.com".into(),
					why: "To read how it pays".into(),
				});
			}
		}
	});
	cx.update(|_, cx| set_language(Language::Spanish, cx));
	state.update(cx, |_, cx| cx.notify());
	until(cx, "the answers", |cx| cx.debug_bounds("answers").is_some());
	let answers = cx.debug_bounds("answers").expect("they are drawn");
	let first = answers.origin + point(px(8.), px(8.));
	state.read_with(cx, |state, _| state.sent.borrow_mut().clear());
	cx.simulate_mouse_move(first, None, Modifiers::none());
	cx.simulate_click(first, Modifiers::none());
	let sent = state.read_with(cx, |state, _| state.sent.borrow().clone());
	assert!(
		sent.iter()
			.any(|it| matches!(it, Command::Answer { text, .. } if text == Reaching::YES)),
		"{sent:?}"
	);
}

#[gpui::test]
fn the_arrow_goes_to_the_file_when_it_did_not_change(cx: &mut TestAppContext) {
	// The one file the sample can read whole.
	let path = sample::OPEN[0];
	let (_, screen, cx) = open(cx, |data| {
		let changes = data.changes.get_mut(&sample::PDF).unwrap();
		Arc::make_mut(changes)
			.files
			.retain(|file| file.path != path);
		let conversation = data.conversations.get_mut(&sample::PDF).unwrap();
		for entry in &mut Arc::make_mut(conversation).entries {
			if let Entry::Question(question) = Arc::make_mut(entry)
				&& let Some(about) = &mut question.about
			{
				(about.path, about.number) = (path.into(), 30);
			}
		}
	});
	// Short, so the line is not in sight by itself.
	cx.simulate_resize(size(px(1440.), px(500.)));
	cx.run_until_parked();
	press("open-about", cx);
	let panel = screen.read_with(cx, |screen, _| screen.panel().clone());
	let (view, files) = panel.read_with(cx, |panel, _| panel.in_sight());
	assert_eq!(view, PanelView::Files);
	let file = files
		.unwrap()
		.read_with(cx, |files, _| files.file().unwrap());
	assert_eq!(file.read_with(cx, |file, _| file.path().to_owned()), path);
	until(cx, "the lines of the file", |cx| {
		file.read_with(cx, |file, _| file.has_lines())
	});
	let code = file.read_with(cx, |file, _| file.code().clone());
	until(cx, "the diff", |cx| {
		code.read_with(cx, |code, _| code.scroll_offset() > 0.)
	});
}

#[gpui::test]
fn what_is_written_back_goes_with_what_was_said(cx: &mut TestAppContext) {
	let (state, screen, cx) = open(cx, |data| {
		let files = &data.changes[&sample::PDF].files;
		let file = files.iter().find(|file| file.path == NOTED).unwrap();
		let mut note = sample::note(file).unwrap();
		(note.id, note.sent) = (NoteId(1), true);
		note.answer = Some("Cortan por altura".into());
		let review = data.reviews.entry(sample::PDF).or_default();
		review.notes = vec![Arc::new(note)];
	});
	let panel = screen.read_with(cx, |screen, _| screen.panel().clone());
	let changes = panel.read_with(cx, |panel, _| panel.changes().clone());
	let line = state.read_with(cx, |state, _| state.review(sample::PDF).notes[0].span().1);
	changes.update(cx, |changes, cx| changes.show_line(NOTED, line, cx));
	press("reply-note", cx);
	cx.simulate_input("¿Y en la segunda hoja?");
	cx.simulate_keystrokes("enter");
	until(cx, "the change shown", |cx| {
		state.read_with(cx, |state, _| state.review(sample::PDF).notes.len() == 2)
	});
	let notes = state.read_with(cx, |state, _| state.review(sample::PDF).notes.clone());
	assert_eq!(notes[1].text, "¿Y en la segunda hoja?");
	assert!(!notes[1].sent);
	assert_eq!(notes[1].earlier[0].said, notes[0].text);
	assert_eq!(notes[1].earlier[0].answered, "Cortan por altura");
}

#[gpui::test]
fn a_sheet_of_a_result_opens_its_file(cx: &mut TestAppContext) {
	let (_, screen, cx) = open(cx, |data| {
		let conversation = data.conversations.get_mut(&sample::PDF).unwrap();
		for entry in &mut Arc::make_mut(conversation).entries {
			if let Entry::Result { paths, .. } = Arc::make_mut(entry) {
				*paths = vec!["public/cocido.png".into()];
			}
		}
	});
	press("open-result-0", cx);
	let panel = screen.read_with(cx, |screen, _| screen.panel().clone());
	let (view, files) = panel.read_with(cx, |panel, _| panel.in_sight());
	assert_eq!(view, PanelView::Files);
	let file = files
		.unwrap()
		.read_with(cx, |files, _| files.file().unwrap());
	let path = file.read_with(cx, |file, _| file.path().to_owned());
	assert_eq!(path, "public/cocido.png");
}

#[gpui::test]
fn a_note_that_was_being_written_stays_when_another_is_changed(cx: &mut TestAppContext) {
	let (state, screen, cx) = open(cx, |data| {
		let files = &data.changes[&sample::PDF].files;
		let file = files.iter().find(|file| file.path == NOTED).unwrap();
		let mut note = sample::note(file).unwrap();
		note.id = NoteId(1);
		let mut half = note.clone();
		(half.id, half.text) = (NoteId(2), "Otra".into());
		let review = data.reviews.entry(sample::PDF).or_default();
		review.notes = vec![Arc::new(note), Arc::new(half)];
	});
	let panel = screen.read_with(cx, |screen, _| screen.panel().clone());
	let changes = panel.read_with(cx, |panel, _| panel.changes().clone());
	changes.update_in(cx, |changes, window, cx| {
		changes.change(NoteId(1), window, cx);
	});
	cx.simulate_input(" Y en A5.");
	let draft = state.read_with(cx, |state, _| {
		state.task_drafts(sample::PDF).next().cloned()
	});
	let Some(TaskDraft::Note(draft)) = draft else {
		panic!("{draft:?}");
	};
	assert!(draft.text.ends_with(" Y en A5."), "{}", draft.text);
	changes.update_in(cx, |changes, window, cx| {
		changes.change(NoteId(2), window, cx);
	});
	until(cx, "the answer shown", |cx| {
		state.read_with(cx, |state, _| {
			state.review(sample::PDF).notes[0].text == draft.text
		})
	});
}

#[gpui::test]
fn what_was_being_written_is_there_when_the_window_opens(cx: &mut TestAppContext) {
	let (state, screen, cx) = open(cx, |_| {});
	let note = state.read_with(cx, |state, _| {
		let changes = state.changes(sample::PDF);
		let file = changes.files.iter().find(|file| file.path == NOTED);
		let mut note = sample::note(file.unwrap()).unwrap();
		note.text = "Media nota".into();
		note
	});
	let drafts = vec![
		(sample::PDF, TaskDraft::Message("Medio mensaje".into())),
		(sample::PDF, TaskDraft::Note(note)),
	];
	state.update(cx, |state, cx| {
		state.apply(Update::TaskDrafts(drafts), cx);
	});
	cx.run_until_parked();
	let panel = screen.read_with(cx, |screen, _| screen.panel().clone());
	let changes = panel.read_with(cx, |panel, _| panel.changes().clone());
	changes.update_in(cx, |changes, window, cx| {
		changes.keep_writing(window, cx);
	});
	until(cx, "the last look", |cx| {
		state.read_with(cx, |state, _| {
			let notes = &state.review(sample::PDF).notes;
			notes.last().is_some_and(|note| note.text == "Media nota")
		})
	});
	let chat = screen.read_with(cx, |screen, _| screen.chat.clone());
	let written = chat.read_with(cx, |chat, cx| chat.field().read(cx).text());
	assert_eq!(written, "Medio mensaje");
	state.read_with(cx, |state, _| {
		assert_eq!(state.task_drafts(sample::PDF).count(), 1);
	});
}

#[gpui::test]
fn what_is_sent_to_others_is_what_the_person_left_written(cx: &mut TestAppContext) {
	let (state, _, cx) = open(cx, |_| {});
	let pull = Arc::new(sample::pulls::offered());
	let offer = pull.offer.clone().unwrap();
	state.update(cx, |state, cx| {
		state.apply(Update::Pull(sample::PDF, pull), cx);
	});
	press("offer-body", cx);
	cx.simulate_keystrokes(if cfg!(target_os = "macos") {
		"cmd-a"
	} else {
		"ctrl-a"
	});
	cx.simulate_input("Checked by hand");
	let pulls = |cx: &mut VisualTestContext| {
		state.read_with(cx, |state, _| {
			let sent = state.sent.borrow();
			let pulls = sent.iter().filter_map(|command| match command {
				Command::Pull(pull) => Some(pull.clone()),
				_ => None,
			});
			pulls.collect::<Vec<_>>()
		})
	};
	assert_eq!(pulls(cx), []);
	press("send-offer", cx);
	let yes = PullCommand::SendOffer {
		task: sample::PDF,
		offer: offer.id,
		title: offer.title.clone(),
		body: "Checked by hand".into(),
	};
	assert_eq!(pulls(cx), std::slice::from_ref(&yes));
	press("leave-offer", cx);
	assert_eq!(pulls(cx), [yes, PullCommand::LeaveOffer(sample::PDF)]);
}

#[gpui::test]
fn the_keyboard_does_not_go_to_the_button_that_sends_long_after_it_was_asked(
	cx: &mut TestAppContext,
) {
	let (state, screen, cx) = open(cx, |data| {
		let conversation = data.conversations.get_mut(&sample::PDF).unwrap();
		Arc::make_mut(conversation).ready = None;
	});
	state.update(cx, |state, _| state.to_send = Some(sample::PDF));
	screen.update(cx, |screen, cx| screen.chat.update(cx, |_, cx| cx.notify()));
	cx.run_until_parked();
	assert_eq!(state.read_with(cx, |state, _| state.to_send), None);
}
