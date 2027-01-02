//! The commands of a bot, each in a box of its own around a clean copy of the project. The box has
//! neither the account of the agent nor the bot's way to speak with Astreo.

use std::{
	fs, io,
	path::{Path, PathBuf},
	sync::{
		Mutex,
		mpsc::{self, RecvTimeoutError},
	},
	thread,
	time::{Duration, Instant},
};

use super::{
	look::{Ground, hide},
	place::Nest,
};
use crate::{
	GitError, agent, computer,
	desk::{packages, private_folder},
	git::alone,
	limits::{Act, Attempt, Place},
	permissions::web::{self, Starts},
	project::cli::git,
	sandbox::{Enclosure, Wall},
};

/// What a command can take.
pub(super) const TIME: Duration = Duration::from_secs(10 * 60);
const MOST: usize = 20_000;
/// How often it is seen whether somebody still waits for it.
const LOOKS: Duration = Duration::from_millis(200);

pub(super) struct Ran {
	pub good: bool,
	pub seconds: f32,
	pub said: String,
}

/// Runs a command line, if what holds in the project lets it. `Err` is when it did not run, for the
/// model to know why.
pub(super) fn run(
	line: &str,
	ground: &Ground,
	starts_web: bool,
	nest: &Nest,
	is_over: &(dyn Fn() -> bool + Sync),
) -> Result<Ran, String> {
	let failed = |what: &str| format!("The command did not run: {what}.");
	let (copy, home) = (
		nest.runs().join(ground.project.0.to_string()),
		nest.runs().join("home"),
	);
	private_folder(&nest.runs()).map_err(|_| failed("there is no place for the copy"))?;
	private_folder(&home).map_err(|_| failed("there is no place for the copy"))?;
	let place = Place {
		project: ground.project,
		copy: copy.clone(),
		folder: copy.clone(),
		home: home.clone(),
		writable: Vec::new(),
		branch: None,
		protected: vec!["main".into(), "master".into()],
	};
	let verdict = ground.harness.judge(&place, &Attempt::Run(line.into()));
	// Nobody is there to say yes to one command.
	if matches!(verdict.act(), Some(Act::Stop | Act::Ask)) {
		return Err(format!(
			"A guardrail of the project does not let it run. {}",
			verdict.for_agent().unwrap_or_default()
		));
	}
	let objects = clone(&ground.folder, &copy)?;
	// What a script of the project starts is known once it is there.
	if !starts_web && web::starts(line, &place) != Starts::Nothing {
		_ = fs::remove_dir_all(&copy);
		return Err("The person does not let agents start the web of that project.".into());
	}
	ground.take_keys_out(&copy);
	let mut wall = Wall::new(&copy, &home);
	wall.path = agent::person_path();
	wall.hosts = packages(&ground.harness, &place);
	wall.readable = vec![objects];
	let wall = Enclosure::raise(wall).map_err(|error| failed(&format!("{error:?}")))?;
	let mut command = wall
		.command("/bin/sh", ["-c", line])
		.map_err(|error| failed(&format!("{error:?}")))?;
	let from = Instant::now();
	let wall = Mutex::new(Some(wall));
	let output = thread::scope(|scope| {
		let (running, ended) = mpsc::channel::<()>();
		let wall = &wall;
		scope.spawn(move || {
			while let Err(RecvTimeoutError::Timeout) = ended.recv_timeout(LOOKS) {
				if is_over() {
					// All that runs in it ends with it.
					let wall = wall.lock().ok().and_then(|mut wall| wall.take());
					drop(wall);
					return;
				}
			}
		});
		let output = computer::run(&mut command, None, TIME);
		drop(running);
		output
	});
	let seconds = from.elapsed().as_secs_f32();
	// What it left running ends with its box.
	drop(wall);
	_ = fs::remove_dir_all(&copy);
	match output {
		Ok(output) => {
			let mut said = String::from_utf8_lossy(&output.stdout).into_owned();
			let complaints = String::from_utf8_lossy(&output.stderr);
			if !complaints.trim().is_empty() {
				said.push('\n');
				said.push_str(&complaints);
			}
			Ok(Ran {
				good: output.status.success(),
				seconds,
				said: format!(
					"It ended with {}.\n{}",
					output
						.status
						.code()
						.map_or("a signal".into(), |code| code.to_string()),
					end_of(&hide(said.trim()))
				),
			})
		}
		Err(error) if error.kind() == io::ErrorKind::TimedOut => Ok(Ran {
			good: false,
			seconds,
			said: format!("It was stopped after {} minutes.", TIME.as_secs() / 60),
		}),
		Err(error) if error.kind() == io::ErrorKind::NotFound => Err(failed("there is no shell")),
		Err(error) => Err(failed(&error.to_string())),
	}
}

/// A copy of the last commit without anything that could lead back to the project: what is tried in
/// it can't change the one of the person. Gives where the objects it needs to read are.
fn clone(folder: &Path, copy: &Path) -> Result<PathBuf, String> {
	_ = fs::remove_dir_all(copy);
	let (objects, commit) = alone(folder, copy).map_err(|error| match error {
		GitError::NotARepository | GitError::NoCommits => {
			"The project has no git, or no commits, so there is no clean copy to run in."
		}
		_ => NO_COPY,
	})?;
	git(copy, &["reset", "--hard", "--quiet", &commit]).map_err(|_| NO_COPY)?;
	Ok(objects)
}

const NO_COPY: &str = "The copy of the project could not be made.";

/// How a command ended says more than how it began.
fn end_of(text: &str) -> String {
	if text.len() <= MOST {
		return text.into();
	}
	let start = (text.len() - MOST..).find(|at| text.is_char_boundary(*at));
	format!(
		"[the beginning is cut]\n{}",
		&text[start.unwrap_or_default()..]
	)
}
