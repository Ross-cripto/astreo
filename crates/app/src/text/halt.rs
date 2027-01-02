//! What to say when the agent of a task can't start or can't go on.

use std::{
	io::ErrorKind,
	time::{Duration, SystemTime, UNIX_EPOCH},
};

use astreo_engine::{
	Cap, GitError, Halt,
	agent::{AdapterError, FindError, Trouble},
	bots::Snag,
	sandbox::WallError,
};
use gpui::App;

use super::{bots, common, project, texts, usage};
use crate::look::agent_name;

texts! {
	again = "Try again" / "Probar otra vez";
	sign_in = "Sign in" / "Entrar";
	waiting = "Waiting for the browser" / "Esperando al navegador";
	stop_waiting = "Stop waiting" / "Dejar de esperar";
	not_signed_in = "It didn't work" / "No ha salido bien";
	go_on = "Go on" / "Seguir";
	half_seen = "The review was left halfway" / "La revisión se quedó a medias";

	no_git = "Git is not installed" / "Falta instalar Git";
	no_repository = "This project doesn't use Git yet" / "Este proyecto aún no usa Git";
	no_commits = "This project has no commits yet" / "Este proyecto aún no tiene ningún commit";
	begin_git = "Start using Git" / "Empezar a usar Git";
	first_commit = "Make the first commit" / "Hacer el primer commit";
	not_begun = "Git could not be set up" / "No se ha podido preparar Git";
	not_owned = "The project belongs to another user" / "El proyecto es de otro usuario";
	no_folder = "The project's folder is not there" / "La carpeta del proyecto no está";
	git_busy = "Git is busy in this project" / "Git está ocupado en este proyecto";
	no_copy = "The task's copy could not be made" / "No se pudo hacer la copia de la tarea";

	missing(agent: &str) = "{agent} is not installed" / "Falta instalar {agent}";
	old(agent: &str) = "{agent} has to be updated" / "Hay que actualizar {agent}";
	broken(agent: &str) = "{agent} doesn't answer" / "{agent} no responde";
	unsupported(agent: &str) = "Astreo can't work with {agent} yet" / "Astreo aún no trabaja con {agent}";
	from_to(found: &str, needed: &str) = "{found}, and it takes {needed}" / "{found}, y hace falta la {needed}";
	no_download(agent: &str) = "There is no connection to prepare {agent}" / "No hay conexión para preparar {agent}";
	not_prepared(agent: &str) = "{agent} could not be prepared" / "No se pudo preparar {agent}";

	needs_shell(agent: &str) = "{agent} doesn't work in projects of others" / "{agent} no trabaja en proyectos de otros";

	no_wall = "The task can't be closed in" / "No se puede aislar la tarea";
	no_wall_bot = "It can't be closed in" / "No se puede aislar";
	no_wall_tool(tool: &str) = "{tool} has to be installed to close tasks in" / "Falta instalar {tool} para aislar las tareas";

	not_sent(agent: &str) = "{agent} didn't get your message" / "{agent} no recibió tu mensaje";

	no_terminal = "The terminal did not start" / "La terminal no arrancó";
	no_program = "Its program is not on this computer" / "Su programa no está en este ordenador";

	signed_out(agent: &str) = "Nobody is signed in to {agent}" / "Falta entrar en {agent}";
	no_quota = "You have used all your plan" / "Has gastado todo tu plan";
	returns(when: &str) = "Until {when}" / "Hasta las {when}";
	returns_on(when: &str) = "Until {when}" / "Hasta el {when}";
	offline(agent: &str) = "There is no connection with {agent}" / "No hay conexión con {agent}";
	too_busy(agent: &str) = "{agent} has too much work" / "{agent} está saturado";
	too_long = "The conversation is too long" / "La conversación es demasiado larga";
	cut = "The answer was cut" / "La respuesta se cortó";
	closed = "Astreo closed before it ended" / "Astreo se cerró antes de acabar";
	refused(agent: &str) = "{agent} won't go on with this" / "{agent} no quiere seguir con esto";
	forgot(agent: &str) = "{agent} doesn't remember what was said before" / "{agent} no recuerda lo anterior";
	not_available(agent: &str) = "{agent} doesn't have that" / "{agent} no tiene eso";
	not_started(agent: &str) = "{agent} did not start" / "{agent} no ha arrancado";
	died(agent: &str) = "{agent} closed by itself" / "{agent} se ha cerrado";
	failed(agent: &str) = "{agent} could not go on" / "{agent} no ha podido seguir";

	got_to_the_stop(agent: &str) = "{agent} got to your limit" / "{agent} ha llegado a tu límite";
	goes_on(when: &str) = "Resumes {when}" / "Sigue sola {when}";
	until(when: &str) = "Until {when}" / "Hasta {when}";
	goes_on_alone(when: &str) = "Resumes {when}" / "Sigue solo {when}";
	change_it = "Change it" / "Cambiarlo";
	has_spent(tokens: &str) = "It has spent {tokens} tokens" / "Ha gastado {tokens} de tokens";
	failed_again[count] = "It failed" | "The same failed {count} times" / "Ha fallado" | "Lo mismo ha fallado {count} veces";
}

