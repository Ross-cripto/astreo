//! Where a bot thinks: a box with nothing in it but an empty folder. What it sees of the projects
//! comes through its tools.

use std::{
	fs,
	path::{Path, PathBuf},
};

use super::seat::Ready;
use crate::{
	Agent, BotId, ProjectId,
	agent::{self, Account, Action, AdapterError, FindError, Judge, Ruling},
	bots::Snag,
	desk::{own_hosts, private_folder},
	sandbox::{Enclosure, Wall, WallError},
	tools::Door,
};

/// The folders of a bot, in the one of Astreo.
#[derive(Clone, Debug)]
pub(super) struct Nest {
	pub data: PathBuf,
	/// Only of this bot.
	pub own: PathBuf,
	/// Where it works, which stays empty.
	pub folder: PathBuf,
	/// Its home in the box.
	home: PathBuf,
	/// Where the projects that begin here go, out of the folder of Astreo.
	pub projects: PathBuf,
}

impl Nest {
	pub fn new(data: &Path, projects: &Path, bot: BotId, harness: Option<ProjectId>) -> Self {
		let own = Self::of(data, bot);
		// Two sessions at once do not share a home.
		let apart = match harness {
			Some(project) => own.join(format!("harness-{}", project.0)),
			None => own.clone(),
		};
		Self {
			data: data.to_owned(),
			folder: apart.join("work"),
			home: apart.join("home"),
			projects: projects.to_owned(),
			own,
		}
	}

	/// All that a bot has in the disk.
	pub fn of(data: &Path, bot: BotId) -> PathBuf {
		data.join("bots").join(bot.0.to_string())
	}

	/// The commands it runs, which have nothing to do with where it thinks.
	pub fn runs(&self) -> PathBuf {
		self.own.join("runs")
	}
}

/// Why it can't think, for the person and for a log.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Stop {
	pub why: Snag,
	pub detail: String,
}

/// Brings an agent to its place. It can take minutes the first time.
pub(super) fn bring(agent: Agent, nest: &Nest) -> Result<Ready, Stop> {
	let no_wall = |error: WallError| Stop {
		why: Snag::NoWall {
			tool: match &error {
				WallError::ToolMissing(tool) => Some(tool.to_string()),
				_ => None,
			},
		},
		detail: format!("{error:?}"),
	};
	let installed = agent::find(agent).map_err(|error| match error {
		FindError::Missing | FindError::TooOld { .. } | FindError::Unsupported => Stop {
			why: Snag::Missing { agent },
			detail: format!("{error:?}"),
		},
		FindError::Broken { .. } => Stop {
			why: Snag::NotReady { agent },
			detail: format!("{error:?}"),
		},
	})?;
	let adapter = agent::prepare(&installed, &nest.data).map_err(|error| Stop {
		why: match error {
			AdapterError::NotDownloaded => Snag::Offline { agent },
			_ => Snag::NotReady { agent },
		},
		detail: format!("{error:?}"),
	})?;
	let wall = raise(agent, nest).map_err(no_wall)?;
	let mut command = wall.command(adapter.program(), [""; 0]).map_err(no_wall)?;
	adapter.fill(&mut command);
	Ok(Ready {
		command,
		folder: wall.temporary().to_owned(),
		wall: Box::new(wall),
	})
}

pub(super) fn raise(agent: Agent, nest: &Nest) -> Result<Enclosure, WallError> {
	let account = Account::of(agent, &nest.data);
	let adapters = nest.data.join("adapters");
	for folder in [&*nest.folder, &nest.home, &adapters, &account.folder] {
		private_folder(folder)?;
	}
	let mut wall = Wall::new(&nest.folder, &nest.home);
	wall.sealed = account.settle()?;
	wall.writable = vec![account.folder.clone()];
	wall.readable = vec![adapters, Door::program()?];
	wall.path = agent::person_path();
	wall.hosts = own_hosts(agent);
	let (name, folder) = account.variable();
	wall.environment.push((name.into(), folder.into()));
	Enclosure::raise(wall)
}

/// Its own tools are not asked about. Of the ones its maker gives it, it only has the one to search
/// the web, which its company does for it: nothing goes out of this computer but the question.
pub(super) fn judge(searches: bool) -> Judge {
	Judge::new(move |action, _| match action {
		Action::Search(_) if searches => Ruling::Go,
		Action::Search(_) => Ruling::Stop {
			why: "The person does not let agents search the web.".into(),
		},
		Action::Try(_) | Action::Apart(_) | Action::Unknown => Ruling::Stop {
			why: "Bots only use the tools of Astreo.".into(),
		},
	})
}

/// Takes away all that a bot that is gone had in the disk.
pub(super) fn clear(data: &Path, bot: BotId) {
	_ = fs::remove_dir_all(Nest::of(data, bot));
}
