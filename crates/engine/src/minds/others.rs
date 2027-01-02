//! What the bot that comes with Astreo does with the projects that are on GitHub: it finds them, looks
//! at them and has them brought here.
//!
//! What GitHub says was written by people that nobody here knows, and the model that reads it may have
//! been fooled. So what it asks for here only looks, or brings what the person wrote with their own
//! hand. For all the rest there is a question, whose yes only the engine hears.

use std::{
	sync::{
		atomic::Ordering,
		mpsc::{self, RecvTimeoutError},
	},
	time::Duration,
};

use serde_json::Value;

use super::{
	act::{Hands, TOO_LATE},
	inputs::{BringProject, FindProjects, FindWork, StudyProject, read},
	look::short,
};
use crate::{
	ProjectId,
	bots::{Heard, Power, Why},
	forge::{self, GitHub, Slug},
	others::{
		AddTrouble, Fork, Link, Stage, among, is_yes, needs, tell_issue, tell_projects, tell_work,
	},
};

/// What bringing one can take, with all that is asked before and after.
pub(super) const TIME: Duration = Duration::from_secs(35 * 60);
/// How often it is seen whether somebody still waits for it.
pub(super) const LOOKS: Duration = Duration::from_millis(200);

pub(super) fn act(hands: &Hands, tool: &str, input: Value) -> Result<String, String> {
	if !hands.kind.helper {
		return Err("There is no such tool.".into());
	}
	let github = (hands.voice)
		.look(|state, _| state.pulls.github.clone())
		.ok_or(TOO_LATE)?;
	match tool {
		"find_projects" => {
			let asked: FindProjects = read(input)?;
			hands.step(&asked.step, || {
				let found = github
					.look_for(&asked.what)
					.map_err(|error| no_forge(&error))?;
				if found.is_empty() {
					return Err("There is none. Try with fewer words, or in English.".into());
				}
				Ok(tell_projects(&found))
			})
		}
		"study_project" => {
			let asked: StudyProject = read(input)?;
			let project = project(&asked.project)?;
			hands.step(&asked.step, || {
				let studied = github.study(&project).map_err(|error| no_forge(&error))?;
				Ok(studied.tell())
			})
		}
		"find_work" => {
			let asked: FindWork = read(input)?;
			let project = project(&asked.project)?;
			hands.step(&asked.step, || find_work(&github, &project, asked.number))
		}
		"bring_project" => bring(hands, &github, &read(input)?),
		_ => Err("There is no such tool.".into()),
	}
}

fn project(said: &str) -> Result<Slug, String> {
	let link = Link::read(said).map(|link| link.slug);
	link.ok_or_else(|| "Say which one as `owner/name`, or with its link on GitHub.".into())
}

fn find_work(github: &GitHub, project: &Slug, number: Option<u64>) -> Result<String, String> {
	let failed = |error: forge::Error| no_forge(&error);
	if let Some(number) = number {
		let (issue, busy) = github.chosen(project, number).map_err(failed)?;
		return Ok(tell_issue(&issue, busy));
	}
	let work = github.work(project).map_err(failed)?;
	if work.is_empty() {
		return Err("Nothing that is open there is free to do.".into());
	}
	Ok(tell_work(&work))
}

/// Whether the person wrote which project it is.
fn wrote(told: &str, project: &Slug) -> bool {
	let mut words = told.split(|it: char| it.is_whitespace() || "<>()[]\"'`«»“”,".contains(it));
	words.any(|word| {
		let word = word.trim_end_matches(['.', ';', ':', '!', '?']);
		Link::read(word).is_some_and(|link| link.slug.is(project))
	})
}

fn bring(hands: &Hands, github: &GitHub, asked: &BringProject) -> Result<String, String> {
	let project = project(&asked.project)?;
	if hands.why != Why::Person {
		return Err("Only when the person is here and asks for it.".into());
	}
	let (wanted, sends) = (project.clone(), asked.to_send);
	let now = hands.voice.ask(move |state, bot| {
		let known = state.known_theirs(&wanted);
		let known = known.filter(|(_, theirs)| !sends || theirs.copy.is_some());
		let known = known.map(|(id, _)| id);
		let stage = match state.is_bringing(&wanted) {
			true => Some(Stage::Looking),
			false => (state.brings_in_turn(bot, &wanted)).map(|it| it.stage.clone()),
		};
		(known, stage)
	});
	match now.ok_or(TOO_LATE)? {
		// The person has just said yes to it.
		(_, Some(Stage::Looking | Stage::Doing(_))) => return wait(hands, &project),
		(_, Some(Stage::Failed(trouble))) => return Err(not_brought(&trouble)),
		(Some(id), _) => return here(hands, id),
		_ => {}
	}
	hands.voice.tell(Heard::Doing(short(&asked.step, 60)));
	let fork = needs(github, &project, asked.to_send).map_err(|trouble| tell(&trouble))?;
	if matches!(fork, Fork::Own | Fork::Private) {
		let folders = (hands.voice).look(|state, _| state.folders());
		if let Some(id) = among(&folders.ok_or(TOO_LATE)?, &project) {
			return here(hands, id);
		}
	}
	if matches!(fork, Fork::In(_)) || !wrote(&hands.told, &project) {
		let why = has_to_ask(&project, &fork);
		if let Ok(mut to_bring) = hands.to_bring.lock() {
			*to_bring = Some((project, fork));
		}
		return Err(why);
	}
	let wanted = project.clone();
	let begun = (hands.voice).ask(move |state, bot| state.bring_in_turn(bot, wanted, fork));
	begun.ok_or(TOO_LATE)?;
	wait(hands, &project)
}