pub struct Said {
	pub what: String,
	/// What the system or the agent said of it.
	pub detail: Option<String>,
	/// The name of trying again, when it can change something.
	pub again: Option<&'static str>,
}

impl Said {
	fn new(what: impl Into<String>, again: &'static str) -> Self {
		Self {
			what: what.into(),
			detail: None,
			again: Some(again),
		}
	}

	fn detail(mut self, detail: impl Into<String>) -> Self {
		self.detail = Some(detail.into()).filter(|detail| !detail.is_empty());
		self
	}
}

/// What was said to it stayed here, and the reason went away when Astreo closed.
pub fn say_unsent(agent: &str, cx: &App) -> Said {
	Said::new(not_sent(agent, cx), again(cx))
}

/// Other agents were looking at the task when Astreo closed.
pub fn say_half_seen(cx: &App) -> Said {
	Said::new(half_seen(cx), go_on(cx))
}

pub fn say_halt(halt: &Halt, agent: &str, now: SystemTime, cx: &App) -> Said {
	let again = again(cx);
	let said = |what: &str| Said::new(what, again);
	match halt {
		Halt::Copy(error) => match error {
			GitError::NoGit => said(no_git(cx)),
			GitError::NotARepository => Said::new(no_repository(cx), begin_git(cx)),
			GitError::NoCommits => Said::new(no_commits(cx), first_commit(cx)),
			GitError::NotOwned => said(not_owned(cx)),
			GitError::Gone => said(no_folder(cx)),
			GitError::Busy => said(git_busy(cx)),
			GitError::Failed(detail) => said(no_copy(cx)).detail(detail),
			GitError::OnlyHere { .. }
			| GitError::Unresolved
			| GitError::NoIdentity
			| GitError::OtherBranch => said(no_copy(cx)),
		},
		Halt::Agent(error) => match error {
			FindError::Missing => said(&missing(agent, cx)),
			FindError::TooOld { found, needed } => {
				said(&old(agent, cx)).detail(from_to(found, needed, cx))
			}
			FindError::Broken { program } => {
				said(&broken(agent, cx)).detail(program.display().to_string())
			}
			FindError::Unsupported => Said {
				again: None,
				..said(&unsupported(agent, cx))
			},
		},
		Halt::Adapter(AdapterError::NotDownloaded) => said(&no_download(agent, cx)),
		Halt::Adapter(AdapterError::Disk(kind)) => {
			said(&not_prepared(agent, cx)).detail(kind.to_string())
		}
		Halt::Adapter(AdapterError::Altered | AdapterError::NoNode) => {
			said(&not_prepared(agent, cx))
		}
		Halt::NeedsShell => Said {
			again: None,
			..said(&needs_shell(agent, cx))
		},
		Halt::Wall(error) => match error {
			WallError::ToolMissing(tool) => said(&no_wall_tool(tool, cx)),
			WallError::Rejected(detail) => said(no_wall(cx)).detail(detail),
			WallError::Io(kind) => said(no_wall(cx)).detail(kind.to_string()),
			WallError::NoFolder(path) | WallError::TooWide(path) | WallError::NoProgram(path) => {
				said(no_wall(cx)).detail(path.display().to_string())
			}
			WallError::NamespacesDisabled
			| WallError::AlreadyInside
			| WallError::Leaks
			| WallError::UnknownRepository => said(no_wall(cx)),
		},
		Halt::Cap(cap) => say_cap(cap, agent, false, now, cx),
		Halt::Terminal(ErrorKind::NotFound) => said(no_terminal(cx)).detail(no_program(cx)),
		Halt::Terminal(kind) => said(no_terminal(cx)).detail(kind.to_string()),
	}
}

