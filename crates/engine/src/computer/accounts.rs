//! Who is signed in, asked to the program of each service. Astreo never sees a password or a key:
//! of what a program answers, only whether there is somebody and what they pay is kept.

use std::{
	io::{BufRead, BufReader, Read},
	os::unix::process::CommandExt,
	path::{Path, PathBuf},
	process::{Child, Stdio},
	sync::{
		Arc, Mutex,
		atomic::{AtomicBool, Ordering},
	},
	thread,
	time::{Duration, Instant},
};

use serde_json::Value;

use super::{Account, ComputerFailure, Other, Program, ProgramTrouble, Service, Signing};
use crate::{
	Agent, Update,
	agent::{self, FindError, SignIn},
	engine::State,
};

const ANSWER: Duration = Duration::from_secs(10);
/// Signing in is done in the browser, by a person.
const PATIENCE: Duration = Duration::from_secs(10 * 60);

impl Service {
	pub const ALL: [Self; 3] = [Self::Claude, Self::Codex, Self::GitHub];

	pub fn name(self) -> &'static str {
		match self {
			Self::Claude => "Claude",
			Self::Codex => "Codex",
			Self::GitHub => "GitHub",
		}
	}

	/// Where it is told how to install its program.
	pub fn page(self) -> &'static str {
		match self {
			Self::Claude => "https://code.claude.com/docs/en/setup",
			Self::Codex => "https://developers.openai.com/codex/cli",
			Self::GitHub => "https://cli.github.com",
		}
	}

	fn agent(self) -> Option<Agent> {
		match self {
			Self::Claude => Some(Agent::Claude),
			Self::Codex => Some(Agent::Codex),
			Self::GitHub => None,
		}
	}

	fn program(self) -> Option<PathBuf> {
		match self.agent() {
			Some(agent) => agent::find(agent).ok().map(|found| found.program),
			None => agent::places("gh").into_iter().next(),
		}
	}

	fn sign_in(self) -> &'static [&'static str] {
		match self {
			Self::Claude => &["auth", "login"],
			Self::Codex => &["login"],
			Self::GitHub => &[
				"auth",
				"login",
				"--hostname",
				"github.com",
				"--git-protocol",
				"https",
				"--web",
				"--skip-ssh-key",
			],
		}
	}

	fn sign_out(self) -> &'static [&'static str] {
		match self {
			Self::Claude => &["auth", "logout"],
			Self::Codex => &["logout"],
			Self::GitHub => &["auth", "logout", "--hostname", "github.com"],
		}
	}
}

pub(super) fn look() -> (Vec<Account>, Vec<Other>, Vec<Program>) {
	// Each program takes a moment to answer, and they don't need each other.
	let found = thread::scope(|scope| {
		Service::ALL
			.map(|service| scope.spawn(move || ask(service)))
			.map(|asked| asked.join().ok())
	});
	let (mut accounts, mut others, mut programs) = (Vec::new(), Vec::new(), Vec::new());
	for (service, found) in Service::ALL.into_iter().zip(found) {
		let Some((program, sign_in)) = found else {
			continue;
		};
		match sign_in {
			Some(SignIn::In { plan }) => accounts.push(Account { service, plan }),
			other => others.push(Other {
				service,
				installed: other.is_some(),
			}),
		}
		programs.extend(program);
	}
	(accounts, others, programs)
}

/// The program of an agent, and who is signed in to a service. There is none of the second when it
/// has no program that works.
fn ask(service: Service) -> (Option<Program>, Option<SignIn>) {
	let Some(agent) = service.agent() else {
		let program = service.program();
		return (None, program.map(|program| github_sign_in(&program)));
	};
	let program = |version, trouble| Program {
		agent,
		version,
		trouble,
	};
	match agent::find(agent) {
		Ok(found) => (
			Some(program(Some(found.version), None)),
			Some(found.sign_in),
		),
		Err(FindError::TooOld { found, needed }) => {
			let trouble = ProgramTrouble::TooOld { needed };
			(Some(program(Some(found), Some(trouble))), None)
		}
		Err(FindError::Broken { .. }) => (Some(program(None, Some(ProgramTrouble::Broken))), None),
		Err(FindError::Missing | FindError::Unsupported) => (None, None),
	}
}

