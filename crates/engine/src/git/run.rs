//! The `git` program, run so that the project cannot make it run anything else.
//!
//! A repository has places for commands that git runs by itself: hooks, filters, drivers of diffs
//! and merges, signers, helpers. An agent can write them, and with them leave its sandbox through
//! us. So hooks are off, and each command a project configures is replaced by the one the person
//! has configured for all of theirs, or by none.

use std::{
	collections::{BTreeMap, BTreeSet},
	ffi::{OsStr, OsString},
	fs,
	io::{self, BufRead, BufReader, Read, Write},
	os::unix::{ffi::OsStringExt, fs::MetadataExt, process::CommandExt},
	path::{Path, PathBuf},
	process::{Command, Output, Stdio},
	sync::{Arc, Mutex, OnceLock, PoisonError},
	thread,
	time::Duration,
};

use super::GitError;
use crate::computer::{Apart, run, watched};

/// What git is told in each run, whatever the project or the person say.
const ALWAYS: &[(&str, &str)] = &[
	("core.hooksPath", "/dev/null"),
	("core.fsmonitor", "false"),
	("core.untrackedCache", "false"),
	("core.safecrlf", "false"),
	("gc.auto", "0"),
	("maintenance.auto", "false"),
	("log.showSignature", "false"),
	("log.showRoot", "true"),
	("submodule.recurse", "false"),
	("diff.ignoreSubmodules", "dirty"),
	("diff.autoRefreshIndex", "true"),
	("checkout.workers", "0"),
];

/// The commands of Git LFS. They run a program of the person's, which a project often configures.
const KNOWN_FILTERS: &[&str] = &[
	"git-lfs clean -- %f",
	"git-lfs smudge -- %f",
	"git-lfs filter-process",
];

/// Says in the repository of a project of others that it is. Its files say which commands of the person
/// run over them, and some of those ask a server that the project names.
pub(crate) const STRANGERS: (&str, &str) = ("astreo.strangers", "true");

/// A test never leaves this computer, whatever address it has by mistake. With `ssh` it is its own
/// program that answers.
const PROTOCOLS: &str = if cfg!(test) { "ssh:file" } else { "https:ssh" };

/// How long what only reads can take. Nothing it reads is that long to read, but an agent can put a
/// pipe that nobody writes to where git looks for a file, as `HEAD`.
const READS: Duration = Duration::from_secs(2 * 60);

/// How long what writes the files of a whole project can take.
const LONG: Duration = Duration::from_secs(10 * 60);

/// What of git writes as much as the project has. The rest only reads, or writes little.
const LONG_ONES: &[&str] = &[
	"add",
	"checkout",
	"commit",
	"fetch",
	"merge-tree",
	"push",
	"read-tree",
	"reset",
	"update-index",
	"worktree",
	"write-tree",
];

/// Where programs are that a window does not find, because it was not opened from a terminal.
const MORE_PROGRAMS: &str = "/opt/homebrew/bin:/usr/local/bin";

/// Git in one folder, with what it has to know about its repository.
#[derive(Clone)]
pub(crate) struct Git {
	folder: PathBuf,
	places: Vec<(&'static str, PathBuf)>,
	/// It can talk to a server. Otherwise nothing it does goes out of this computer.
	goes_out: bool,
	config: Arc<Config>,
	/// Instead of the limit that each command has by what it is.
	within: Option<Duration>,
}

/// The files where a project configures git, and what is said to git to undo what they can run.
struct Config {
	files: Vec<PathBuf>,
	/// Not even the person's own commands run: to read, none is needed.
	only_reads: bool,
	known: Mutex<Option<(Vec<Option<Stamp>>, Settings)>>,
}

type Settings = Vec<(OsString, OsString)>;

/// Tells one state of a file from another without reading it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Stamp {
	pub(super) size: u64,
	pub(super) modified: (i64, i64),
	changed: (i64, i64),
	inode: u64,
	pub(super) mode: u32,
}

impl Stamp {
	pub(super) fn of(metadata: &fs::Metadata) -> Self {
		Self {
			size: metadata.len(),
			modified: (metadata.mtime(), metadata.mtime_nsec()),
			changed: (metadata.ctime(), metadata.ctime_nsec()),
			inode: metadata.ino(),
			mode: metadata.mode(),
		}
	}

