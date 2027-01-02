//! What is said of a project that goes up to the account of the person.

use astreo_engine::{
	GitError,
	forge::Slug,
	others::{Upload, UploadStage, UploadStep, UploadTrouble},
};
use gpui::App;

use super::{
	halt::{self, Said},
	pull_request::say_forge,
	texts,
};

texts! {
	uploads(project: &str, account: &str, name: &str) = "Upload {project} to your GitHub account, {account}, as {name}" / "Subir {project} a tu cuenta de GitHub, {account}, como {name}";
	who_sees = "Who sees it" / "Quién lo ve";
	private = "Private" / "Privado";
	public = "Public" / "Público";

	checking = "Looking for keys in what goes" / "Buscando claves en lo que sale";
	making(to: &Slug) = "Making {to}" / "Creando {to}";
	sending = "Uploading it" / "Subiéndolo";
	checked = "Looked for keys in what goes" / "Buscó claves en lo que sale";
	made(to: &Slug) = "Made {to}" / "Creó {to}";
	sent = "Uploaded the main branch" / "Subió la rama principal";
	is_private(to: &Slug) = "It is on GitHub, private: [{to}](https://github.com/{to})" / "Ya está en GitHub, privado: [{to}](https://github.com/{to})";
	is_public(to: &Slug) = "It is on GitHub, public: [{to}](https://github.com/{to})" / "Ya está en GitHub, público: [{to}](https://github.com/{to})";

	not_uploaded(to: &Slug) = "{to} could not be uploaded" / "No se ha podido subir {to}";
	taken = "You have another one with that name" / "Ya tienes otro con ese nombre";
	has_remote = "It already has a remote, and it is not changed" / "Ya tiene un remoto, y no se cambia";
	is_part = "It is a folder of a bigger repository" / "Es una carpeta de un repositorio más grande";
	secret_in_words = "There is a key in the message of a commit" / "Hay una clave en el mensaje de un commit";
	secret(file: &str) = "There is a key in {file}, or there was in a commit" / "Hay una clave en {file}, o la hubo en un commit";
	other_account(login: &str) = "You said yes to {login}, and gh is in another account" / "Dijiste que sí a {login}, y gh está en otra cuenta";
	not_private = "GitHub did not make it private, so it was not sent" / "GitHub no lo ha hecho privado, así que no se ha mandado";
	not_public = "GitHub did not make it public, so it was not sent" / "GitHub no lo ha hecho público, así que no se ha mandado";
	cut = "Astreo closed before it ended" / "Astreo se cerró antes de acabar";
}

pub fn seen(public_to_all: bool, cx: &App) -> &'static str {
	if public_to_all {
		public(cx)
	} else {
		private(cx)
	}
}

pub fn is_there(upload: &Upload, cx: &App) -> String {
	if upload.public {
		is_public(&upload.to, cx)
	} else {
		is_private(&upload.to, cx)
	}
}

pub fn did(step: UploadStep, to: &Slug, cx: &App) -> String {
	match step {
		UploadStep::Check => checked(cx).into(),
		UploadStep::Make => made(to, cx),
		UploadStep::Send => sent(cx).into(),
	}
}

pub fn doing(upload: &Upload, cx: &App) -> Option<String> {
	let UploadStage::Doing(step) = upload.stage else {
		return None;
	};
	Some(match step {
		UploadStep::Check => checking(cx).into(),
		UploadStep::Make => making(&upload.to, cx),
		UploadStep::Send => sending(cx).into(),
	})
}

/// Why it is not there. Trying again is only for what can be another way without asking again.
pub fn say_trouble(upload: &Upload, trouble: &UploadTrouble, cx: &App) -> Said {
	let detail = match trouble {
		UploadTrouble::Forge(error) => {
			let said = say_forge(error, "", cx);
			let more = said.detail.map(|more| format!("\n{more}"));
			format!("{}{}", said.what, more.unwrap_or_default())
		}
		UploadTrouble::Git(GitError::NoGit) => halt::no_git(cx).into(),
		UploadTrouble::Git(GitError::NoCommits) => halt::no_commits(cx).into(),
		UploadTrouble::Git(GitError::NotARepository) => halt::no_repository(cx).into(),
		UploadTrouble::Git(GitError::Failed(detail)) => detail.trim().to_owned(),
		UploadTrouble::Git(_) => String::new(),
		UploadTrouble::Taken => taken(cx).into(),
		UploadTrouble::HasRemote => has_remote(cx).into(),
		UploadTrouble::Part => is_part(cx).into(),
		UploadTrouble::Secret { file } if file.is_empty() => secret_in_words(cx).into(),
		UploadTrouble::Secret { file } => secret(file, cx),
		UploadTrouble::OtherAccount => other_account(&upload.to.owner, cx),
		UploadTrouble::NotAsSaid if upload.public => not_public(cx).into(),
		UploadTrouble::NotAsSaid => not_private(cx).into(),
		UploadTrouble::Cut => cut(cx).into(),
	};
	let again = !matches!(
		trouble,
		UploadTrouble::Taken | UploadTrouble::HasRemote | UploadTrouble::Part
	);
	Said {
		what: not_uploaded(&upload.to, cx),
		detail: Some(detail).filter(|detail| !detail.is_empty()),
		again: again.then(|| halt::again(cx)),
	}
}
