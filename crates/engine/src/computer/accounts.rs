//! Who is signed in, asked to the program of each service. Astreo never sees a password or a key:
//! of what a program answers, only whether there is somebody and what they pay is kept.

use std::{
	io::{BufRead, BufReader, Read},
	os::unix::process::CommandExt,
	path::{Path, PathBuf},
	process::Stdio,
	sync::{
		Arc,
		atomic::{AtomicBool, Ordering},
	},
	thread,
	time::Duration,
};

use serde_json::Value;

use super::{
	Account, Apart, ComputerFailure, Other, Program, ProgramTrouble, Service, Signing, run,
};
use crate::{
	Agent, Update,
	agent::{self, FindError, SignIn},
	engine::State,
};

const ANSWER: Duration = Duration::from_secs(10);
/// Signing in is done in the browser, by a person.
const PATIENCE: Duration = Duration::from_secs(15 * 60);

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

	/// The one the tasks use, which is only of Astreo. There is none for GitHub: that one is the
	/// person's, as their `gh` has it.
	fn account(self, data: &Path) -> Option<agent::Account> {
		Some(agent::Account::of(self.agent()?, data))
	}
}

pub(super) fn look(data: &Path) -> (Vec<Account>, Vec<Other>, Vec<Program>) {
	// Each program takes a moment to answer, and they don't need each other.
	let found = thread::scope(|scope| {
		Service::ALL
			.map(|service| scope.spawn(move || ask(service, data)))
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
fn ask(service: Service, data: &Path) -> (Option<Program>, Option<SignIn>) {
	let Some(account) = service.account(data) else {
		let program = service.program();
		return (None, program.map(|program| github_status(&program)));
	};
	let program = |version, trouble| Program {
		agent: account.agent,
		version,
		trouble,
	};
	match agent::find(account.agent) {
		Ok(found) => {
			let sign_in = account.status(&found.program);
			(Some(program(Some(found.version), None)), Some(sign_in))
		}
		Err(FindError::TooOld { found, needed }) => {
			let trouble = ProgramTrouble::TooOld { needed };
			(Some(program(Some(found), Some(trouble))), None)
		}
		Err(FindError::Broken { .. }) => (Some(program(None, Some(ProgramTrouble::Broken))), None),
		Err(FindError::Missing | FindError::Unsupported) => (None, None),
	}
}

fn github_status(program: &Path) -> SignIn {
	let mut command = agent::ask(program);
	command.args([
		"auth",
		"status",
		"--hostname",
		"github.com",
		"--json",
		"hosts",
	]);
	match run(&mut command, None, ANSWER) {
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
pub(crate) struct SigningIn(Arc<AtomicBool>);

impl Drop for SigningIn {
	fn drop(&mut self) {
		self.0.store(true, Ordering::Relaxed);
	}
}

impl State {
	pub(crate) fn connect(&mut self, service: Service) {
		let Some(data) = self.data_folder() else {
			return;
		};
		self.stop_connecting();
		self.change_computer(|computer| {
			computer.signing_in = Some(Signing {
				service,
				code: None,
			});
		});
		let stop = Arc::new(AtomicBool::new(false));
		self.looks.signing_in = Some(SigningIn(stop.clone()));
		let back = self.back();
		self.work(
			"sign-in",
			move || {
				let sign_in = |program: PathBuf| match service.account(&data) {
					Some(account) => account.sign_in(&program, &stop).unwrap_or(false),
					None => sign_in_to_github(&program, &stop, move |code| {
						back.apply(move |state| state.show_code(service, code));
					}),
				};
				(service.program().is_some_and(sign_in), stop)
			},
			move |state, (worked, stop)| {
				// Who stopped it has already said so, and there can be another one by now.
				if !stop.load(Ordering::Relaxed) {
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
		} else if let Some(agent) = service.agent() {
			self.start_signed_out(agent);
		}
		self.look_again();
	}

	pub(crate) fn stop_connecting(&mut self) {
		self.looks.signing_in = None;
		self.change_computer(|computer| computer.signing_in = None);
	}

	pub(crate) fn disconnect(&mut self, service: Service) {
		let Some(data) = self.data_folder() else {
			self.change_computer(|computer| {
				computer
					.accounts
					.retain(|account| account.service != service);
			});
			return;
		};
		self.work(
			"sign-out",
			move || {
				let sign_out = |program: PathBuf| match service.account(&data) {
					Some(account) => account.sign_out(&program),
					None => sign_out_of_github(&program),
				};
				service.program().is_some_and(sign_out)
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

/// Tells the code to write in its page as soon as there is one. Its program opens the page only for
/// who has it in a terminal.
fn sign_in_to_github(
	program: &Path,
	stop: &AtomicBool,
	tell: impl Fn(String) + Clone + Send + 'static,
) -> bool {
	let mut command = agent::ask(program);
	command
		.args([
			"auth",
			"login",
			"--hostname",
			"github.com",
			"--git-protocol",
			"https",
			"--web",
			"--skip-ssh-key",
		])
		.stdin(Stdio::null())
		.stdout(Stdio::piped())
		.stderr(Stdio::piped())
		.process_group(0);
	let Ok(mut child) = command.apart().spawn() else {
		return false;
	};
	if let Some(out) = child.stdout.take() {
		read_code(out, tell.clone());
	}
	if let Some(err) = child.stderr.take() {
		read_code(err, tell);
	}
	agent::wait(child, stop, PATIENCE).unwrap_or(false)
}

fn sign_out_of_github(program: &Path) -> bool {
	let mut command = agent::ask(program);
	command.args(["auth", "logout", "--hostname", "github.com"]);
	run(&mut command, None, ANSWER).is_ok_and(|output| output.status.success())
}

/// Reads to the end, or the program would stop when nobody takes what it says.
fn read_code(from: impl Read + Send + 'static, tell: impl Fn(String) + Send + 'static) {
	thread::spawn(move || {
		for line in BufReader::new(from).lines().map_while(Result::ok) {
			if let Some(code) = device_code(&line) {
				tell(code);
			}
		}
	});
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
	use std::{fs, os::unix::fs::PermissionsExt, sync::mpsc, time::Instant};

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
	fn signs_in_to_github_with_the_code_it_gives() {
		let folder = tempfile::tempdir().unwrap();
		let gh = folder.path().join("gh");
		let sign_in = |script: &str, stop: bool| {
			fs::write(&gh, format!("#!/bin/sh\n{script}\n")).unwrap();
			fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).unwrap();
			let (tell, told) = mpsc::channel();
			let tell = move |code| _ = tell.send(code);
			let worked = sign_in_to_github(&gh, &AtomicBool::new(stop), tell);
			(worked, told.iter().next())
		};
		let code = Some("AB12-CD34".to_owned());
		let asks = "test \"$1 $2\" = 'auth login' && echo 'one-time code: AB12-CD34' >&2";
		assert_eq!(sign_in(asks, false), (true, code.clone()));
		assert_eq!(sign_in(&format!("{asks}; exit 1"), false), (false, code));
		let began = Instant::now();
		assert_eq!(sign_in("exec sleep 30", true), (false, None));
		assert!(began.elapsed() < Duration::from_secs(5));
	}
}
