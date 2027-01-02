//! What the person gets on «Hoy»: the card of what a bot tells, how much of a task reaches them,
//! what Ayudante tells by itself and the pictures of a page.

use std::fs;

use super::*;
use crate::{
	JobId, Need, Task, TaskId, TaskState,
	bots::{Job, Morning, NewJob, Picture, Tells, View},
};

const TASK: TaskId = TaskId(900);

fn with_task(app: &mut App, state: TaskState) {
	app.state(move |engine| {
		let project = Arc::make_mut(&mut engine.data.world.projects[0]);
		project.tasks.push(Arc::new(Task {
			id: TASK,
			project: SHOP,
			title: "Fix the payment".into(),
			agent: Agent::Claude,
			state,
			changed_at: SystemTime::now(),
			branch: None,
		}));
		engine.tell_world();
	});
}

fn add_job(app: &mut App, view: View) {
	app.bot(BotCommand::AddJob {
		bot: HELPER,
		job: NewJob {
			name: "Look at the shop".into(),
			what: "Look".into(),
			when: Schedule::OnDemand,
			view,
			tells: Tells::Always,
			runs: Vec::new(),
		},
	});
	app.until("the job", |app| !jobs(app).is_empty());
}

fn jobs(app: &App) -> Vec<Arc<Job>> {
	let inside = app.insides.get(&HELPER);
	inside.map(|inside| inside.jobs.clone()).unwrap_or_default()
}

/// Runs the only job with nobody looking.
fn run_away(app: &mut App) {
	let job = jobs(app)[0].id;
	app.bot(BotCommand::Leave);
	app.bot(BotCommand::RunJob { bot: HELPER, job });
	app.until("what it brings", |app| {
		app.insides[&HELPER].brings.is_some()
			&& app.world.bot(HELPER).unwrap().state == BotState::News
	});
}

fn looks() -> Value {
	let rows = json!([{ "title": "Friday", "detail": "One stop", "value": "62 €" }]);
	json!([[
		uses("show_rows", json!({ "rows": rows })),
		uses("card", json!({ "tasks": [1234] })),
		uses(
			"card",
			json!({ "tasks": [900], "see": "See the flights right now please" })
		),
		uses(
			"result",
			json!({ "good": true, "news": "They dropped", "detail": "By a third" })
		),
		say("They dropped.\nAnd here is a lot more that I have to say."),
	]])
}

#[test]
fn a_card_has_the_tasks_and_what_there_is_to_see() {
	let mut app = App::new();
	with_task(&mut app, TaskState::Waiting(Need::Answer));
	add_job(&mut app, View::Card);
	app.does(looks());
	run_away(&mut app);
	let brings = app.insides[&HELPER].brings.clone().unwrap();
	assert_eq!(brings.tasks, [TASK]);
	assert_eq!(brings.see.as_deref(), Some("See the flights right"));
	assert!(
		app.answers().iter().any(|a| a == "There is no task 1234."),
		"{:?}",
		app.answers()
	);
	app.until("its words", |app| app.said() == "They dropped.");
	let pieces = app.pieces();
	assert!(
		pieces.iter().any(|piece| matches!(**piece, Piece::Rows(_))),
		"{pieces:?}"
	);
}

#[test]
fn one_that_says_more_than_its_view_allows_is_cut() {
	let mut app = App::new();
	with_task(&mut app, TaskState::Waiting(Need::Plan));
	add_job(&mut app, View::Sentence);
	app.does(looks());
	run_away(&mut app);
	app.until("its words", |app| app.said() == "They dropped.");
	let pieces = app.pieces();
	assert!(
		!pieces.iter().any(|piece| matches!(**piece, Piece::Rows(_))),
		"{pieces:?}"
	);
	let brings = app.insides[&HELPER].brings.clone().unwrap();
	assert_eq!((brings.detail.as_str(), brings.see), ("", None));
}

