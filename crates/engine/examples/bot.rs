//! Talks with the bot that comes with the app without a window, and prints what it does:
//! `cargo run -p astreo-engine --example bot -- <folder for Astreo> <project> <message>…`
//!
//! Each message goes when the turn of the one before ends. `yes`, `no` or the name of an answer
//! answers what the bot asked last, and a message that begins with `#` goes to where the harness
//! of the project is made.

use std::{
	path::{Path, PathBuf},
	sync::Arc,
	time::Instant,
};

use astreo_engine::{
	BotId, BotState, Command, Engine, Entry, Minds, ProjectId, Update,
	bots::{BotCommand, Helping, Piece, Said, What},
	tools,
};

fn main() {
	if tools::relay() {
		return;
	}
	let mut arguments = std::env::args().skip(1);
	let mut next = || arguments.next().expect("<folder> <project> <message>…");
	let (data, path) = (PathBuf::from(next()), PathBuf::from(next()));
	let path = path.canonicalize().expect("the project is there");
	let mut messages = arguments.collect::<Vec<_>>().into_iter();
	let (engine, updates) =
		Engine::open(&Path::new(&data).join("astreo.db")).expect("the database opens");
	engine.set_mind(Arc::new(Minds::new(data)));
	engine.send(Command::Bot(BotCommand::Helper {
		name: "Ayudante".into(),
		purpose: "Lo que le pidas".into(),
		hello: "Hola".into(),
	}));
	engine.send(Command::AddProject { path: path.clone() });

	let began = Instant::now();
	let (mut helper, mut project) = (None, None);
	let (mut last, mut printed): (Option<Said>, String) = (None, String::new());
	let (mut is_working, mut waits) = (false, false);
	while let Ok(update) = updates.recv_blocking() {
		let mut ended = false;
		match update {
			Update::World(world) => {
				if let Some(known) = world.projects.iter().find(|known| known.path == path) {
					project = Some(known.id);
				}
				if helper.is_none()
					&& let Some(bot) = world.bots.first()
				{
					helper = Some(bot.id);
					engine.send(Command::Bot(BotCommand::Open(bot.id)));
				}
				let works = world
					.bots
					.iter()
					.any(|bot| Some(bot.id) == helper && bot.state == BotState::Working);
				ended = is_working && !works && waits;
				is_working = works;
			}
			Update::Talk(bot, talk) if Some(bot) == helper => {
				last = talk.said.last().map(|said| Said::clone(said));
				let now = format!("{last:#?}");
				if now != printed {
					println!("{:.1?} {now}", began.elapsed());
					printed = now;
				}
			}
			Update::HarnessTalk(_, talk) => {
				if let Some(entry) = talk.entries.last() {
					println!("{:.1?} harness {entry:?}", began.elapsed());
					ended = waits && !matches!(&**entry, Entry::Person { .. });
				}
			}
			Update::Helping(_, now) => {
				println!("{:.1?} helping {now:?}", began.elapsed());
				if now != Helping::Idle {
					ended = false;
				}
			}
			Update::Failed(failure) => println!("{failure:?}"),
			_ => {}
		}
		if (ended || !waits)
			&& let (Some(bot), Some(project)) = (helper, project)
		{
			let Some(message) = messages.next() else {
				break;
			};
			println!("{:.1?} > {message}", began.elapsed());
			waits = true;
			engine.send(send(bot, project, &message, last.as_ref()));
		}
	}
	// Whatever is running ends before the program does.
	drop(engine);
	while updates.recv_blocking().is_ok() {}
}

fn send(bot: BotId, project: ProjectId, message: &str, last: Option<&Said>) -> Command {
	if let Some(text) = message.strip_prefix('#') {
		let text = text.trim().into();
		return Command::SayOfHarness { project, text };
	}
	let pieces = match last.map(|said| &said.what) {
		Some(What::Bot { pieces }) => pieces.as_slice(),
		_ => &[],
	};
	for piece in pieces {
		match &**piece {
			Piece::Question(asked) => {
				let option = match message {
					"yes" => asked.options.first(),
					"no" => asked.options.last(),
					name => asked.options.iter().find(|option| *option == name),
				};
				if let Some(option) = option {
					return Command::Bot(BotCommand::Answer {
						bot,
						question: asked.id,
						answer: option.clone(),
						job: asked.job.clone(),
					});
				}
			}
			Piece::Wants(request) if matches!(message, "yes" | "no") => {
				return Command::Bot(BotCommand::Give {
					bot,
					request: request.id,
					given: message == "yes",
					per_day: request.per_day,
					answer: message.into(),
				});
			}
			_ => {}
		}
	}
	let text = message.into();
	Command::Bot(BotCommand::Say { bot, text })
}
