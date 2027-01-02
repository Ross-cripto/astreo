//! What is said of a project that is added by talking.

use astreo_engine::{
	GitError,
	forge::Slug,
	others::{AddStep, AddTrouble, Adding, Fork, Stage, Unfit},
};
use gpui::App;

use super::{
	halt::{self, Said},
	pull_request::say_forge,
	texts,
};

texts! {
	new_project = "New project" / "Proyecto nuevo";
	which = "Which project do we add? Tell me what you want to do, or paste me the link." / "¿Qué proyecto añadimos? Cuéntame qué quieres hacer, o pégame el enlace.";
	what = "What do you want to do? Tell me in your own words." / "¿Qué quieres hacer? Cuéntamelo con tus palabras.";

	looking(project: &Slug) = "Looking at {project}" / "Mirando {project}";
	copying = "Making the copy in your account" / "Haciendo la copia en tu cuenta";
	bringing = "Bringing it to this computer, inside a box" / "Bajándola a este equipo, dentro de una caja";
	reading = "Reading how they ask for changes" / "Leyendo cómo piden ellos los cambios";
	bringing_own = "Bringing it to this computer" / "Bajándolo a este equipo";
	did_bring_own = "Brought it to this computer" / "Lo bajó a este equipo";
	did_copy = "Made the copy in your account" / "Hizo la copia en tu cuenta";
	did_bring = "Brought it to this computer, inside a box" / "La bajó a este equipo, dentro de una caja";
	did_read = "Read how they ask for changes" / "Leyó cómo piden ellos los cambios";
	is_here = "It is in the sidebar." / "Ya está en la barra.";

	yours = "Yours" / "Tuyo";
	of_others = "Of others" / "De otros";
	boxed = "Boxed" / "En caja";
	empty_ready = "Empty, ready to start" / "Vacío, listo para empezar";
	nothing_sent_yet = "Nothing is sent to them without your yes" / "Nada se les envía sin tu sí";
	nothing_sent = "A copy in your account. Nothing is sent to them without your yes" / "Una copia en tu cuenta. Nada se les envía sin tu sí";
	only_read = "Private: you can read it, and nothing is sent there" / "Privado: lo puedes leer, y ahí no se manda nada";
	change = "Change" / "Cambiar";

	brings_own(project: &Slug) = "Bring {project} to this computer" / "Traer {project} a este equipo";
	brings_it(project: &Slug) = "Bring {project}, in a box" / "Traer {project}, en una caja";
	brings_with_yours(project: &Slug) = "Bring {project}, in a box, with the copy you have on GitHub" / "Traer {project}, en una caja, con la copia que tienes en GitHub";
	copies_it(project: &Slug, login: &str) = "Copy {project} to your GitHub account, {login}, and bring it in a box" / "Copiar {project} en tu cuenta de GitHub, {login}, y traerlo en una caja";

	not_brought(project: &Slug) = "{project} could not be brought" / "No se ha podido traer {project}";
	cut = "Astreo closed before it was here" / "Astreo se cerró antes de acabar";
	stopped_it = "You stopped it" / "Lo has parado";
	is_private = "It is private, and changes are not sent there like this" / "Es privado, y ahí no se mandan cambios así";
	is_archived = "Its people archived it: it takes no changes" / "Los suyos lo han archivado: no acepta cambios";
	is_closed = "It only takes changes from its own people" / "Solo acepta cambios de los suyos";
	is_quiet = "Nothing has moved there for a year" / "Nadie lo ha tocado en un año";
	is_yours = "You can write in it: it is not of others" / "Puedes escribir en él: no es de otros";
	no_copy_now = "The copy you had is not in your GitHub account" / "La copia que tenías no está en tu cuenta de GitHub";
	other_account(login: &str) = "You said yes to a copy in {login}, and gh is in another account" / "Dijiste que sí a una copia en {login}, y gh está en otra cuenta";
}

/// What a yes does. The names are of strangers, and the rest is ours.
pub fn brings(project: &Slug, fork: &Fork, cx: &App) -> String {
	match fork {
		Fork::Own => brings_own(project, cx),
		Fork::Not | Fork::Private => brings_it(project, cx),
		Fork::Known => brings_with_yours(project, cx),
		Fork::In(login) => copies_it(project, login, cx),
	}
}

pub fn did(step: AddStep, fork: &Fork, cx: &App) -> &'static str {
	match step {
		AddStep::Copy => did_copy(cx),
		AddStep::Bring if *fork == Fork::Own => did_bring_own(cx),
		AddStep::Bring => did_bring(cx),
		AddStep::Read => did_read(cx),
	}
}

/// What is being done now.
pub fn doing(adding: &Adding, cx: &App) -> Option<String> {
	Some(match &adding.stage {
		Stage::Looking => looking(&adding.project, cx),
		Stage::Doing(AddStep::Copy) => copying(cx).into(),
		Stage::Doing(AddStep::Bring) if adding.fork == Fork::Own => bringing_own(cx).into(),
		Stage::Doing(AddStep::Bring) => bringing(cx).into(),
		Stage::Doing(AddStep::Read) => reading(cx).into(),
		Stage::Added(_) | Stage::Failed(_) => return None,
	})
}

/// Why it is not here. Trying again can change all but what the project is.
pub fn say_trouble(adding: &Adding, trouble: &AddTrouble, cx: &App) -> Said {
	let (detail, more) = match trouble {
		AddTrouble::Forge(error) => {
			let said = say_forge(error, "", cx);
			(said.what.to_owned(), said.detail)
		}
		AddTrouble::Git(GitError::NoGit) => (halt::no_git(cx).into(), None),
		AddTrouble::Git(GitError::Failed(detail)) => (detail.trim().to_owned(), None),
		AddTrouble::Git(_) => (String::new(), None),
		AddTrouble::Unfit(unfit) => {
			let why = match unfit {
				Unfit::Private => is_private(cx),
				Unfit::Archived => is_archived(cx),
				Unfit::Closed => is_closed(cx),
				Unfit::Quiet => is_quiet(cx),
				Unfit::Own => is_yours(cx),
			};
			(why.into(), None)
		}
		AddTrouble::NoCopy => match &adding.fork {
			Fork::In(login) => (other_account(login, cx), None),
			_ => (no_copy_now(cx).into(), None),
		},
		AddTrouble::Cut => (cut(cx).into(), None),
		AddTrouble::Stopped => (stopped_it(cx).into(), None),
	};
	let detail = match more {
		Some(more) => format!("{detail}\n{more}"),
		None => detail,
	};
	let again = !matches!(trouble, AddTrouble::Unfit(_));
	Said {
		what: not_brought(&adding.project, cx),
		detail: Some(detail).filter(|detail| !detail.is_empty()),
		again: again.then(|| halt::again(cx)),
	}
}