#[test]
fn a_card_is_made_of_what_it_found_when_it_showed_nothing() {
	let mut app = App::new();
	add_job(&mut app, View::Card);
	app.does(json!([[uses(
		"result",
		json!({ "good": true, "news": "They dropped", "detail": "By a third" })
	)]]));
	run_away(&mut app);
	app.until("the card", |app| {
		app.pieces().iter().any(|piece| {
			matches!(&**piece, Piece::Finding(found)
				if found.title == "They dropped" && found.detail == "By a third")
		})
	});
}

fn mornings() -> BotCommand {
	BotCommand::Mornings(vec![Morning {
		name: "What waits".into(),
		what: "I tell you what waits".into(),
		at: Hour::new(9, 0),
		one: "1 thing waits".into(),
		many: "{n} things wait".into(),
	}])
}

#[test]
fn what_waits_is_told_without_a_model_and_only_when_there_is_something() {
	let mut app = App::new();
	app.bot(mornings());
	app.until("the job", |app| jobs(app).len() == 1);
	app.bot(BotCommand::Leave);
	let job: JobId = jobs(&app)[0].id;
	app.bot(BotCommand::RunJob { bot: HELPER, job });
	app.until("that it was done", |app| jobs(app)[0].runs.len() == 1);
	assert_eq!(app.said(), "Hola");

	with_task(&mut app, TaskState::Waiting(Need::Answer));
	// The jobs of bots on the board are these.
	let cards = app.state(|state| state.jobs_of_bots());
	assert_eq!((cards.len(), cards[0].title.as_str()), (1, "What waits"));
	app.bot(BotCommand::RunJob { bot: HELPER, job });
	app.until("the card", |app| app.insides[&HELPER].brings.is_some());
	let brings = app.insides[&HELPER].brings.clone().unwrap();
	assert_eq!(
		(brings.title.as_str(), brings.tasks),
		("1 thing waits", vec![TASK])
	);
	app.until("the message", |app| app.said() == "1 thing waits");
	assert!(app.prompts().is_empty(), "{:?}", app.prompts());

	// Removed, it stays removed.
	app.bot(BotCommand::RemoveJob { bot: HELPER, job });
	app.bot(mornings());
	app.bot(BotCommand::Open(HELPER));
	app.until("no job", |app| jobs(app).is_empty());
	assert!(app.state(|state| state.inside(HELPER).jobs.is_empty()));
}

#[test]
fn it_shows_the_page_it_is_on_unless_a_secret_is_typed_there() {
	let pages = [
		("http://shop.test/", SHOP_PAGE),
		(
			"http://shop.test/in",
			"<title>In</title><input type=password value=hunter2>",
		),
	];
	let Some((browse, _)) = browse(&pages) else {
		return;
	};
	let mut app = App::with_browser(Some(browse));
	let power = Power::Browse {
		host: "shop.test".into(),
	};
	app.lets(HELPER, power, given());
	let open = |address: &str| uses("web_open", json!({ "step": "Miro", "address": address }));
	let show = || {
		let pictures = json!([{ "page": true, "text": "The shop" }]);
		uses(
			"show_pictures",
			json!({ "title": "Flights", "pictures": pictures }),
		)
	};
	app.does(json!([[
		open("http://shop.test/"),
		show(),
		open("http://shop.test/in"),
		show(),
		say("Here."),
	]]));
	app.ask("Show me");
	let answers = app.answers();
	assert!(
		answers[3].starts_with("The person has typed a secret"),
		"{answers:?}"
	);
	let pictures: Vec<_> = app
		.pieces()
		.iter()
		.filter_map(|piece| match &**piece {
			Piece::Pictures { figures, .. } => Some(figures.clone()),
			_ => None,
		})
		.flatten()
		.collect();
	let [figure] = &pictures[..] else {
		panic!("{pictures:?} {answers:?}");
	};
	let Picture::File(path) = &figure.picture else {
		panic!("{figure:?}");
	};
	assert!(path.starts_with(app.nest(HELPER, None).own.join("pictures")));
	assert!(fs::read(path).unwrap().starts_with(&[0xff, 0xd8]));
}