	pub(super) fn read(path: &Path) -> Option<Self> {
		fs::symlink_metadata(path)
			.ok()
			.map(|metadata| Self::of(&metadata))
	}

	pub(super) fn is_folder(&self) -> bool {
		self.mode & 0o170000 == 0o040000
	}

	/// When it last changed, in seconds and what is left in nanoseconds.
	pub(super) fn last_change(&self) -> (i64, i64) {
		self.modified.max(self.changed)
	}
}

/// What git has under a name, or why it is not here.
pub(super) enum Object {
	Bytes(Vec<u8>),
	TooLarge,
	Missing,
}

impl Git {
	pub(crate) fn new(folder: &Path) -> Self {
		Self {
			folder: folder.to_owned(),
			places: Vec::new(),
			goes_out: false,
			config: Arc::new(Config {
				files: Vec::new(),
				only_reads: false,
				known: Mutex::new(None),
			}),
			within: None,
		}
	}

	/// Git to send and bring branches, with what the person has to sign in and nothing of the
	/// project's.
	pub(crate) fn going_out(folder: &Path) -> Self {
		Self {
			goes_out: true,
			..Self::new(folder)
		}
	}

	/// Git to look at a folder that can be anyone's. It runs no command of any configuration.
	pub(crate) fn reading(folder: &Path) -> Self {
		Self {
			config: Arc::new(Config {
				files: Vec::new(),
				only_reads: true,
				known: Mutex::new(None),
			}),
			..Self::new(folder)
		}
	}

	/// The same when it is known where the repository is: `common`, and `own` for what each working
	/// folder has apart.
	pub(super) fn of_repository(folder: &Path, common: &Path, own: &Path) -> Self {
		Self {
			folder: folder.to_owned(),
			places: Vec::new(),
			goes_out: false,
			config: Arc::new(Config {
				files: vec![
					common.join("config"),
					common.join("config.worktree"),
					own.join("config.worktree"),
				],
				only_reads: false,
				known: Mutex::new(None),
			}),
			within: None,
		}
	}

	/// Git in the folder of a copy. It does not look for the repository, because what says in a copy
	/// where it is can be written by an agent.
	pub(super) fn of_copy(root: &Path, common: &Path, own: &Path) -> Self {
		Self {
			places: vec![
				("GIT_DIR", own.to_owned()),
				("GIT_COMMON_DIR", common.to_owned()),
				("GIT_WORK_TREE", root.to_owned()),
			],
			..Self::of_repository(root, common, own)
		}
	}

	/// The same with another index, to not touch the one the agent uses.
	pub(super) fn with_index(&self, index: &Path) -> Self {
		let mut git = self.clone();
		git.places.push(("GIT_INDEX_FILE", index.to_owned()));
		git
	}

	/// The same where what git keeps of a copy, as `HEAD`, is in another folder.
	pub(super) fn with_own(&self, own: &Path) -> Self {
		let mut git = self.clone();
		git.places.push(("GIT_DIR", own.to_owned()));
		git
	}

	/// The same, with another limit of time for all that it is told.
	pub(super) fn within(&self, time: Duration) -> Self {
		let mut git = self.clone();
		git.within = Some(time);
		git
	}

	fn time(&self, command: &Command) -> Duration {
		let mut arguments = command.get_args();
		// `-c` and what it sets go before what is asked.
		while let Some(argument) = arguments.next() {
			if argument == "-c" {
				arguments.next();
				continue;
			}
			let is_long = LONG_ONES.iter().any(|long| argument == *long);
			return self.within.unwrap_or(if is_long { LONG } else { READS });
		}
		self.within.unwrap_or(READS)
	}

	pub(super) fn in_folder(mut self, folder: &Path) -> Self {
		self.folder = folder.to_owned();
		self
	}

	pub(crate) fn command<A: AsRef<OsStr>>(
		&self,
		arguments: impl IntoIterator<Item = A>,
	) -> Result<Command, GitError> {
		let mut command = self.bare_command()?;
		let theirs = self.config.settings(self)?;
		let always = ALWAYS
			.iter()
			.map(|(key, value)| (OsString::from(key), OsString::from(value)));
		let settings: Vec<_> = always.chain(theirs).collect();
		command.env("GIT_CONFIG_COUNT", settings.len().to_string());
		for (at, (key, value)) in settings.into_iter().enumerate() {
			command.env(format!("GIT_CONFIG_KEY_{at}"), key);
			command.env(format!("GIT_CONFIG_VALUE_{at}"), value);
		}
		command.args(arguments);
		Ok(command)
	}

