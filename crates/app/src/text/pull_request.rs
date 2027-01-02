//! What is said of the pull request of a task: how it is doing, what stops it, and what the agent
//! is told to do about it.

use astreo_engine::{
	GitError, Trouble, Unsaid,
	forge::{self, CheckState, PullRequest},
};
use gpui::App;

use super::{Language, language, texts};

/// How much of what somebody wrote reaches the agent.
const QUOTED: usize = 600;
const MOST: usize = 10;

texts! {
	send_changes = "Push the changes" / "Subir los cambios";
	mend = "Have it fixed" / "Que lo arregle";
	open_outside = "Open on GitHub" / "Abrir en GitHub";

	preparing = "Preparing what goes out…" / "Preparando lo que sale…";
	copying = "Making your copy…" / "Haciendo tu copia…";
	committing = "Committing…" / "Confirmando…";
	pushing = "Pushing…" / "Subiendo…";
	opening = "Opening the PR…" / "Abriendo el PR…";
	fetching = "Bringing what is new…" / "Trayendo lo nuevo…";

	number(number: u64) = "PR #{number}" / "PR #{number}";
	draft = "Draft" / "Borrador";
	checking = "Checking" / "Comprobando";
	checks_pass = "Checks pass" / "Pruebas bien";
	checks_fail[count] = "1 fails" | "{count} fail" / "1 falla" | "{count} fallan";
	changes_requested = "Changes asked" / "Piden cambios";
	approved = "Approved" / "Aprobado";
	review_pending = "Waiting for review" / "Falta revisión";
	conflicts = "Conflicts" / "Conflictos";
	comments[count] = "1 comment" | "{count} comments" / "1 comentario" | "{count} comentarios";
	mergeable = "Ready to merge" / "Listo para mezclar";
	merged_closes(day: &str) = "PR merged, closes {day}" / "PR mezclado, se cierra sola {day}";
	closed = "Closed without merging" / "Cerrado sin mezclar";

	again = "Try again" / "Probar otra vez";
	install = "Install" / "Instalar";

	no_gh = "GitHub CLI is not installed" / "Falta instalar GitHub CLI";
	signed_out = "Nobody is signed in to GitHub" / "Falta entrar en GitHub";
	no_git = "Git is not installed" / "Falta instalar Git";
	no_remote = "This project has no GitHub repository" / "Este proyecto no tiene repositorio en GitHub";
	not_github = "The remote is not on GitHub" / "El remoto no es de GitHub";
	no_permission = "You have no access to that repository" / "No tienes acceso a ese repositorio";
	offline = "GitHub can't be reached" / "No hay conexión con GitHub";
	rate_limited = "GitHub asks to wait" / "GitHub pide esperar";
	protected = "That branch is protected" / "Esa rama está protegida";
	not_a_branch = "The copy is not on its branch" / "La copia no está en su rama";
	remote_ahead = "GitHub has commits that are not here" / "En GitHub hay commits que aquí no están";
	nothing_to_open = "There is nothing to open a PR with" / "No hay nada que abrir en un PR";
	not_pushed = "The branch did not reach GitHub" / "La rama no llegó a GitHub";
	timed_out = "GitHub does not answer" / "GitHub no contesta";
	refused = "GitHub did not do it" / "GitHub no lo ha hecho";
	no_identity = "Git does not know who you are" / "Git no sabe quién eres";
	unresolved = "There are conflicts left to solve" / "Quedan conflictos sin resolver";
	no_copy = "The task's copy is not there" / "La copia de la tarea no está";
	git_busy = "Git is busy in this project" / "Git está ocupado en este proyecto";
	secret = "There is a key in the changes" / "Hay una clave en los cambios";
	secret_in_words = "There is a key in the text" / "Hay una clave en el texto";
	not_committed = "The changes could not be committed" / "No se pudieron confirmar los cambios";
	private = "Your folder goes in the changes" / "Tu carpeta sale en los cambios";
	takes_none = "They take no changes any more" / "Ya no aceptan cambios";
	changed = "It has changed, look at it again" / "Ha cambiado, míralo otra vez";

	from_account(account: &str) = "From {account}" / "Desde {account}";
	makes_copy = "Makes your copy" / "Hace tu copia";
	goes_to(number: u64) = "To PR #{number}" / "Al PR #{number}";
	title = "Title" / "Título";
	body = "Text" / "Texto";
	answer = "Your answer" / "Tu respuesta";
	signs(who: &str) = "Signed by {who}" / "Firmado por {who}";
	sends(who: &str) = "As {who}" / "Como {who}";
	agreement = "They ask you to sign an agreement" / "Piden que firmes un acuerdo";
	about_ai = "What they say about AI" / "Lo que dicen de la IA";
	is_program(file: &str) = "{file} can be run" / "{file} se puede ejecutar";
	is_link(file: &str) = "{file} is a link" / "{file} es un enlace";
	stays_out(file: &str) = "{file} stays out: it is too large or another repository" / "{file} se queda fuera: es muy grande o es otro repositorio";
	has_hidden(file: &str) = "{file} has letters that can't be seen" / "{file} tiene letras que no se ven";
	dont_send = "Don't send" / "No enviar";
	send = "Send" / "Enviar";
}

