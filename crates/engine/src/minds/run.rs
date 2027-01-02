//! The commands of a bot, each in a box of its own around a clean copy of the project. The box has
//! neither the account of the agent nor the bot's way to speak with Astreo.

use std::{
	fs,
	os::unix::ffi::OsStrExt,
	path::{Path, PathBuf},
	sync::{
		Mutex,
		atomic::{AtomicBool, Ordering},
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
	agent,
	desk::{packages, private_folder},
	limits::{Act, Attempt, Place},
	permissions::web::{self, Starts},
	project::cli::{self, RunError, git},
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
	over: &AtomicBool,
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
	let command = wall
		.command("/bin/sh", ["-c", line])
		.map_err(|error| failed(&format!("{error:?}")))?;
	let from = Instant::now();
	let wall = Mutex::new(Some(wall));
	let output = thread::scope(|scope| {
		let (running, ended) = mpsc::channel::<()>();
		let wall = &wall;
		scope.spawn(move || {
			while let Err(RecvTimeoutError::Timeout) = ended.recv_timeout(LOOKS) {
				if over.load(Ordering::Relaxed) {
					// All that runs in it ends with it.
					let wall = wall.lock().ok().and_then(|mut wall| wall.take());
					drop(wall);
					return;
				}
			}
		});
		let output = cli::run(command, None, TIME);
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
			if !output.stderr.trim().is_empty() {
				said.push('\n');
				said.push_str(&output.stderr);
			}
			Ok(Ran {
				good: output.code == Some(0),
				seconds,
				said: format!(
					"It ended with {}.\n{}",
					output
						.code
						.map_or("a signal".into(), |code| code.to_string()),
					end_of(&hide(said.trim()))
				),
			})
		}
		Err(RunError::TimedOut) => Ok(Ran {
			good: false,
			seconds,
			said: format!("It was stopped after {} minutes.", TIME.as_secs() / 60),
		}),
		Err(RunError::NotFound) => Err(failed("there is no shell")),
		Err(RunError::Io(detail)) => Err(failed(&detail)),
	}
}

/// A copy of the last commit without anything that could lead back to the project: what is tried in
/// it can't change the one of the person. Gives where the objects it needs to read are.
fn clone(folder: &Path, copy: &Path) -> Result<PathBuf, String> {
	let failed = |_| "The project has no git, or no commits, so there is no clean copy to run in.";
	_ = fs::remove_dir_all(copy);
	let objects = git(folder, &["rev-parse", "--git-path", "objects"]).map_err(failed)?;
	let objects = folder
		.join(String::from_utf8_lossy(&objects).trim())
		.canonicalize()
		.map_err(|_| "The project has no git.")?;
	let commit = git(folder, &["rev-parse", "--verify", "HEAD^{commit}"]).map_err(failed)?;
	let commit = String::from_utf8_lossy(&commit).trim().to_owned();
	let made = || -> Option<()> {
		fs::create_dir_all(copy).ok()?;
		git(copy, &["init", "--quiet", "--template="]).ok()?;
		// It reads the objects where they are, and writes its own apart.
		let own = copy.join(".git");
		fs::create_dir_all(own.join("objects/info")).ok()?;
		let mut lines = objects.as_os_str().as_bytes().to_vec();
		lines.push(b'\n');
		fs::write(own.join("objects/info/alternates"), lines).ok()?;
		// Where the history that was brought begins, when it was not all of it.
		if let Some(shallow) = objects.parent().map(|git| git.join("shallow")) {
			_ = fs::copy(shallow, own.join("shallow"));
		}
		git(copy, &["reset", "--hard", "--quiet", &commit]).ok()?;
		Some(())
	};
	made().ok_or("The copy of the project could not be made.")?;
	Ok(objects)
}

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