fn github_sign_in(program: &Path) -> SignIn {
	let mut command = agent::ask(program);
	command.args([
		"auth",
		"status",
		"--hostname",
		"github.com",
		"--json",
		"hosts",
	]);
	match agent::run(&mut command, ANSWER) {
		Ok(output) => read_github_status(&output.stdout),
		Err(_) => SignIn::Unknown,
	}
}

/// An old `gh` has no `--json` and says nothing here.
fn read_github_status(answer: &[u8]) -> SignIn {
	let Ok(status) = serde_json::from_slice::<Value>(answer) else {
		return SignIn::Unknown;
	};
	let Some(hosts) = status["hosts"].as_object() else {
		return SignIn::Unknown;
	};
	let signed_in = hosts
		.values()
		.filter_map(Value::as_array)
		.flatten()
		.any(|account| account["active"] == true && account["state"] == "success");
	if signed_in {
		SignIn::In { plan: None }
	} else {
		SignIn::Out
	}
}

/// A program that waits for the person to finish in the browser. Dropping it stops it.
pub(crate) struct SigningIn {
	child: Arc<Mutex<Child>>,
	stopped: Arc<AtomicBool>,
}

impl Drop for SigningIn {
	fn drop(&mut self) {
		self.stopped.store(true, Ordering::Relaxed);
		if let Ok(mut child) = self.child.lock() {
			agent::stop_group(&mut child);
			child.kill().ok();
		}
	}
}

impl State {
	pub(crate) fn connect(&mut self, service: Service) {
		if self.store.is_none() {
			return;
		}
		self.stop_connecting();
		self.change_computer(|computer| {
			computer.signing_in = Some(Signing {
				service,
				code: None,
			});
		});
		self.work(
			"sign-in",
			move || {
				let program = service.program()?;
				start(&program, service.sign_in())
			},
			move |state, child| state.follow_sign_in(service, child),
		);
	}

	fn follow_sign_in(&mut self, service: Service, child: Option<Child>) {
		let wanted = self
			.data
			.computer
			.signing_in
			.as_ref()
			.is_some_and(|signing| signing.service == service);
		let Some(mut child) = child else {
			if wanted {
				self.end_sign_in(service, false);
			}
			return;
		};
		if !wanted || self.looks.signing_in.is_some() {
			agent::stop_group(&mut child);
			child.kill().ok();
			thread::spawn(move || child.wait());
			return;
		}
		for pipe in [
			child
				.stdout
				.take()
				.map(|pipe| Box::new(pipe) as Box<dyn Read + Send>),
			child
				.stderr
				.take()
				.map(|pipe| Box::new(pipe) as Box<dyn Read + Send>),
		] {
			let (Some(pipe), back) = (pipe, self.back()) else {
				continue;
			};
			thread::spawn(move || {
				for line in BufReader::new(pipe).lines().map_while(Result::ok) {
					if let Some(code) = device_code(&line) {
						back.apply(move |state| state.show_code(service, code));
					}
				}
			});
		}
		let child = Arc::new(Mutex::new(child));
		let stopped = Arc::new(AtomicBool::new(false));
		self.looks.signing_in = Some(SigningIn {
			child: child.clone(),
			stopped: stopped.clone(),
		});
		self.work(
			"sign-in",
			move || {
				let worked = wait(&child, PATIENCE);
				(worked, stopped.load(Ordering::Relaxed))
			},
			move |state, (worked, stopped)| {
				// Who stopped it has already said so, and there can be another one by now.
				if !stopped {
					state.end_sign_in(service, worked);
				}
			},
		);
	}

	fn show_code(&mut self, service: Service, code: String) {
		self.change_computer(|computer| {
			if let Some(signing) = &mut computer.signing_in
				&& signing.service == service
			{
				signing.code = Some(code);
			}
		});
	}

	fn end_sign_in(&mut self, service: Service, worked: bool) {
		self.stop_connecting();
		if !worked {
			self.tell(Update::Failed(ComputerFailure::SignIn(service).into()));
		}
		self.look_again();
	}

	pub(crate) fn stop_connecting(&mut self) {
		self.looks.signing_in = None;
		self.change_computer(|computer| computer.signing_in = None);
	}