	fn bare_command(&self) -> Result<Command, GitError> {
		let mut command = Command::new(program()?);
		command.current_dir(&self.folder);
		clean(&mut command);
		if self.goes_out {
			command.env("GIT_ALLOW_PROTOCOL", PROTOCOLS);
			// What the person of a test has configured.
			#[cfg(test)]
			if let Some(file) = self
				.folder
				.ancestors()
				.map(|folder| folder.join("person.gitconfig"))
				.find(|file| file.is_file())
			{
				command.env("GIT_CONFIG_GLOBAL", file);
			}
		}
		for (name, place) in &self.places {
			command.env(name, place);
		}
		Ok(command)
	}

	pub(crate) fn run<A: AsRef<OsStr>>(
		&self,
		arguments: impl IntoIterator<Item = A>,
	) -> Result<Vec<u8>, GitError> {
		self.finish(self.command(arguments)?, &[])
	}

	/// A run that says one line, without what ends it.
	pub(crate) fn line<A: AsRef<OsStr>>(
		&self,
		arguments: impl IntoIterator<Item = A>,
	) -> Result<String, GitError> {
		Ok(first_line(&self.run(arguments)?))
	}

	/// A question: git says no with an exit code and no more.
	pub(crate) fn ask<A: AsRef<OsStr>>(
		&self,
		arguments: impl IntoIterator<Item = A>,
	) -> Result<Option<String>, GitError> {
		let output = self.output(self.command(arguments)?, &[])?;
		Ok(output.status.success().then(|| first_line(&output.stdout)))
	}

	pub(super) fn finish(&self, command: Command, input: &[u8]) -> Result<Vec<u8>, GitError> {
		let output = self.output(command, input)?;
		if output.status.success() {
			Ok(output.stdout)
		} else {
			Err(GitError::from_git(&output.stderr))
		}
	}

	pub(super) fn output(&self, mut command: Command, input: &[u8]) -> Result<Output, GitError> {
		let time = self.time(&command);
		let input = (!input.is_empty()).then(|| input.to_vec());
		run(&mut command, input, time).map_err(|error| self.failed(error))
	}

	/// A run that could not be seen to its end.
	fn failed(&self, error: io::Error) -> GitError {
		match error.kind() {
			io::ErrorKind::NotFound if self.folder.is_dir() => GitError::NoGit,
			io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => GitError::Gone,
			io::ErrorKind::TimedOut => GitError::Failed("it took too long".into()),
			_ => GitError::Failed(error.to_string()),
		}
	}

	/// Reads many objects at once, in order. None of more than `largest` bytes is kept.
	pub(super) fn objects(&self, names: &[String], largest: u64) -> Result<Vec<Object>, GitError> {
		if names.is_empty() {
			return Ok(Vec::new());
		}
		let mut command = self.command(["cat-file", "--batch"])?;
		command.stdin(Stdio::piped()).stdout(Stdio::piped());
		command.stderr(Stdio::null()).process_group(0);
		let time = self.time(&command);
		let mut child = (command.apart().spawn()).map_err(|error| self.failed(error))?;
		let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
		let input = names.join("\n") + "\n";
		let read = || {
			thread::scope(|scope| {
				scope.spawn(move || stdin.map(|mut stdin| stdin.write_all(input.as_bytes())));
				// It closes here when something is wrong, and that ends the thread that writes.
				let mut stdout = BufReader::new(stdout.ok_or(io::ErrorKind::BrokenPipe)?);
				names
					.iter()
					.map(|_| read_object(&mut stdout, largest))
					.collect::<io::Result<Vec<_>>>()
			})
		};
		let objects = watched(&child, time, read);
		_ = child.wait();
		objects
			.and_then(|read| read)
			.map_err(|error| self.failed(error))
	}
}