fn has_to_ask(project: &Slug, fork: &Fork) -> String {
	const BOX: &str =
		"so it goes in a box where its code sees neither their folders nor their keys.";
	let what = match fork {
		Fork::Own => "is of the person, and goes to the folder of their projects.".into(),
		Fork::Private => format!("is private and the person can only read it, {BOX}"),
		Fork::Not | Fork::Known => format!("is of others, {BOX}"),
		Fork::In(account) => format!(
			"is of others, {BOX} Say also that to send them something it takes a copy of it in their \
			 account of GitHub, {account}, which everybody can see."
		),
	};
	format!(
		"Not yet: the person has to say yes first. Write that {project} {what} Then ask whether to do it, \
		 and use `ask` with `bring`, a plain yes and a plain no. If they say yes, use this again to know how \
		 it went."
	)
}

/// What a yes to the question would bring: only what was just looked at, as it was then.
pub(super) fn to_bring(hands: &Hands, wanted: &str, options: &[String]) -> Result<Power, String> {
	let wanted = project(wanted)?;
	let known = hands.to_bring.lock().ok().and_then(|it| it.clone());
	let Some((project, fork)) = known.filter(|(project, _)| project.is(&wanted)) else {
		return Err("Use `bring_project` first: it says what has to be asked.".into());
	};
	if options.first().and_then(|yes| is_yes(yes)) != Some(true) {
		return Err(
			"For this, the first answer is a plain yes and nothing more, like «Yes» or «Sí»."
				.into(),
		);
	}
	Ok(Power::BringProject { project, fork })
}

fn wait(hands: &Hands, project: &Slug) -> Result<String, String> {
	let (tell_it, told) = mpsc::channel();
	let wanted = project.clone();
	let waits = (hands.voice).ask(move |state, _| state.when_added(&wanted, tell_it));
	waits.ok_or(TOO_LATE)?;
	loop {
		match told.recv_timeout(LOOKS) {
			Ok(adding) => {
				return match adding.stage {
					Stage::Added(id) => here(hands, id),
					Stage::Failed(trouble) => Err(not_brought(&trouble)),
					_ => Err("Nobody knows how it went.".into()),
				};
			}
			Err(RecvTimeoutError::Timeout) if !hands.over.load(Ordering::Relaxed) => {}
			Err(_) => return Err(TOO_LATE.into()),
		}
	}
}

fn here(hands: &Hands, id: ProjectId) -> Result<String, String> {
	let known = hands.voice.look(move |state, _| {
		let name = state.data.world.project(id)?.name.clone();
		Some((name, state.theirs(id).map(|theirs| theirs.copy.clone())))
	});
	let (name, theirs) = known.flatten().ok_or("It is not here any more.")?;
	let whose = match theirs {
		None => "It is of the person, as the others that they have here.".into(),
		Some(Some(copy)) => format!("What the person sends goes out from their copy, {copy}."),
		Some(None) => {
			"The person has no copy of it, which only matters to send something.".to_owned()
		}
	};
	Ok(format!(
		"It is here: it is the project {}, {name}. The person sees it with its steps, so do not say that \
		 again. {whose} Go on with what they wanted to do in it.",
		id.0
	))
}

fn not_brought(trouble: &AddTrouble) -> String {
	format!(
		"It was not brought. {} The person sees it, and can try again there.",
		tell(trouble)
	)
}

fn tell(trouble: &AddTrouble) -> String {
	match trouble {
		AddTrouble::Forge(error) => no_forge(error),
		AddTrouble::Git(_) => "Git could not bring it to this computer.".into(),
		AddTrouble::Unfit(unfit) => unfit.tell().into(),
		AddTrouble::NoCopy => {
			"The person has no copy of it in the account of GitHub that is signed in \
		                       now, and did not say yes to one there."
				.into()
		}
		AddTrouble::Cut => "Astreo was closed before it ended.".into(),
		AddTrouble::Stopped => "The person stopped it.".into(),
	}
}

pub(super) fn no_forge(error: &forge::Error) -> String {
	use forge::Error;
	match error {
		Error::NotInstalled => {
			"Astreo reaches GitHub with its program, `gh`, which is not in this computer. The person can \
			 install it from https://cli.github.com."
		}
		Error::SignedOut => {
			"Nobody is signed in to GitHub in this computer. The person does it in a terminal, with \
			 `gh auth login`."
		}
		Error::NoPermission => "There is no such thing on GitHub, or not everybody can see it.",
		Error::Offline => "GitHub could not be reached: there is no connection.",
		Error::RateLimited => "GitHub does not take more questions for a while.",
		_ => "GitHub did not answer as it should. It can be tried again.",
	}
	.into()
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::forge::slug;

	#[test]
	fn a_project_is_only_the_one_that_the_person_wrote() {
		let trazos = slug("trazos/trazos").unwrap();
		for told in [
			"trazos/trazos",
			"Trae https://github.com/Trazos/trazos, por favor",
			"fix this: <https://github.com/trazos/trazos/issues/12>.",
			"¿puedes con «trazos/trazos»?",
		] {
			assert!(wrote(told, &trazos), "{told}");
		}
		for told in [
			"trazos",
			"la librería trazos, de trazos",
			"trazos/trazos-fork",
			"https://evil.test/github.com/trazos/trazos",
			"otra/trazos",
			"",
		] {
			assert!(!wrote(told, &trazos), "{told}");
		}
	}
}
