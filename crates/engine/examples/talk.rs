//! Talks with the agent of this computer, to see what really arrives.
//!
//! `cargo run -p astreo-engine --example talk -- <claude|codex> <data folder> <project folder> [message]`
//!
//! Without a message it only opens the session, which spends nothing. It answers every question
//! with its first option. With a message it prints the session, and `TALK_SESSION` goes on with it.
//! With `TALK_STOP` it tells each thing before it is done, and stops those that have that word.

use std::{env, error::Error, path::PathBuf, sync::mpsc::channel, time::Instant};

use astreo_engine::{
	Agent, Duty,
	agent::{Judge, Mode, Now, Ruling, Session, Start, find, prepare},
};

fn main() -> Result<(), Box<dyn Error>> {
	let mut arguments = env::args().skip(1);
	let agent = match arguments.next().as_deref() {
		Some("claude") => Agent::Claude,
		Some("codex") => Agent::Codex,
		_ => return Err("which agent: claude or codex".into()),
	};
	let data = PathBuf::from(arguments.next().ok_or("where to keep the adapter")?);
	let folder = PathBuf::from(arguments.next().ok_or("where it works")?).canonicalize()?;
	let message = arguments.next();

	let began = Instant::now();
	let installed = find(agent).map_err(|error| format!("{error:?}"))?;
	println!("{:.1?} {installed:?}", began.elapsed());
	let adapter = prepare(&installed, &data).map_err(|error| format!("{error:?}"))?;
	println!("{:.1?} {adapter:?}", began.elapsed());

	let (tell, pictures) = channel();
	let start = Start {
		agent,
		folder,
		// The person who runs this says that the folder can be written.
		boxed: env::var_os("TALK_FREE").is_some(),
		mode: Mode::Free,
		instructions: None,
		tools: None,
		bare: false,
		strange: false,
		judge: env::var("TALK_STOP").ok().map(|word| {
			Judge::new(move |action, _| {
				println!("{:.1?} judged {action:?}", began.elapsed());
				match format!("{action:?}").contains(&word) {
					true => Ruling::Stop {
						why: format!("Stopped: it has {word}. Go on without it."),
					},
					false => Ruling::Go,
				}
			})
		}),
		hosts: None,
		duty: Duty::Writes,
		model: env::var("TALK_MODEL").ok().map(Into::into),
		effort: None,
		session: env::var("TALK_SESSION").ok().map(Into::into),
		conversation: Default::default(),
		answered: Vec::new(),
		said: Vec::new(),
		unfinished: false,
	};
	let session = Session::open(adapter.command(), start, move |live| {
		tell.send(live).is_ok()
	});
	let (mut said, mut worked) = (message.is_none(), false);
	let mut before = None;
	let mut count = 0;
	for live in pictures {
		count += 1;
		if before.as_ref() != Some(&live.now) {
			println!("{:.1?} #{count} {:?}", began.elapsed(), live.now);
			before = Some(live.now.clone());
		}
		match &live.now {
			Now::Asking => {
				let question = live.conversation.open_question().cloned();
				if let (Some(question), Some(ask)) = (question, &live.ask) {
					println!("{question:#?}\n{ask:#?}");
					session.answer(question.id, question.options.into_iter().take(1).collect());
				}
			}
			Now::Idle { trouble: None } if !said => {
				said = true;
				session.say(message.as_deref().unwrap_or_default().into());
			}
			Now::Working { .. } => worked = true,
			Now::Idle { trouble } | Now::Gone { trouble }
				if message.is_none() || trouble.is_some() || worked =>
			{
				println!("{live:#?}");
				break;
			}
			_ => {}
		}
	}
	println!("{:.1?} {count} pictures", began.elapsed());
	drop(session);
	// What ends the agent works in the background, and the program would end before it.
	std::thread::sleep(std::time::Duration::from_secs(4));
	Ok(())
}