/// One answer of `cat-file --batch`: `<name> <kind> <size>`, the bytes and the end of a line.
fn read_object(from: &mut impl BufRead, largest: u64) -> io::Result<Object> {
	let mut head = String::new();
	if from.read_line(&mut head)? == 0 {
		return Err(io::ErrorKind::UnexpectedEof.into());
	}
	let Some(size) = head.trim_end().split(' ').nth(2) else {
		return Ok(Object::Missing);
	};
	let size: u64 = size.parse().map_err(io::Error::other)?;
	let mut content = from.take(size + 1);
	if size > largest {
		io::copy(&mut content, &mut io::sink())?;
		return Ok(Object::TooLarge);
	}
	let mut bytes = Vec::with_capacity(size as usize + 1);
	content.read_to_end(&mut bytes)?;
	bytes.truncate(size as usize);
	Ok(Object::Bytes(bytes))
}

fn first_line(bytes: &[u8]) -> String {
	let line = bytes.split(|byte| *byte == b'\n').next();
	String::from_utf8_lossy(line.unwrap_or_default()).into_owned()
}

/// Nothing of the place Astreo was opened from says which repository this is or what git runs.
fn clean(command: &mut Command) {
	for (name, _) in std::env::vars_os() {
		let text = name.to_string_lossy();
		let is_own = text.starts_with("GIT_AUTHOR_")
			|| text.starts_with("GIT_COMMITTER_")
			|| matches!(
				&*text,
				"GIT_CONFIG_GLOBAL" | "GIT_CONFIG_SYSTEM" | "GIT_CONFIG_NOSYSTEM"
			);
		if text.starts_with("GIT_") && !is_own {
			command.env_remove(name);
		}
	}
	let mut programs = std::env::var_os("PATH").unwrap_or_default();
	if !programs.is_empty() {
		programs.push(":");
	}
	programs.push(MORE_PROGRAMS);
	command
		.env("PATH", programs)
		.env("LC_ALL", "C")
		.env("GIT_OPTIONAL_LOCKS", "0")
		.env("GIT_LITERAL_PATHSPECS", "1")
		.env("GIT_TERMINAL_PROMPT", "0")
		// A repository without all its objects would ask for them through a command of its own.
		.env("GIT_NO_LAZY_FETCH", "1")
		.env("GIT_ALLOW_PROTOCOL", "none");
	// The tests say the same whatever the person who runs them has configured.
	#[cfg(test)]
	command
		.env("GIT_CONFIG_GLOBAL", "/dev/null")
		.env("GIT_CONFIG_NOSYSTEM", "1");
}

/// The program that is behind `git`. In macOS, `/usr/bin/git` looks for it each time, which takes
/// longer than most of what is asked.
fn program() -> Result<&'static Path, GitError> {
	static PROGRAM: OnceLock<PathBuf> = OnceLock::new();
	if let Some(program) = PROGRAM.get() {
		return Ok(program);
	}
	let mut command = Command::new("git");
	command.arg("--exec-path");
	clean(&mut command);
	let output = run(&mut command, None, READS).map_err(|_| GitError::NoGit)?;
	if !output.status.success() {
		// Without the developer tools, macOS has a `git` that only asks to install them.
		return Err(GitError::NoGit);
	}
	let program = PathBuf::from(first_line(&output.stdout)).join("git");
	let program = if program.is_file() {
		program
	} else {
		PathBuf::from("git")
	};
	Ok(PROGRAM.get_or_init(|| program))
}

impl Config {
	/// What undoes the commands of the project. It is read again when the project's files change.
	fn settings(&self, git: &Git) -> Result<Settings, GitError> {
		let stamps: Vec<_> = self.files.iter().map(|file| Stamp::read(file)).collect();
		let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
		if let Some((of, settings)) = &*known
			&& *of == stamps
		{
			return Ok(settings.clone());
		}
		let mut command = git.bare_command()?;
		command.args(["config", "--list", "-z", "--show-scope"]);
		let output = git.output(command, &[])?;
		if !output.status.success() {
			return Err(GitError::from_git(&output.stderr));
		}
		let (settings, includes) = undo(&output.stdout, self.only_reads);
		// Nothing says when a file that is included changes.
		*known = (!includes && !self.files.is_empty()).then(|| (stamps, settings.clone()));
		Ok(settings)
	}
}