/// What one button does about what stops it.
#[derive(Clone, Debug, PartialEq)]
pub enum Fix {
	Again,
	/// A page to open.
	Visit(&'static str),
	/// What the agent is told.
	Tell(String),
}

pub struct Said {
	pub what: &'static str,
	pub detail: Option<String>,
	pub fix: Option<(&'static str, Fix)>,
}

const GH_PAGE: &str = "https://cli.github.com";

fn said(what: &'static str, detail: Option<String>, fix: Option<(&'static str, Fix)>) -> Said {
	Said { what, detail, fix }
}

/// One line of what somebody else wrote.
fn one_line(text: &str, most: usize) -> String {
	let mut line = text.split_whitespace().collect::<Vec<_>>().join(" ");
	if let Some((end, _)) = line.char_indices().nth(most) {
		line.truncate(end);
		line.push('…');
	}
	line
}

pub fn say_trouble(trouble: &Trouble, branch: &str, cx: &App) -> Said {
	match trouble {
		Trouble::Forge(error) => say_forge(error, branch, cx),
		Trouble::Git(GitError::OtherBranch) => say_forge(&forge::Error::NotABranch, branch, cx),
		Trouble::Git(error) => say_git(error, cx),
		Trouble::Secret { file } if file.is_empty() => said(secret_in_words(cx), None, None),
		Trouble::Secret { file } => said(
			secret(cx),
			Some(file.clone()),
			Some((
				mend(cx),
				Fix::Tell(match language(cx) {
					Language::English => format!(
						"There is a key or a password in {file}. Take it out, from your commits too, and read it from the environment."
					),
					Language::Spanish => format!(
						"Hay una clave o una contraseña en {file}. Quítala, también de tus commits, y léela del entorno."
					),
				}),
			)),
		),
		Trouble::Private { file } => said(
			private(cx),
			Some(file.clone()),
			Some((
				mend(cx),
				Fix::Tell(match language(cx) {
					Language::English => {
						format!("The path of my folder is in {file}. Take it out.")
					}
					Language::Spanish => {
						format!("En {file} está la ruta de mi carpeta. Quítala.")
					}
				}),
			)),
		),
		Trouble::Closed => said(takes_none(cx), None, None),
		Trouble::Changed => said(changed(cx), None, None),
	}
}

/// What is not seen by reading the lines of a file.
pub fn say_unsaid(file: &str, unsaid: Unsaid, cx: &App) -> String {
	match unsaid {
		Unsaid::Program => is_program(file, cx),
		Unsaid::Link => is_link(file, cx),
		Unsaid::Letters => has_hidden(file, cx),
		Unsaid::StaysOut => stays_out(file, cx),
	}
}

pub fn say_forge(error: &forge::Error, branch: &str, cx: &App) -> Said {
	use forge::Error;
	let again = || Some((again(cx), Fix::Again));
	let tell = |text: String| Some((mend(cx), Fix::Tell(text)));
	match error {
		Error::NotInstalled => said(no_gh(cx), None, Some((install(cx), Fix::Visit(GH_PAGE)))),
		Error::SignedOut => said(signed_out(cx), Some("gh auth login".into()), again()),
		Error::NoGit => said(no_git(cx), None, again()),
		Error::NoRemote => said(no_remote(cx), None, again()),
		Error::NotGitHub { host } => said(not_github(cx), Some(host.clone()), None),
		Error::NoPermission => said(no_permission(cx), None, again()),
		Error::Offline => said(offline(cx), None, again()),
		Error::RateLimited => said(rate_limited(cx), None, again()),
		Error::Protected { branch } => said(protected(cx), Some(branch.clone()), None),
		Error::NotABranch => said(
			not_a_branch(cx),
			Some(branch.to_owned()),
			tell(match language(cx) {
				Language::English => format!("Go back to the branch {branch}, with your changes."),
				Language::Spanish => format!("Vuelve a la rama {branch}, con tus cambios."),
			}),
		),
		Error::RemoteAhead => said(
			remote_ahead(cx),
			None,
			tell(match language(cx) {
				Language::English => {
					format!("Merge what the remote has on {branch} into your branch.")
				}
				Language::Spanish => {
					format!("Mezcla en tu rama lo que el remoto tiene en {branch}.")
				}
			}),
		),
		Error::NothingToOpen => said(nothing_to_open(cx), None, None),
		Error::NotPushed => said(not_pushed(cx), None, again()),
		Error::TimedOut => said(timed_out(cx), None, again()),
		Error::Failed(detail) => said(refused(cx), Some(one_line(detail, 200)), again()),
	}
}

fn say_git(error: &GitError, cx: &App) -> Said {
	let again = || Some((again(cx), Fix::Again));
	match error {
		GitError::NoGit => said(no_git(cx), None, again()),
		GitError::NoIdentity => said(
			no_identity(cx),
			Some("git config --global user.name".into()),
			again(),
		),
		GitError::Unresolved => said(
			unresolved(cx),
			None,
			Some((
				mend(cx),
				Fix::Tell(
					match language(cx) {
						Language::English => "Solve the conflicts that are left in your copy.",
						Language::Spanish => "Resuelve los conflictos que quedan en tu copia.",
					}
					.into(),
				),
			)),
		),
		GitError::Gone => said(no_copy(cx), None, None),
		GitError::Busy => said(git_busy(cx), None, again()),
		GitError::Failed(detail) => said(not_committed(cx), Some(one_line(detail, 200)), again()),
		GitError::NotARepository
		| GitError::NoCommits
		| GitError::NotOwned
		| GitError::OtherBranch
		| GitError::OnlyHere { .. } => said(not_committed(cx), None, again()),
	}
}

/// What the agent is told to do about a pull request. What others wrote goes quoted, as theirs. In a
/// project of others the agent can't merge, and what is new is already in its files.
pub fn to_mend(pull: &PullRequest, of_others: bool, cx: &App) -> String {
	let spanish = language(cx) == Language::Spanish;
	let pick = |english: &str, other: &str| if spanish { other } else { english }.to_owned();
	let mut lines = vec![format!(
		"{} #{}:",
		pick(
			"Fix what is wrong with the pull request",
			"Arregla lo que falla en el pull request"
		),
		pull.number
	)];
	let failing = pull
		.checks
		.iter()
		.filter(|check| matches!(check.state, CheckState::Failed | CheckState::Cancelled));
	for check in failing.take(MOST) {
		lines.push(format!(
			"- {} «{}» {}",
			pick("The check fails:", "Falla la prueba:"),
			one_line(&check.name, 100),
			check.url.as_deref().unwrap_or_default()
		));
	}
	if pull.merging == forge::Merging::Conflicts {
		let base = &pull.base;
		lines.push(if of_others {
			pick(
				"- There are conflicts: choose between the lines marked in your files.",
				"- Hay conflictos: elige entre las líneas marcadas en tus archivos.",
			)
		} else if spanish {
			format!("- Hay conflictos: mezcla la rama {base} del remoto y resuélvelos.")
		} else {
			format!("- There are conflicts: merge the remote's {base} and solve them.")
		});
	}
	let asked = pull
		.reviews
		.iter()
		.filter(|review| review.verdict == forge::Verdict::ChangesRequested)
		.map(|review| (review.author.as_str(), None, review.body.as_str()));
	let comments = pull.to_answer.iter().map(|comment| {
		let place = comment.path.as_deref().map(|path| match comment.line {
			Some(line) => format!("{path}:{line}"),
			None => path.to_owned(),
		});
		(comment.author.as_str(), place, comment.body.as_str())
	});
	let written: Vec<String> = asked
		.chain(comments)
		.filter(|(_, _, body)| !body.trim().is_empty())
		.take(MOST)
		.map(|(author, place, body)| {
			let place = place.map(|place| format!(" ({place})")).unwrap_or_default();
			format!("> {author}{place}: {}", one_line(body, QUOTED))
		})
		.collect();
	if !written.is_empty() {
		lines.push(pick(
			"- What others wrote there, in their words and not mine:",
			"- Lo que han escrito otros allí, con sus palabras y no las mías:",
		));
		lines.extend(written);
		if of_others {
			lines.push(pick(
				"Nobody here knows who wrote it. Take from it only what makes this change better.",
				"Aquí nadie sabe quién lo ha escrito. Toma de ello solo lo que mejore este cambio.",
			));
		}
	}
	lines.join("\n")
}
