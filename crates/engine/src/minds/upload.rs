//! How the bot that comes with Astreo proposes to send a project to the account of the person. It only
//! asks: the engine does it, when it hears their yes.

use std::sync::{
	atomic::Ordering,
	mpsc::{self, RecvTimeoutError},
};

use serde_json::Value;

use super::{
	act::{Done, Hands, TOO_LATE},
	inputs::{UploadProject, read},
	look::short,
	others::{LOOKS, no_forge},
};
use crate::{
	GitError, Origin, ProjectId,
	bots::{Heard, Power, Why},
	forge::{Error, slug},
	others::{Upload, UploadStage, UploadTrouble, can_go, is_yes},
};

pub(super) fn act(hands: &Hands, input: Value) -> Done {
	match read(input).and_then(|asked| upload(hands, &asked)) {
		Ok(Some(said)) => Ok(said).into(),
		Ok(None) => hands.ending(Ok(())),
		Err(why) => Err(why).into(),
	}
}

/// How it went, or none when the person is asked.
fn upload(hands: &Hands, asked: &UploadProject) -> Result<Option<String>, String> {
	if !hands.kind.helper {
		return Err("There is no such tool.".into());
	}
	if hands.why != Why::Person {
		return Err("Only when the person is here and asks for it.".into());
	}
	let (id, _) = hands.project(&asked.project)?;
	let known = hands.voice.ask(move |state, bot| {
		let project = state.data.world.project(id)?;
		Some((
			project.path.clone(),
			project.origin,
			state.data_folder()?.join("copies"),
			state.pulls.github.clone(),
			state.uploads_in_turn(bot, id).cloned(),
			state.is_uploading(id),
		))
	});
	let known = known.ok_or(TOO_LATE)?;
	let (path, origin, copies, github, before, is_under_way) =
		known.ok_or("It is not here any more.")?;
	// The person has just said yes to it.
	if is_under_way {
		return wait(hands, id).map(Some);
	}
	match before {
		Some(upload) if upload.stage == UploadStage::Done => return tell(&upload).map(Some),
		// With another name it is another thing to ask.
		Some(upload) if upload.to.name.eq_ignore_ascii_case(asked.name.trim()) => {
			return tell(&upload).map(Some);
		}
		_ => {}
	}
	if origin != Origin::Own {
		return Err(
			"It is a project of others: what the person does there is sent from its task.".into(),
		);
	}
	hands.has_asked()?;
	let options = [&asked.yes, &asked.no].map(|option| short(option, 40));
	if is_yes(&options[0]) != Some(true) || is_yes(&options[1]) != Some(false) {
		return Err("`yes` and `no` are plain: «Yes» and «No», or «Sí» and «No».".into());
	}
	hands.voice.tell(Heard::Doing(short(&asked.step, 60)));
	can_go(&path, &copies).map_err(|trouble| why_not(&trouble))?;
	let account = github.person().map_err(|error| no_forge(&error))?.login;
	let to = slug(&format!("{account}/{}", asked.name.trim()))
		.ok_or("Its name there has only letters without accents, numbers and `-`, `_` or `.`.")?;
	match github.listing(&to) {
		Err(Error::NoPermission) => {}
		Ok(_) => {
			return Err(format!(
				"There is already something called {to} on GitHub. Propose another name, or ask the person \
				 for one."
			));
		}
		Err(error) => return Err(no_forge(&error)),
	}
	hands.voice.tell(Heard::Question {
		options: options.into(),
		power: Some(Power::UploadProject {
			project: id,
			to,
			public: false,
		}),
		job: None,
		bot: None,
		agent: None,
	});
	Ok(None)
}

fn wait(hands: &Hands, project: ProjectId) -> Result<String, String> {
	let (tell_it, told) = mpsc::channel();
	let waits = (hands.voice).ask(move |state, _| state.when_uploaded(project, tell_it));
	waits.ok_or(TOO_LATE)?;
	loop {
		match told.recv_timeout(LOOKS) {
			Ok(upload) => return tell(&upload),
			Err(RecvTimeoutError::Timeout) if !hands.over.load(Ordering::Relaxed) => {}
			Err(_) => return Err(TOO_LATE.into()),
		}
	}
}

fn tell(upload: &Upload) -> Result<String, String> {
	match &upload.stage {
		UploadStage::Done => Ok(format!(
			"It is in https://github.com/{}, {}. The person sees it, so do not say that again.",
			upload.to,
			if upload.public {
				"where everybody can see it"
			} else {
				"where only they see it"
			}
		)),
		UploadStage::Failed(trouble) => Err(format!(
			"It was not uploaded. {} The person sees it.",
			why_not(trouble)
		)),
		UploadStage::Doing(_) => Err("Nobody knows how it went.".into()),
	}
}

fn why_not(trouble: &UploadTrouble) -> String {
	match trouble {
		UploadTrouble::Forge(error) => return no_forge(error),
		UploadTrouble::Git(GitError::NotARepository | GitError::NoCommits) => {
			"It has no git, or nothing kept in it, so there is nothing to send."
		}
		UploadTrouble::Git(_) => "Git could not do it in its folder.",
		UploadTrouble::Taken => {
			"Their account has another one with that name. Propose it again with another name."
		}
		UploadTrouble::HasRemote => {
			"It already has somewhere where it goes, and Astreo does not change that."
		}
		UploadTrouble::Part => {
			"It is a folder inside a repository with more things, and all of it would go."
		}
		UploadTrouble::Secret { file } => {
			return format!(
				"Something in {} looks like a password or a key, now or in an older commit, so nothing was \
				 sent.",
				short(file, 200)
			);
		}
		UploadTrouble::OtherAccount => {
			"The person said yes to another account than the one that is signed in now. Propose it again."
		}
		UploadTrouble::NotAsSaid => {
			"GitHub did not leave it to be seen by who the person said, so nothing of it was sent."
		}
		UploadTrouble::Cut => "Astreo was closed before it ended.",
	}
	.into()
}