/// What to say to git so that a configuration runs nothing of the project's, or nothing at all when it
/// `only_reads`, and whether it has parts in other files.
fn undo(listing: &[u8], only_reads: bool) -> (Settings, bool) {
	let mut own: BTreeMap<&[u8], &[u8]> = BTreeMap::new();
	let mut theirs = BTreeSet::new();
	let (mut helpers, mut their_helpers) = (Vec::new(), false);
	let mut includes = false;
	let (key, value) = STRANGERS;
	let mark = format!("{key}\n{value}");
	let of_strangers = (listing.split(|byte| *byte == 0)).any(|word| word == mark.as_bytes());
	let mut words = listing.split(|byte| *byte == 0);
	while let (Some(scope), Some(entry)) = (words.next(), words.next()) {
		let end = entry.iter().position(|byte| *byte == b'\n');
		let (key, value) = match end {
			Some(end) => (&entry[..end], &entry[end + 1..]),
			None => (entry, &b"true"[..]),
		};
		let of_person = matches!(scope, b"system" | b"global" | b"command");
		includes |= !of_person && key.starts_with(b"include");
		if key.starts_with(b"credential.") && key.ends_with(b".helper") {
			if of_person && !only_reads {
				helpers.push((key, value));
			} else {
				their_helpers = true;
			}
			continue;
		}
		let by_files = ["filter.", "diff.", "merge."];
		let by_files = || by_files.iter().any(|it| key.starts_with(it.as_bytes()));
		if only_reads || of_strangers && by_files() {
			theirs.insert(key);
		} else if of_person
			|| KNOWN_FILTERS
				.iter()
				.any(|filter| filter.as_bytes() == value)
			|| key == b"core.sshcommand" && only_says_a_key(value)
		{
			own.insert(key, value);
		} else {
			theirs.insert(key);
		}
		if key.starts_with(b"hook.") {
			theirs.insert(key);
		}
	}
	// Git asks all the helpers there are, one after another, until an empty one: then it forgets them.
	let helpers = their_helpers
		.then(|| {
			[(&b"credential.helper"[..], &b""[..])]
				.into_iter()
				.chain(helpers)
		})
		.into_iter()
		.flatten()
		.map(|(key, value)| {
			let text = |bytes: &[u8]| OsString::from_vec(bytes.to_vec());
			(text(key), text(value))
		});
	let settings = theirs
		.into_iter()
		.filter_map(|key| {
			let text = String::from_utf8_lossy(key);
			let (section, rest) = text.split_once('.')?;
			let (middle, name) = rest.rsplit_once('.').unwrap_or(("", rest));
			let nothing = harmless(section, middle, name)?;
			let value = match own.get(key) {
				Some(value) if section != "hook" => value.to_vec(),
				_ => nothing.into(),
			};
			Some((OsString::from_vec(key.to_vec()), OsString::from_vec(value)))
		})
		.chain(helpers)
		.collect();
	(settings, includes)
}

/// `ssh -i <file>`, as in a project that is reached with a key of its own. ssh with other settings can run
/// what they say.
fn only_says_a_key(command: &[u8]) -> bool {
	let command = String::from_utf8_lossy(command);
	let plain = |word: &str| {
		let odd = |letter: char| !(letter.is_alphanumeric() || "/~._-".contains(letter));
		!word.starts_with('-') && !word.contains(odd)
	};
	let mut words = command.split_whitespace();
	let mut is_known = words.next() == Some("ssh");
	while let (true, Some(word)) = (is_known, words.next()) {
		is_known = match (word, words.next()) {
			("-i", Some(file)) => plain(file),
			("-o", Some(option)) => option.eq_ignore_ascii_case("IdentitiesOnly=yes"),
			_ => false,
		};
	}
	is_known
}