/// With `alone`, what an account stopped goes on by itself.
pub fn say_cap(cap: &Cap, agent: &str, alone: bool, now: SystemTime, cx: &App) -> Said {
	match cap {
		Cap::Account { renews_at, used_up } => {
			let said = if *used_up {
				Said::new(no_quota(cx), again(cx))
			} else {
				Said::new(got_to_the_stop(agent, cx), go_on(cx))
			};
			let Some(at) = renews_at.filter(|at| *at > now) else {
				return said;
			};
			let at = usage::moment(at, now, cx);
			said.detail(if alone {
				goes_on(&at.when, cx)
			} else {
				until(&at.until, cx)
			})
		}
		Cap::Tokens { most } => {
			let most = project::round_tokens(*most as f32, cx);
			Said::new(has_spent(&most, cx), go_on(cx))
		}
		Cap::Failures { what, times } => {
			Said::new(failed_again(*times as usize, cx), go_on(cx)).detail(what)
		}
	}
}

/// What keeps a bot from going on. With `alone`, one that its account stopped goes on by itself.
pub fn say_snag(snag: &Snag, alone: bool, now: SystemTime, cx: &App) -> Said {
	let again = again(cx);
	match snag {
		Snag::Other => Said::new(bots::not_finished(cx), again),
		Snag::Cut => Said::new(closed(cx), again),
		Snag::SignedOut { agent } => Said::new(signed_out(agent_name(*agent), cx), sign_in(cx)),
		Snag::Missing { agent } => Said::new(missing(agent_name(*agent), cx), again),
		Snag::Offline { agent } => Said::new(offline(agent_name(*agent), cx), again),
		Snag::Busy { agent } => Said::new(too_busy(agent_name(*agent), cx), again),
		Snag::Stopped { agent, trouble } => say_trouble(trouble, agent_name(*agent), now, cx),
		Snag::NotReady { agent } => Said::new(not_prepared(agent_name(*agent), cx), again),
		Snag::NoWall { tool: Some(tool) } => Said::new(missing(tool, cx), again),
		Snag::NoWall { tool: None } => Said::new(no_wall_bot(cx), again),
		Snag::NoQuota {
			agent,
			renews_at,
			used_up,
		} => {
			let (renews_at, used_up) = (*renews_at, *used_up);
			let cap = Cap::Account { renews_at, used_up };
			let said = say_cap(&cap, agent_name(*agent), false, now, cx);
			match renews_at.filter(|at| alone && *at > now) {
				Some(at) => said.detail(goes_on_alone(&usage::moment(at, now, cx).when, cx)),
				None => said,
			}
		}
	}
}

pub fn say_trouble(trouble: &Trouble, agent: &str, now: SystemTime, cx: &App) -> Said {
	let said = |what: &str| Said::new(what, again(cx));
	match trouble {
		Trouble::SignedOut => Said::new(signed_out(agent, cx), sign_in(cx)),
		Trouble::NoQuota { resets_at } => {
			let at = resets_at.and_then(|at| u64::try_from(at).ok());
			let at = at.map(|at| UNIX_EPOCH + Duration::from_secs(at));
			let when = at.and_then(|at| common::when(at, now, cx));
			let when = when.map(|(text, today)| match today {
				true => returns(&text, cx),
				false => returns_on(&text, cx),
			});
			said(no_quota(cx)).detail(when.unwrap_or_default())
		}
		Trouble::Offline => said(&offline(agent, cx)),
		Trouble::Busy => said(&too_busy(agent, cx)),
		Trouble::Full => Said {
			again: None,
			..said(too_long(cx))
		},
		Trouble::CutShort => Said::new(cut(cx), go_on(cx)),
		Trouble::Refused => Said {
			again: None,
			..said(&refused(agent, cx))
		},
		Trouble::Forgot => Said::new(forgot(agent, cx), go_on(cx)),
		Trouble::NotAvailable { said: it } => said(&not_available(agent, cx)).detail(it),
		Trouble::NotStarted { said: it } => said(&not_started(agent, cx)).detail(it),
		Trouble::Died { said: it } => said(&died(agent, cx)).detail(it),
		Trouble::Other { said: it } => said(&failed(agent, cx)).detail(it),
	}
}