	pub(crate) fn disconnect(&mut self, service: Service) {
		if self.store.is_none() {
			self.change_computer(|computer| {
				computer
					.accounts
					.retain(|account| account.service != service);
			});
			return;
		}
		self.work(
			"sign-out",
			move || {
				let Some(program) = service.program() else {
					return false;
				};
				let mut command = agent::ask(&program);
				command.args(service.sign_out());
				agent::run(&mut command, ANSWER).is_ok_and(|output| output.status.success())
			},
			move |state, worked| {
				if !worked {
					state.tell(Update::Failed(ComputerFailure::SignOut(service).into()));
				}
				state.look_again();
			},
		);
	}
}

fn start(program: &Path, arguments: &[&str]) -> Option<Child> {
	agent::ask(program)
		.args(arguments)
		// Closed, the one of Claude would give up instead of waiting for the browser.
		.stdin(Stdio::piped())
		.stdout(Stdio::piped())
		.stderr(Stdio::piped())
		.process_group(0)
		.spawn()
		.ok()
}

/// Whether it ended well. It is stopped when the person takes too long.
fn wait(child: &Mutex<Child>, patience: Duration) -> bool {
	let end = Instant::now() + patience;
	loop {
		// Not held while it waits, or nobody could stop it.
		let Ok(mut child) = child.lock() else {
			return false;
		};
		match child.try_wait() {
			Ok(Some(status)) => return status.success(),
			Ok(None) if Instant::now() < end => {}
			_ => {
				agent::stop_group(&mut child);
				child.kill().ok();
				child.wait().ok();
				return false;
			}
		}
		drop(child);
		thread::sleep(Duration::from_millis(100));
	}
}

/// GitHub asks for a code that its program writes: `one-time code: AB12-CD34`.
fn device_code(line: &str) -> Option<String> {
	let half = |text: &str| {
		text.len() == 4
			&& text
				.bytes()
				.all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
	};
	line.split_whitespace()
		.find(|word| {
			word.split_once('-')
				.is_some_and(|(one, two)| half(one) && half(two))
		})
		.map(str::to_owned)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn reads_whether_github_has_somebody() {
		let status = |answer: &str| read_github_status(answer.as_bytes());
		let host = |account: &str| format!(r#"{{"hosts":{{"github.com":[{account}]}}}}"#);
		let account = r#"{"state":"success","active":true,"login":"someone"}"#;
		assert_eq!(status(&host(account)), SignIn::In { plan: None });
		let expired = r#"{"state":"error","active":true,"login":"someone"}"#;
		assert_eq!(status(&host(expired)), SignIn::Out);
		assert_eq!(status(r#"{"hosts":{}}"#), SignIn::Out);
		assert_eq!(status("unknown flag: --json"), SignIn::Unknown);
	}

	#[test]
	fn finds_the_code_to_write_in_the_browser() {
		let code = |line| device_code(line);
		assert_eq!(
			code("! First copy your one-time code: AB12-CD34").as_deref(),
			Some("AB12-CD34")
		);
		assert_eq!(code("Open this URL: https://github.com/login/device"), None);
		assert_eq!(code("a one-time code of sign-in"), None);
	}

	#[test]
	fn waits_for_the_end_and_stops_what_takes_too_long() {
		let run = |line: &str, patience| {
			let child = start(Path::new("/bin/sh"), &["-c", line]).unwrap();
			wait(&Mutex::new(child), patience)
		};
		assert!(run("exit 0", PATIENCE));
		assert!(!run("exit 1", PATIENCE));
		let began = Instant::now();
		assert!(!run("sleep 30", Duration::from_millis(50)));
		assert!(began.elapsed() < Duration::from_secs(5));
	}

	#[test]
	fn forgetting_a_sign_in_stops_its_program() {
		let child = start(Path::new("/bin/sh"), &["-c", "sleep 30"]).unwrap();
		let child = Arc::new(Mutex::new(child));
		drop(SigningIn {
			child: child.clone(),
			stopped: Arc::default(),
		});
		let began = Instant::now();
		assert!(!wait(&child, PATIENCE));
		assert!(began.elapsed() < Duration::from_secs(5));
	}
}