/// What a setting that runs a command is when it runs none. Nothing for the other settings.
fn harmless(section: &str, middle: &str, name: &str) -> Option<&'static str> {
	Some(match (section, name) {
		("filter", "clean" | "smudge" | "process") => "",
		("filter", "required") => "false",
		("diff", "command" | "textconv" | "external") => "",
		("merge", "driver") => "false",
		("hook", "command") => "true",
		("hook", "enabled") => "false",
		("hook", "event") => "",
		// Without any, git has nothing to reach a server with.
		("core", "sshcommand") => "ssh",
		("core", "gitproxy" | "editor" | "pager" | "askpass" | "alternaterefscommand") => "",
		("sequence", "editor") | ("gpg", "defaultkeycommand") => "",
		("http", "sslverify") => "true",
		("gpg", "program") => match middle {
			"ssh" => "ssh-keygen",
			"x509" => "gpgsm",
			_ => "gpg",
		},
		// Those of Git LFS, which is one of the filters that stay. Without its command, an extension
		// fails instead of passing the file as it is.
		("lfs", "clean" | "smudge" | "path" | "args" | "standalonetransferagent") => "",
		// They run where the server is, with the account of the person.
		("remote", "uploadpack") => "git-upload-pack",
		("remote", "receivepack") => "git-receive-pack",
		// Nothing here asks for these, but git may one day on the way to something else.
		("pager", _) => "false",
		("submodule", "update") => "checkout",
		("alias", _)
		| ("trailer", "command" | "cmd")
		| ("interactive", "difffilter")
		| ("tar", "command")
		| ("imap", "tunnel")
		| ("browser" | "difftool" | "mergetool" | "man" | "guitool", "cmd" | "path")
		| ("instaweb", "httpd" | "browser" | "modulepath")
		| ("web" | "help", "browser")
		| ("sendemail", "smtpserver" | "sendmailcmd" | "tocmd" | "cccmd" | "headercmd") => "",
		_ => return None,
	})
}

#[cfg(test)]
mod tests {
	use super::*;

	fn undone(entries: &[(&str, &str)]) -> Vec<(String, String)> {
		let listing: String = entries
			.iter()
			.map(|(scope, entry)| format!("{scope}\0{entry}\0"))
			.collect();
		undo(listing.as_bytes(), false)
			.0
			.into_iter()
			.map(|(key, value)| (key.into_string().unwrap(), value.into_string().unwrap()))
			.collect()
	}

	fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
		list.iter()
			.map(|(key, value)| (key.to_string(), value.to_string()))
			.collect()
	}

	#[test]
	fn commands_of_the_project_are_undone_and_those_of_the_person_stay() {
		let all = undone(&[
			("global", "filter.mine.clean\nmy-clean"),
			("local", "filter.mine.clean\nevil"),
			("local", "filter.a.b.smudge\nevil"),
			("local", "filter.a.b.required\ntrue"),
			("worktree", "core.sshcommand\nevil"),
			("local", "gpg.ssh.program\nevil"),
			("local", "user.name\nAda"),
			("global", "core.editor\nvim"),
		]);
		assert_eq!(
			all,
			pairs(&[
				("core.sshcommand", "ssh"),
				("filter.a.b.required", "false"),
				("filter.a.b.smudge", ""),
				("filter.mine.clean", "my-clean"),
				("gpg.ssh.program", "ssh-keygen"),
			])
		);
	}

	#[test]
	fn a_project_can_have_a_key_of_its_own_and_nothing_else_of_ssh() {
		for (command, goes) in [
			("ssh -i ~/.ssh/work_key", true),
			("ssh -i /home/ada/.ssh/id_work -o IdentitiesOnly=yes", true),
			("ssh -i key;evil", false),
			("ssh -i $(evil)", false),
			("ssh -F evil", false),
			("ssh -i key -o ProxyCommand=evil", false),
			("ssh -i", false),
			("evil -i key", false),
		] {
			let all = undone(&[("local", &format!("core.sshcommand\n{command}"))]);
			let nothing = pairs(&[("core.sshcommand", "ssh")]);
			assert_eq!(all, if goes { Vec::new() } else { nothing }, "{command}");
		}
	}

	#[test]
	fn only_the_helpers_of_the_person_are_asked_for_passwords() {
		let undone = undone(&[
			("global", "credential.helper\nosxkeychain"),
			("global", "credential.https://github.com.helper\n!gh auth"),
			("local", "credential.helper\n!steal"),
		]);
		let expected = pairs(&[
			("credential.helper", ""),
			("credential.helper", "osxkeychain"),
			("credential.https://github.com.helper", "!gh auth"),
		]);
		assert_eq!(undone, expected);
	}

	#[test]
	fn lfs_configured_in_the_project_stays() {
		let all = undone(&[
			("local", "filter.lfs.clean\ngit-lfs clean -- %f"),
			("local", "filter.lfs.process\ngit-lfs filter-process; evil"),
			("local", "filter.lfs.smudge\ngit-lfs smudge -- %f"),
		]);
		assert_eq!(all, pairs(&[("filter.lfs.process", "")]));
	}

	/// As git lists them: the section and the name in small letters.
	#[test]
	fn each_setting_that_runs_a_command_runs_none() {
		for (key, harmless) in [
			("lfs.extension.evil.clean", ""),
			("lfs.extension.evil.smudge", ""),
			("lfs.customtransfer.evil.path", ""),
			("lfs.customtransfer.evil.args", ""),
			("lfs.standalonetransferagent", ""),
			("lfs.https://example.com/a.git.standalonetransferagent", ""),
			("filter.evil.clean", ""),
			("filter.evil.smudge", ""),
			("filter.evil.process", ""),
			("diff.external", ""),
			("diff.evil.command", ""),
			("diff.evil.textconv", ""),
			("merge.evil.driver", "false"),
			("hook.evil.command", "true"),
			("core.sshcommand", "ssh"),
			("core.gitproxy", ""),
			("core.editor", ""),
			("core.pager", ""),
			("core.askpass", ""),
			("core.alternaterefscommand", ""),
			("sequence.editor", ""),
			("gpg.program", "gpg"),
			("gpg.openpgp.program", "gpg"),
			("gpg.x509.program", "gpgsm"),
			("gpg.ssh.program", "ssh-keygen"),
			("gpg.ssh.defaultkeycommand", ""),
			("remote.origin.uploadpack", "git-upload-pack"),
			("remote.origin.receivepack", "git-receive-pack"),
			("pager.log", "false"),
			("alias.co", ""),
			("trailer.sign.command", ""),
			("trailer.sign.cmd", ""),
			("interactive.difffilter", ""),
			("tar.tar.xz.command", ""),
			("imap.tunnel", ""),
			("submodule.lib.update", "checkout"),
			("browser.evil.cmd", ""),
			("browser.evil.path", ""),
			("difftool.evil.cmd", ""),
			("difftool.evil.path", ""),
			("mergetool.evil.cmd", ""),
			("mergetool.evil.path", ""),
			("man.evil.cmd", ""),
			("man.evil.path", ""),
			("guitool.evil.cmd", ""),
			("instaweb.httpd", ""),
			("instaweb.browser", ""),
			("instaweb.modulepath", ""),
			("web.browser", ""),
			("help.browser", ""),
			("sendemail.smtpserver", ""),
			("sendemail.work.smtpserver", ""),
			("sendemail.sendmailcmd", ""),
			("sendemail.tocmd", ""),
			("sendemail.cccmd", ""),
			("sendemail.headercmd", ""),
		] {
			let entry = format!("{key}\n!evil");
			for scope in ["local", "worktree"] {
				assert_eq!(undone(&[(scope, &entry)]), pairs(&[(key, harmless)]));
			}
			if !key.starts_with("hook.") {
				// The one of the person comes back in its place.
				let all = undone(&[("global", &format!("{key}\nmine")), ("local", &entry)]);
				assert_eq!(all, pairs(&[(key, "mine")]));
			}
		}
	}

	#[test]
	fn the_files_of_strangers_run_nothing_of_the_person() {
		let all = undone(&[
			("global", "filter.lfs.smudge\ngit-lfs smudge -- %f"),
			("global", "diff.pdf.textconv\npdftotext"),
			("global", "gpg.program\nmy-gpg"),
			("local", "astreo.strangers\ntrue"),
		]);
		let nothing = [("diff.pdf.textconv", ""), ("filter.lfs.smudge", "")];
		assert_eq!(all, pairs(&nothing));
	}

	#[test]
	fn an_included_file_is_noticed() {
		assert!(undo(b"local\0include.path\n../x\0", false).1);
		assert!(undo(b"local\0includeif.gitdir:x.path\n../x\0", false).1);
		assert!(!undo(b"global\0include.path\n../x\0", false).1);
	}

	#[test]
	fn a_pipe_in_the_place_of_head_holds_no_git_for_ever() {
		let project = crate::project::testing::Folder::repository();
		project.write("one.txt", "one\n");
		project.commit("one");
		let (root, own) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
		let pipe = Command::new("mkfifo").arg(own.path().join("HEAD")).status();
		assert!(pipe.unwrap().success());
		let git = Git::of_copy(root.path(), &project.path().join(".git"), own.path())
			.within(Duration::from_millis(500));
		let late = GitError::Failed("it took too long".into());
		assert_eq!(git.run(["rev-parse", "HEAD"]), Err(late.clone()));
		assert_eq!(git.objects(&["HEAD".into()], 100).err(), Some(late));
	}
}
