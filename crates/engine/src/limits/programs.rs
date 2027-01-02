//! What the programs of a command line do to files, branches and other computers.

use std::path::{Path, PathBuf};

use super::{
	BranchUse, PathUse, Place, host, path,
	shell::{self, Call, Line, Word, given, name, options},
};

/// A line inside another inside another.
const DEEPEST: usize = 4;
/// How many of the words of a program that is not known are followed.
const MOST_GIVEN: usize = 24;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Trace {
	Command(Vec<Word>),
	/// A program that is not known, which can run what comes after it as another.
	Given(Vec<Word>),
	Path {
		does: PathUse,
		/// Nothing when it can't be known.
		path: Option<PathBuf>,
		/// It acts on something below the path and not on the path itself.
		below: bool,
	},
	/// Without a name when it can't be known.
	Branch {
		does: BranchUse,
		name: Option<String>,
	},
	Host {
		name: Option<String>,
		sends: bool,
	},
}

#[derive(Debug, Default)]
pub(crate) struct Traces {
	pub all: Vec<Trace>,
	/// What a program that is not known does if it runs what it is given, as `watch` and `script` do.
	pub maybe: Vec<Trace>,
	pub clear: bool,
	pub commits: bool,
}

pub(crate) fn traces(line: &Line, place: &Place) -> Traces {
	let mut tracer = Tracer {
		home: &place.home,
		branches: vec![place.branch.clone()],
		depth: 0,
		found: Traces {
			clear: line.clear,
			..Traces::default()
		},
	};
	for call in &line.calls {
		tracer.call(call);
	}
	tracer.found
}

/// What is looked for in the words of a program that is not known: the ones that change something, leave
/// the computer or show what a file has. Some others are left out because they are also words.
const EFFECTS: &[&str] = &[
	"base64", "cat", "chmod", "chown", "cp", "curl", "dd", "find", "gh", "git", "head", "ln",
	"mkdir", "mv", "nc", "rimraf", "rm", "rmdir", "rsync", "scp", "sed", "sftp", "shred", "ssh",
	"tail", "tar", "tee", "touch", "trash", "truncate", "unlink", "unzip", "wget",
];

/// They run what they are given in another computer, or in one inside this.
const ELSEWHERE: &[&str] = &[
	"adb",
	"ansible",
	"docker",
	"docker-compose",
	"fly",
	"flyctl",
	"gcloud",
	"heroku",
	"kubectl",
	"limactl",
	"multipass",
	"nerdctl",
	"oc",
	"podman",
	"vagrant",
	"wsl",
];

/// What changes this computer, and in another is not for the limits of this one.
const OF_A_COMPUTER: &[&str] = &["crontab", "doas", "launchctl", "sudo", "systemctl"];

/// They only read the files they are told, or the names they are given are not of programs to run.
const READ: &[&str] = &[
	"ava",
	"base64",
	"bat",
	"cat",
	"cmp",
	"code",
	"column",
	"comm",
	"ctest",
	"cursor",
	"cut",
	"cypress",
	"diff",
	"file",
	"fmt",
	"fold",
	"head",
	"hexdump",
	"jest",
	"join",
	"less",
	"md5",
	"md5sum",
	"mocha",
	"more",
	"nl",
	"od",
	"open",
	"paste",
	"phpunit",
	"playwright",
	"pytest",
	"rspec",
	"sha1sum",
	"sha256sum",
	"shasum",
	"strings",
	"tac",
	"tail",
	"tap",
	"tr",
	"vim",
	"vitest",
	"wc",
	"xdg-open",
	"xxd",
];

/// `npm install vercel` runs nothing of that name. What they do with the other words is not known.
const MANAGERS: &[&str] = &[
	"bun", "cargo", "composer", "conda", "deno", "dotnet", "flutter", "gem", "go", "mise", "mix",
	"npm", "pdm", "pip", "pip3", "pipenv", "pipx", "pnpm", "poetry", "swift", "uv", "yarn",
];
const WITH_NAMES: &[&str] = &[
	"add",
	"bench",
	"i",
	"info",
	"install",
	"link",
	"list",
	"ls",
	"nextest",
	"outdated",
	"remove",
	"rm",
	"run",
	"run-script",
	"search",
	"t",
	"test",
	"un",
	"uninstall",
	"unlink",
	"up",
	"update",
	"upgrade",
	"view",
	"why",
];

fn has_names(program: &str, args: &[Word]) -> bool {
	let words = positionals(
		args,
		&["-C", "-F", "--cwd", "--dir", "--filter", "--prefix"],
	);
	let first = match words.first() {
		Some(word) if word.is("workspace") => words.get(2),
		first => first,
	};
	MANAGERS.contains(&program)
		&& first.is_none_or(|first| {
			// With `run` these two also start what a library brings.
			let starts = first.is("run") && matches!(program, "bun" | "yarn");
			!starts && WITH_NAMES.contains(&first.text.as_str())
		})
}

/// Every command that comes with git. Any other can be an alias for something else.
const GIT: &[&str] = &[
	"add",
	"am",
	"annotate",
	"apply",
	"archive",
	"attr",
	"backfill",
	"bisect",
	"blame",
	"branch",
	"bugreport",
	"bundle",
	"cat-file",
	"check-attr",
	"check-ignore",
	"check-mailmap",
	"check-ref-format",
	"checkout",
	"checkout-index",
	"cherry",
	"cherry-pick",
	"citool",
	"clean",
	"clone",
	"column",
	"commit",
	"commit-graph",
	"commit-tree",
	"config",
	"count-objects",
	"credential",
	"describe",
	"diagnose",
	"diff",
	"diff-files",
	"diff-index",
	"diff-tree",
	"difftool",
	"fast-export",
	"fast-import",
	"fetch",
	"fetch-pack",
	"for-each-ref",
	"for-each-repo",
	"format-patch",
	"fsck",
	"gc",
	"get-tar-commit-id",
	"grep",
	"gui",
	"hash-object",
	"help",
	"hook",
	"index-pack",
	"init",
	"interpret-trailers",
	"last-modified",
	"lfs",
	"log",
	"ls-files",
	"ls-remote",
	"ls-tree",
	"mailinfo",
	"mailsplit",
	"maintenance",
	"merge",
	"merge-base",
	"merge-file",
	"merge-index",
	"merge-tree",
	"mergetool",
	"mktag",
	"mktree",
	"multi-pack-index",
	"mv",
	"name-rev",
	"notes",
	"pack-objects",
	"pack-redundant",
	"pack-refs",
	"patch-id",
	"prune",
	"pull",
	"push",
	"range-diff",
	"read-tree",
	"rebase",
	"reflog",
	"refs",
	"remote",
	"repack",
	"replace",
	"replay",
	"repo",
	"request-pull",
	"rerere",
	"reset",
	"restore",
	"rev-list",
	"rev-parse",
	"revert",
	"rm",
	"send-email",
	"send-pack",
	"shortlog",
	"show",
	"show-branch",
	"show-index",
	"show-ref",
	"sparse-checkout",
	"stash",
	"status",
	"stripspace",
	"submodule",
	"subtree",
	"switch",
	"symbolic-ref",
	"tag",
	"unpack-objects",
	"update-index",
	"update-ref",
	"update-server-info",
	"var",
	"verify-commit",
	"verify-pack",
	"verify-tag",
	"version",
	"whatchanged",
	"worktree",
	"write-tree",
];

/// What `gh` does that only reads, by its second word.
const GH_READS: &[&str] = &[
	"", "browse", "checkout", "checks", "clone", "diff", "download", "list", "search", "status",
	"token", "verify", "view", "watch",
];

/// Programs that only read and print, whatever they are told.
const LOOKS: &[&str] = &[
	":",
	"[",
	"basename",
	"cat",
	"cd",
	"cmp",
	"cut",
	"df",
	"diff",
	"dirname",
	"du",
	"echo",
	"egrep",
	"false",
	"fgrep",
	"file",
	"find",
	"git",
	"grep",
	"head",
	"ls",
	"md5sum",
	"nl",
	"printf",
	"pwd",
	"readlink",
	"realpath",
	"rg",
	"seq",
	"sha256sum",
	"shasum",
	"sleep",
	"stat",
	"tac",
	"tail",
	"test",
	"tr",
	"true",
	"type",
	"uname",
	"wc",
	"which",
	"whoami",
];

const GIT_LOOKS: &[&str] = &[
	"blame",
	"cat-file",
	"describe",
	"diff",
	"grep",
	"log",
	"ls-files",
	"ls-tree",
	"merge-base",
	"rev-list",
	"rev-parse",
	"shortlog",
	"show",
	"status",
];

/// Where the shells of the system are, which no task can write.
const SHELLS: &[&str] = &[
	"/bin/",
	"/usr/bin/",
	"/usr/local/bin/",
	"/opt/homebrew/bin/",
	"/run/current-system/sw/bin/",
];

/// `/bin/zsh -c "…"`, as Codex runs everything. What it runs is beside it in the line.
fn wraps(call: &Call) -> bool {
	let [shell, command, _] = call.words.as_slice() else {
		return false;
	};
	let name = SHELLS
		.iter()
		.find_map(|folder| shell.text.strip_prefix(folder));
	name.is_some_and(|name| ["bash", "sh", "zsh"].contains(&name))
		&& command.is("-c")
		&& call.writes.is_empty()
}

pub(crate) fn only_look(line: &Line) -> bool {
	let does: Vec<_> = line.calls.iter().filter(|call| !wraps(call)).collect();
	line.clear
		&& !line.sets
		&& !does.is_empty()
		&& does.into_iter().all(|call| {
			let args = call.args();
			let all_known = args.iter().all(|arg| arg.whole && !arg.glob);
			let has = |starts: &[&str]| {
				args.iter()
					.any(|arg| starts.iter().any(|start| arg.text.starts_with(start)))
			};
			// Most programs take the first letters of an option for all of it.
			let has_option = |names: &[&str]| {
				args.iter().any(|arg| {
					let option = arg.text.split('=').next().unwrap_or_default();
					option.len() > 2 && names.iter().any(|name| name.starts_with(option))
				})
			};
			let has_letter = |letter: char| args.iter().any(|arg| arg.has_letter(letter));
			// One with a folder, or with something else, can be any program with that name.
			let looks = call
				.words
				.first()
				.is_some_and(|word| word.is(call.program()))
				&& match call.program() {
					"find" => all_known && !has(&["-delete", "-exec", "-ok", "-fprint", "-fls"]),
					"rg" => all_known && !has(&["--pre", "--hostname-bin"]),
					"file" => all_known && !has_letter('C') && !has_option(&["--compile"]),
					// They can give a value to a variable, and bash runs what goes in its brackets.
					"printf" | "test" | "[" => {
						!has(&["-v"]) && !args.iter().any(|arg| shell::could_run(&arg.text))
					}
					"git" => {
						let does = args.first().map_or("", |arg| arg.text.as_str());
						all_known
							&& GIT_LOOKS.contains(&does)
							&& !has(&["-O"])
							&& !(does == "grep" && has_letter('O'))
							&& !has_option(&[
								"--output",
								"--ext-diff",
								"--textconv",
								"--open-files-in-pager",
							])
					}
					program => LOOKS.contains(&program),
				};
			// Bash opens a connection with what it reads from there.
			let is_file = |file: &Word| file.is("/dev/null") || !file.text.starts_with("/dev/");
			looks
				&& call.writes.iter().all(|file| file.is("/dev/null"))
				&& call.reads.iter().all(is_file)
		})
}

struct Tracer<'a> {
	home: &'a Path,
	/// Where the copy can be by now: one, or several after a change that may have failed.
	branches: Vec<Option<String>>,
	depth: usize,
	found: Traces,
}

impl Tracer<'_> {
	fn add(&mut self, trace: Trace) {
		if !self.found.all.contains(&trace) {
			self.found.all.push(trace);
		}
	}

	fn path(&mut self, call: &Call, does: PathUse, word: &Word) {
		if word.text.is_empty() && word.whole {
			return;
		}
		let folder = call.folder.as_deref();
		if !word.whole {
			// What is not known hangs from the folder before it, if there is one.
			if let Some(end) = word.text.rfind('/') {
				let known = Word {
					whole: true,
					below: true,
					..part(word, &word.text[..=end])
				};
				self.path(call, does, &known);
			} else {
				self.add(Trace::Path {
					does,
					path: None,
					below: false,
				});
			}
			return;
		}
		let Some(whole) = path::join(folder, &word.text) else {
			self.add(Trace::Path {
				does,
				path: None,
				below: false,
			});
			return;
		};
		if whole.starts_with(shell::STREAMS) {
			return;
		}
		if let Some(other) = path::through(folder, &word.text).filter(|other| *other != whole) {
			self.path(call, does, &part(word, &other.to_string_lossy()));
		}
		if word.glob {
			if does == PathUse::Read {
				// As it is written, for what it names without wildcards: `*/.env`.
				self.add(Trace::Path {
					does,
					path: Some(whole.clone()),
					below: false,
				});
			}
			for found in path::expand(&whole) {
				self.add(Trace::Path {
					does,
					path: Some(found),
					below: false,
				});
			}
			if does != PathUse::Read {
				self.add(Trace::Path {
					does,
					path: Some(path::before_wildcards(&whole)),
					below: true,
				});
			}
			return;
		}
		// `rm -r link/` deletes what there is at the other side of the link.
		let through = does == PathUse::Delete && word.text.ends_with('/');
		self.add(Trace::Path {
			does,
			path: Some(if through { path::real(&whole) } else { whole }),
			below: word.below,
		});
	}

	/// Reads all that hangs from it.
	fn tree(&mut self, call: &Call, word: &Word) {
		if word.whole {
			let word = Word {
				below: true,
				..word.clone()
			};
			self.path(call, PathUse::Read, &word);
		}
	}

	fn host(&mut self, name: Option<String>, sends: bool) {
		if name.as_deref().is_none_or(|name| !host::is_here(name)) {
			self.add(Trace::Host { name, sends });
		}
	}

	fn call(&mut self, call: &Call) {
		for file in &call.reads {
			self.path(call, PathUse::Read, file);
		}
		for file in &call.writes {
			self.path(call, PathUse::Write, file);
		}
		self.add(Trace::Command(call.words.clone()));
		let behind = behind(&call.words);
		if behind.len() == call.words.len() {
			self.program(call);
			return;
		}
		// `npx -c 'vercel --prod'`
		let before = call.words.len() - behind.len();
		self.could_start(&Call {
			words: call.words[..before].to_vec(),
			..call.clone()
		});
		if !behind.is_empty() {
			self.add(Trace::Command(behind.to_vec()));
			self.program(&Call {
				words: behind.to_vec(),
				..call.clone()
			});
		}
	}

	/// A line that the program runs for sure.
	fn script(&mut self, line: &Word, call: &Call) {
		if !line.whole || self.depth >= DEEPEST {
			self.found.clear = false;
			return;
		}
		let line = shell::read_from(&line.text, call.folder.as_deref(), self.home);
		self.found.clear &= line.clear;
		self.depth += 1;
		for inside in &line.calls {
			self.call(inside);
		}
		self.depth -= 1;
	}

	/// What a program that is not known could run: from any of its words on, or a text as a line.
	fn could_start(&mut self, call: &Call) {
		if self.depth >= DEEPEST {
			return;
		}
		let elsewhere = ELSEWHERE.contains(&call.program());
		let is_of_here = |word: &Word| !elsewhere || !OF_A_COMPUTER.contains(&name(&word.text));
		let mut other = Tracer {
			home: self.home,
			branches: self.branches.clone(),
			depth: self.depth + 1,
			found: Traces::default(),
		};
		let words = call.words.iter().filter(|word| is_of_here(word));
		other.add(Trace::Given(words.cloned().collect()));
		let mut left = MOST_GIVEN;
		for (at, word) in call.words.iter().enumerate() {
			let is_text = word.text.contains(char::is_whitespace);
			let program = name(&word.text).to_lowercase();
			// Alone it is more often the name of something.
			let starts = at > 0 && call.words.len() > at + 1 && EFFECTS.contains(&program.as_str());
			if !is_text && !starts {
				continue;
			}
			if left == 0 {
				self.found.clear = false;
				break;
			}
			left -= 1;
			if starts {
				let mut words = call.words[at..].to_vec();
				words[0].text = program;
				other.program(&Call {
					words,
					..call.clone()
				});
			}
			if is_text {
				let text = match word.text.split_once('=') {
					Some((name, value)) if !name.contains(char::is_whitespace) => value,
					_ => &word.text,
				};
				let line = shell::read_from(text, call.folder.as_deref(), self.home);
				for inside in line.calls.iter().filter(|call| is_of_here(&call.words[0])) {
					other.add(Trace::Command(inside.words.clone()));
					let behind = behind(&inside.words);
					if behind
						.first()
						.is_some_and(|word| EFFECTS.contains(&name(&word.text)))
					{
						other.call(inside);
					} else {
						other.add(Trace::Command(behind.to_vec()));
					}
				}
			}
		}
		for trace in other.found.all.into_iter().chain(other.found.maybe) {
			// It is only a guess, and one of something that is not known says nothing.
			let of_here =
				!matches!(&trace, Trace::Path { path, .. } if elsewhere || path.is_none());
			if of_here && !self.found.maybe.contains(&trace) {
				self.found.maybe.push(trace);
			}
		}
	}

	/// Reads what it is told, as far as its words say it.
	fn reads(&mut self, call: &Call) {
		for arg in call.args() {
			let value = match arg.text.split_once('=') {
				Some((_, value)) if arg.is_option() => part(arg, value),
				_ if arg.is_option() => continue,
				_ => arg.clone(),
			};
			if value.whole {
				self.path(call, PathUse::Read, &value);
			}
		}
	}

	fn writes(&mut self, call: &Call, files: &[Word]) {
		for file in files.iter().filter(|file| !file.is("-")) {
			self.path(call, PathUse::Write, file);
		}
	}

	/// Writes something below its folder, and only it knows what.
	fn writes_below(&mut self, call: &Call, folder: Word) {
		let folder = Word {
			below: true,
			..folder
		};
		self.path(call, PathUse::Write, &folder);
	}

	/// Files as git takes them: a folder is all that it has, and the wildcards are its own.
	fn writes_all_of(&mut self, call: &Call, file: &Word) {
		if file.text.starts_with(':') {
			return self.writes_below(call, Word::known("."));
		}
		let path = path::join(call.folder.as_deref(), &file.text);
		let file = Word {
			glob: file.glob || shell::has_wildcards(&file.text),
			below: file.below || path.is_some_and(|path| path.is_dir()),
			..file.clone()
		};
		self.path(call, PathUse::Write, &file);
	}

	fn program(&mut self, call: &Call) {
		let args = call.args();
		let plain = |with_value: &[&str]| positionals(args, with_value);
		match call.program() {
			":" | "[" | "apk" | "apt" | "apt-get" | "basename" | "brew" | "command" | "dirname"
			| "dnf" | "du" | "echo" | "false" | "kill" | "killall" | "ls" | "man"
			| "notify-send" | "pacman" | "pgrep" | "pkill" | "printf" | "readlink" | "realpath"
			| "say" | "sleep" | "stat" | "terminal-notifier" | "test" | "trap" | "true"
			| "type" | "whereis" | "which" | "yum" => {}
			"rm" | "rmdir" | "unlink" | "shred" | "trash" | "srm" | "rimraf" | "del" => {
				for word in plain(&[]) {
					self.path(call, PathUse::Delete, word);
				}
			}
			"mv" | "gmv" => self.copies(
				call,
				&["-t", "-S", "--target-directory", "--suffix"],
				PathUse::Delete,
			),
			"cp" | "gcp" | "install" | "ditto" => self.copies(
				call,
				&[
					"-t",
					"-S",
					"-m",
					"-o",
					"-g",
					"--target-directory",
					"--suffix",
					"--mode",
				],
				PathUse::Read,
			),
			"ln" => self.copies(call, &["-t", "-S", "--target-directory"], PathUse::Read),
			"scp" | "rsync" | "rclone" => {
				let words = plain(&[
					"-e",
					"-i",
					"-P",
					"-p",
					"-F",
					"-o",
					"-c",
					"-l",
					"-J",
					"-f",
					"--exclude",
					"--include",
					"--rsh",
					"--filter",
					"--files-from",
				]);
				let last = words.len().saturating_sub(1);
				for (position, word) in words.into_iter().enumerate() {
					if let Some(name) = host::of_remote(&word.text) {
						self.host(Some(name), position == last);
					} else if position == last {
						self.path(call, PathUse::Write, word);
						if args.iter().any(|arg| arg.text.starts_with("--delete")) {
							self.path(call, PathUse::Delete, word);
						}
					} else {
						self.tree(call, word);
					}
				}
			}
			"touch" | "mkdir" | "tee" | "sponge" | "mkfifo" | "truncate" => {
				for word in plain(&[
					"-m",
					"-r",
					"-d",
					"-t",
					"-s",
					"--mode",
					"--reference",
					"--size",
				]) {
					self.path(call, PathUse::Write, word);
				}
			}
			"chmod" | "chown" | "chgrp" | "chflags" | "xattr" => {
				for word in plain(&[]).into_iter().skip(1) {
					self.path(call, PathUse::Write, word);
				}
			}
			"sort" | "gsort" | "shuf" => {
				self.writes(call, &given(args, Some('o'), "--output"));
				self.reads(call);
			}
			"uniq" => {
				let files = plain(&["-f", "-s", "-w"]);
				self.writes(
					call,
					&files.into_iter().skip(1).cloned().collect::<Vec<_>>(),
				);
				self.reads(call);
			}
			"gzip" | "gunzip" | "bzip2" | "bunzip2" | "xz" | "unxz" | "zstd" | "unzstd" => {
				let prints = ['c', 'l', 't']
					.iter()
					.any(|letter| args.iter().any(|arg| arg.has_letter(*letter)));
				for file in plain(&[]) {
					let does = if prints {
						PathUse::Read
					} else {
						PathUse::Write
					};
					self.path(call, does, file);
				}
			}
			"patch" | "gpatch" => {
				if !args
					.iter()
					.any(|arg| arg.is("--dry-run") || arg.is("--check") || arg.is("-C"))
				{
					let folder = given(args, Some('d'), "--directory").pop();
					let out = given(args, Some('o'), "--output");
					let files =
						plain(&["-d", "-i", "-o", "-p", "-r", "-B", "-D", "-F", "-V", "-z"]);
					match files.first() {
						Some(file) => self.path(call, PathUse::Write, file),
						None if out.is_empty() => {
							self.writes_below(call, folder.unwrap_or_else(|| Word::known(".")));
						}
						None => {}
					}
					self.writes(call, &out);
				}
			}
			"yq" if in_place(args) => {
				for file in plain(&[]).into_iter().skip(1) {
					self.path(call, PathUse::Write, file);
				}
			}
			"sed" | "gsed" | "perl" | "ruby" if in_place(args) => {
				let given = args.iter().any(|arg| {
					arg.is("-e")
						|| arg.is("-f")
						|| arg.text.starts_with("--expression")
						|| call.program() != "gsed" && call.program() != "sed"
				});
				let files = plain(&["-e", "-f", "-pe", "-ne", "-0pe", "-0777pe"]);
				let skip = usize::from(!given);
				for word in files
					.into_iter()
					.filter(|word| !word.whole || !word.text.is_empty())
					.skip(skip)
				{
					self.path(call, PathUse::Write, word);
				}
			}
			"dd" => {
				for arg in args {
					if let Some(file) = arg.text.strip_prefix("of=") {
						self.path(call, PathUse::Write, &part(arg, file));
					} else if let Some(file) = arg.text.strip_prefix("if=") {
						self.path(call, PathUse::Read, &part(arg, file));
					}
				}
			}
			"tar" | "unzip" | "bsdtar" | "gtar" => self.unpacks(call),
			"zip" => {
				let words = plain(&["-x", "-i", "-P", "-b"]);
				for (position, word) in words.into_iter().enumerate() {
					if position == 0 {
						self.path(call, PathUse::Write, word);
					} else {
						self.tree(call, word);
					}
				}
			}
			"curl" | "wget" | "http" | "https" | "xh" | "aria2c" => self.web(call),
			"ssh" | "sftp" | "ftp" | "telnet" | "nc" | "ncat" | "mosh" => {
				let words = plain(&[
					"-b", "-c", "-D", "-E", "-e", "-F", "-i", "-J", "-L", "-l", "-m", "-o", "-p",
					"-R", "-S", "-W", "-w",
				]);
				if let Some(word) = words.first() {
					self.host(word.whole.then(|| host::of(&word.text)).flatten(), true);
				}
			}
			"git" => self.git(call),
			"gh" => self.gh(call),
			"grep" | "egrep" | "fgrep" | "rg" | "ag" | "sed" | "gsed" | "awk" | "gawk" | "jq"
			| "yq" => {
				let given = args
					.iter()
					.any(|arg| arg.is("-e") || arg.is("-f") || arg.is("--files"));
				let words = plain(&[
					"-e", "-f", "-A", "-B", "-C", "-m", "-g", "-t", "-F", "-v", "--arg",
				]);
				for word in words.into_iter().skip(usize::from(!given)) {
					self.path(call, PathUse::Read, word);
				}
			}
			"find" | "gfind" | "fd" => {
				for pair in args.windows(2).filter(|pair| {
					["-fprint", "-fprint0", "-fprintf", "-fls"].contains(&pair[0].text.as_str())
				}) {
					self.path(call, PathUse::Write, &pair[1]);
				}
				if args.iter().any(|arg| arg.is("-delete")) {
					let roots: Vec<Word> = args
						.iter()
						.take_while(|arg| !arg.text.starts_with(['-', '(', '!']))
						.cloned()
						.collect();
					let here = vec![Word::known(".")];
					for root in if roots.is_empty() { here } else { roots } {
						self.path(
							call,
							PathUse::Delete,
							&Word {
								below: true,
								..root
							},
						);
					}
				}
			}
			program => {
				let known = READ.contains(&program) || has_names(program, args);
				self.reads(call);
				if !known {
					self.could_start(call);
				}
			}
		}
	}

	/// The last one is written. What happens to the others is `others`.
	fn copies(&mut self, call: &Call, with_value: &[&str], others: PathUse) {
		let args = call.args();
		let into = given(args, Some('t'), "--target-directory")
			.into_iter()
			.next();
		let mut words = positionals(args, with_value);
		let into = match into {
			Some(into) => Some(into),
			None if words.len() > 1 => words.pop().cloned(),
			None => None,
		};
		if let Some(into) = &into {
			self.path(call, PathUse::Write, into);
		}
		for word in words {
			if others == PathUse::Delete {
				self.path(call, others, word);
			} else {
				self.tree(call, word);
			}
		}
	}

	fn unpacks(&mut self, call: &Call) {
		let args = call.args();
		let zip = call.program() == "unzip";
		let out = args.first().is_some_and(|arg| {
			arg.text.trim_start_matches('-').contains('x') && !arg.text.starts_with("--")
		}) || args.iter().any(|arg| arg.is("--extract") || arg.is("-x"));
		if !zip && !out {
			if let Some(file) = args
				.iter()
				.position(|arg| {
					arg.text.trim_start_matches('-').ends_with('f') && !arg.text.contains('/')
				})
				.and_then(|at| args.get(at + 1))
			{
				self.path(call, PathUse::Write, file);
			}
			for word in positionals(args, &[]) {
				self.tree(call, word);
			}
			return;
		}
		let into = args
			.iter()
			.position(|arg| arg.is(if zip { "-d" } else { "-C" }) || arg.is("--directory"))
			.and_then(|at| args.get(at + 1).cloned());
		let here = Word::known(".");
		self.path(
			call,
			PathUse::Write,
			&Word {
				below: true,
				..into.unwrap_or(here)
			},
		);
	}

	fn web(&mut self, call: &Call) {
		let program = call.program();
		let form = matches!(program, "http" | "https" | "xh");
		let (given, mut names) = web_options(program, call.args());
		let mut sends = false;
		for (option, value) in &given {
			match option.as_str() {
				"-d" | "-F" | "-T" | "--data" | "--data-ascii" | "--data-binary" | "--data-raw"
				| "--data-urlencode" | "--json" | "--form" | "--form-string" | "--upload-file"
				| "--post-data" | "--post-file" | "--body-data" | "--body-file" => {
					sends = true;
					if let Some(value) = value {
						let file = match value.text.split_once(['@', '<']) {
							Some((_, file)) => Some(part(value, file)),
							None if option.ends_with("-file") || option == "-T" => {
								Some(value.clone())
							}
							None => None,
						};
						if let Some(file) = file.filter(|file| file.whole) {
							self.path(call, PathUse::Read, &file);
						}
					}
				}
				"-X" | "--request" | "--method" => {
					sends |= value
						.as_ref()
						.is_none_or(|method| !is_reading(&method.text));
				}
				"-o" | "--output" | "-O" | "--output-document" => {
					if let Some(file) = value.as_ref().filter(|file| !file.is("-")) {
						self.path(call, PathUse::Write, file);
					}
				}
				"--url" => names.extend(value.clone()),
				// What it does is in that file.
				"--config" => self.host(None, true),
				"-K" if program == "curl" => self.host(None, true),
				"-e" | "--execute" if program == "wget" => {
					let harmless = |value: &Word| value.text.starts_with("robots");
					if !value.as_ref().is_some_and(harmless) {
						self.host(None, true);
					}
				}
				_ => {}
			}
		}
		let own_name = match program {
			"curl" => given.iter().any(|(option, _)| {
				["-O", "--remote-name", "--remote-name-all"].contains(&option.as_str())
			}),
			"wget" => !given
				.iter()
				.any(|(option, _)| ["-O", "--output-document"].contains(&option.as_str())),
			_ => false,
		};
		if own_name {
			let into = given.iter().find_map(|(option, value)| {
				let options: &[&str] = if program == "wget" {
					&["-P", "--directory-prefix"]
				} else {
					&["--output-dir"]
				};
				value.clone().filter(|_| options.contains(&option.as_str()))
			});
			let into = into.map_or_else(String::new, |folder| format!("{}/", folder.text));
			for url in names.iter().filter(|url| url.whole) {
				let path = url.text.split(['?', '#']).next().unwrap_or_default();
				let path = path.split_once("://").map_or(path, |(_, path)| path);
				if let Some((_, file)) = path.rsplit_once('/').filter(|(_, file)| !file.is_empty())
				{
					self.path(call, PathUse::Write, &Word::known(format!("{into}{file}")));
				}
			}
		}
		if form {
			sends |= names.iter().any(|word| {
				["POST", "PUT", "PATCH", "DELETE"].contains(&word.text.as_str())
					|| is_field(&word.text)
			});
			names.retain(|word| {
				!word.text.chars().all(|c| c.is_ascii_uppercase()) && !is_field(&word.text)
			});
			names.truncate(1);
		}
		for name in names {
			if let Some(file) = name.text.strip_prefix("file://") {
				self.path(call, PathUse::Read, &part(&name, file));
				continue;
			}
			// `:3000/recipes` is this computer.
			if form && name.text.starts_with(':') {
				continue;
			}
			// The name of a host is known if something comes after it.
			let known = name.whole
				|| name
					.text
					.split_once("://")
					.is_some_and(|(_, rest)| rest.contains(['/', '?', ':']));
			self.host(known.then(|| host::of(&name.text)).flatten(), sends);
		}
	}

	fn git(&mut self, call: &Call) {
		let mut call = call.clone();
		let mut position = 0;
		let args = call.args().to_vec();
		while let Some(arg) = args.get(position) {
			if !arg.is_option() && arg.whole {
				break;
			}
			let next = args.get(position + 1);
			match arg.text.as_str() {
				"-C" => {
					call.folder = next
						.filter(|folder| folder.whole)
						.and_then(|folder| path::join(call.folder.as_deref(), &folder.text));
					position += 1;
				}
				"-c" | "--config-env" => {
					if next.is_none_or(|value| {
						!value.whole || value.text.to_lowercase().starts_with("alias.")
					}) {
						self.found.clear = false;
					}
					// `-c core.pager='…'`
					self.could_start(&Call {
						words: next.cloned().into_iter().collect(),
						..call.clone()
					});
					position += 1;
				}
				"--git-dir" | "--work-tree" | "--namespace" | "--super-prefix" => {
					call.folder = None;
					position += 1;
				}
				text if text.starts_with("--git-dir=") || text.starts_with("--work-tree=") => {
					call.folder = None;
				}
				_ if !arg.whole => {
					self.found.clear = false;
					return;
				}
				_ => {}
			}
			position += 1;
		}
		let Some(action) = args.get(position) else {
			return;
		};
		let args = &args[position + 1..];
		if args.iter().any(|arg| arg.is("--help") || arg.is("-h")) {
			return;
		}
		let has = |names: &[&str]| args.iter().any(|arg| names.contains(&arg.text.as_str()));
		let files = || -> Vec<Word> {
			match args.iter().position(|arg| arg.is("--")) {
				Some(at) => args[at + 1..].to_vec(),
				None => args
					.iter()
					.filter(|arg| !arg.is_option())
					.cloned()
					.collect(),
			}
		};
		let has_option = |name: &str| {
			args.iter().any(|arg| {
				let option = arg.text.split('=').next().unwrap_or_default();
				option.len() > 3 && name.starts_with(option)
			})
		};
		let own = match action.text.as_str() {
			"rebase" => given(args, Some('x'), "--exec"),
			"difftool" => given(args, Some('x'), "--extcmd"),
			"bisect" if args.first().is_some_and(|arg| arg.is("run")) => vec![quoted(&args[1..])],
			_ => Vec::new(),
		};
		for line in own {
			self.script(&line, &call);
		}
		match action.text.as_str() {
			"push" => self.push(&call, args),
			"submodule" if has(&["foreach"]) => {
				let at = args.iter().position(|arg| arg.is("foreach")).unwrap_or(0) + 1;
				let skip = at + options(&args[at..], &[]);
				let words = args.get(skip..).unwrap_or_default();
				let text: Vec<&str> = words.iter().map(|word| word.text.as_str()).collect();
				let line = Word {
					whole: words.iter().all(|word| word.whole),
					..Word::known(text.join(" "))
				};
				// The branches of a submodule are not the ones of the project, nor are its files.
				call.folder = call.folder.map(|folder| folder.join("(submodule)"));
				let branches = std::mem::replace(&mut self.branches, vec![None]);
				let before = self.found.all.len();
				self.script(&line, &call);
				self.branches = branches;
				let own = self.found.all.split_off(before);
				self.found.all.extend(own.into_iter().filter(|trace| {
					!matches!(
						trace,
						Trace::Branch {
							does: BranchUse::Write,
							..
						}
					)
				}));
			}
			"lfs" if has(&["push"]) => self.host(None, true),
			"diff" | "show" | "blame" | "annotate" | "grep" | "cat-file" | "archive" | "log"
			| "diff-tree" | "diff-index" | "diff-files" => self.shows(&call, &action.text, args),
			"send-pack" | "send-email" => {
				self.add(Trace::Branch {
					does: BranchUse::Push,
					name: None,
				});
			}
			"subtree" if has(&["push"]) => {
				let name = args
					.last()
					.filter(|name| name.whole)
					.map(|name| name.text.clone());
				self.add(Trace::Branch {
					does: BranchUse::Push,
					name,
				});
			}
			"commit" if !has(&["--dry-run"]) => {
				self.found.commits = true;
				self.writes_here(&call);
			}
			"merge" | "rebase" | "cherry-pick" | "revert" | "am" | "pull" => {
				self.writes_here(&call)
			}
			"reset" if has(&["--hard", "--soft", "--mixed", "--keep", "--merge"]) => {
				self.writes_here(&call);
				if !has(&["--soft", "--mixed"]) {
					self.writes_below(&call, Word::known("."));
				}
			}
			"apply" if !has(&["--check", "--stat", "--numstat", "--summary", "--cached"]) => {
				self.writes_below(&call, Word::known("."));
			}
			"checkout-index" => self.writes_below(&call, Word::known(".")),
			"symbolic-ref" if files().first().is_some_and(|name| name.is("HEAD")) => {
				if let Some(to) = files().get(1) {
					self.branches = vec![known(to)];
				}
			}
			"branch" => self.branch(args),
			"checkout" | "switch" => {
				let new = args.iter().position(|arg| {
					[
						"-b",
						"-B",
						"-c",
						"-C",
						"--create",
						"--force-create",
						"--orphan",
					]
					.contains(&arg.text.as_str())
				});
				let to = match new {
					Some(at) => args.get(at + 1),
					None if has(&["--"]) => None,
					None => args.iter().find(|arg| !arg.is_option() || arg.is("-")),
				};
				if let (Some(at), Some(to)) = (new, to)
					&& ["-B", "-C", "--force-create"].contains(&args[at].text.as_str())
				{
					self.add(Trace::Branch {
						does: BranchUse::Write,
						name: known(to),
					});
				}
				// `git checkout file` changes the file and not the branch.
				let file = new.is_none()
					&& to.is_some_and(|to| {
						path::join(call.folder.as_deref(), &to.text)
							.is_some_and(|path| path.exists())
					});
				if has(&["-f", "--force"]) || has_option("--pathspec-from-file") {
					self.writes_below(&call, Word::known("."));
				}
				// `git checkout HEAD file`
				if new.is_none() && !has(&["--"]) {
					for file in files().iter().skip(1) {
						self.writes_all_of(&call, file);
					}
				}
				if let Some(to) = to.filter(|_| file) {
					self.writes_all_of(&call, to);
				} else if let Some(to) = to {
					let to = if to.is("-") { None } else { known(to) };
					if !call.sure {
						self.branches.push(to);
					} else {
						self.branches = vec![to];
					}
				}
				if let Some(at) = args.iter().position(|arg| arg.is("--")) {
					for file in &args[at + 1..] {
						self.writes_all_of(&call, file);
					}
				}
			}
			"restore" if has(&["--staged", "-S"]) && !has(&["--worktree", "-W", "-SW", "-WS"]) => {}
			"restore" => {
				if has_option("--pathspec-from-file") {
					self.writes_below(&call, Word::known("."));
				}
				for file in files() {
					self.writes_all_of(&call, &file);
				}
			}
			"rm" => {
				for file in files() {
					self.path(&call, PathUse::Delete, &file);
				}
			}
			"mv" => {
				for (position, file) in files().iter().rev().enumerate() {
					let does = if position == 0 {
						PathUse::Write
					} else {
						PathUse::Delete
					};
					self.path(&call, does, file);
				}
			}
			"clean" if !has(&["-n", "--dry-run"]) => {
				let here = Word {
					below: true,
					..Word::known(".")
				};
				self.path(&call, PathUse::Delete, &here);
			}
			"add" | "stage" => {
				for file in files() {
					self.path(&call, PathUse::Read, &file);
				}
			}
			"update-ref" => {
				if let Some(name) = args
					.iter()
					.filter(|arg| !arg.is_option())
					.find(|arg| !arg.whole || arg.text.starts_with("refs/heads/") || arg.is("HEAD"))
				{
					if name.is("HEAD") {
						self.writes_here(&call);
					} else {
						self.add(Trace::Branch {
							does: BranchUse::Write,
							name: known(name),
						});
					}
				}
			}
			"fetch" => {
				for spec in files().iter().skip(1) {
					if let Some((_, to)) = spec.text.split_once(':')
						&& !to.starts_with("refs/remotes/")
					{
						self.add(Trace::Branch {
							does: BranchUse::Write,
							name: spec.whole.then(|| branch_name(to)),
						});
					}
				}
			}
			"clone" => {
				let words = positionals(
					args,
					&["-b", "--branch", "--depth", "-o", "-c", "--reference", "-j"],
				);
				if let Some(name) = words.first().and_then(|word| host::of_remote(&word.text)) {
					self.host(Some(name), false);
				}
				let here = Word::known(".");
				self.path(
					&call,
					PathUse::Write,
					words.get(1).copied().unwrap_or(&here),
				);
			}
			"worktree" => {
				let words = files();
				let (what, folder) = (words.first(), words.get(1));
				if let (Some(what), Some(folder)) = (what, folder) {
					match what.text.as_str() {
						"add" => {
							let words = positionals(&args[1..], &["-b", "-B", "--reason"]);
							self.path(
								&call,
								PathUse::Write,
								words.first().copied().unwrap_or(folder),
							);
						}
						"remove" | "move" => self.path(&call, PathUse::Delete, folder),
						_ => {}
					}
				}
			}
			other if GIT.contains(&other) => {}
			_ => self.found.clear = false,
		}
	}

	/// What git prints of the files, and where it leaves it.
	fn shows(&mut self, call: &Call, action: &str, args: &[Word]) {
		let has = |names: &[&str]| args.iter().any(|arg| names.contains(&arg.text.as_str()));
		let short = (action == "archive").then_some('o');
		self.writes(call, &given(args, short, "--output"));
		let in_lines = args.iter().any(|arg| {
			["-p", "-u", "-U", "-L", "--patch", "--unified", "--cc"]
				.iter()
				.any(|option| arg.text.starts_with(option))
		});
		let only_names = has(&[
			"--stat",
			"--shortstat",
			"--numstat",
			"--name-only",
			"--name-status",
			"--quiet",
		]);
		if !in_lines && (action == "log" || only_names) {
			return;
		}
		let words = positionals(
			args,
			&[
				"-e",
				"-f",
				"-A",
				"-B",
				"-C",
				"-m",
				"-S",
				"-G",
				"-n",
				"--max-depth",
			],
		);
		let pattern = action == "grep" && !has(&["-e", "-f"]);
		let mut files: Vec<Word> = words
			.into_iter()
			.skip(usize::from(pattern))
			.cloned()
			.collect();
		files.extend(given(args, Some('L'), "--contents"));
		for file in files.iter().filter(|file| !file.text.contains("exclude)")) {
			// `HEAD:file`, `1,20:file`, `:(top)file`
			let name = file.text.rsplit([':', ')']).next().unwrap_or_default();
			let mut file = part(file, name);
			file.glob |= shell::has_wildcards(name);
			if file.whole {
				self.path(call, PathUse::Read, &file);
			}
		}
	}

	fn writes_here(&mut self, call: &Call) {
		for name in self.branches.clone() {
			// Out of any branch there is none to write.
			if name.is_some() {
				self.add(Trace::Branch {
					does: BranchUse::Write,
					name,
				});
			}
		}
		self.add(Trace::Path {
			does: PathUse::Write,
			path: call.folder.clone(),
			below: false,
		});
	}

	fn branch(&mut self, args: &[Word]) {
		let changes = args.iter().any(|arg| {
			["--delete", "--force", "--move", "--copy"].contains(&arg.text.as_str())
				|| arg.is_option()
					&& !arg.text.starts_with("--")
					&& arg.text.contains(['d', 'D', 'f', 'm', 'M', 'C'])
		});
		if !changes {
			return;
		}
		let names: Vec<&Word> = args.iter().filter(|arg| !arg.is_option()).collect();
		let moved = args
			.iter()
			.any(|arg| arg.is("-m") || arg.is("-M") || arg.is("--move"));
		if moved && names.len() < 2 {
			for name in self.branches.clone() {
				self.add(Trace::Branch {
					does: BranchUse::Write,
					name,
				});
			}
		}
		let force = args.iter().any(|arg| arg.is("-f") || arg.is("--force"));
		for name in names
			.into_iter()
			.take(if force && !moved { 1 } else { usize::MAX })
		{
			self.add(Trace::Branch {
				does: BranchUse::Write,
				name: known(name),
			});
		}
	}

	fn push(&mut self, call: &Call, args: &[Word]) {
		let (mut force, mut erase, mut all, mut only_tags) = (false, false, false, false);
		let mut words = Vec::new();
		let mut position = 0;
		let mut plain = false;
		while let Some(arg) = args.get(position) {
			position += 1;
			if plain || !arg.is_option() {
				words.push(arg.clone());
				continue;
			}
			// The first letters of an option are enough for git.
			let text = [
				"--delete",
				"--mirror",
				"--all",
				"--branches",
				"--force",
				"--prune",
				"--repo",
				"--push-option",
				"--receive-pack",
				"--exec",
			]
			.into_iter()
			.find(|long| arg.text.len() > 3 && long.starts_with(arg.text.as_str()))
			.unwrap_or(&arg.text);
			match text {
				"--" => plain = true,
				"--dry-run" => return,
				"--delete" => erase = true,
				// It takes away the ones that are not here.
				"--prune" => (all, erase) = (true, true),
				"--all" | "--branches" => all = true,
				"--mirror" => (all, force) = (true, true),
				"--tags" => only_tags = true,
				"--push-option" | "--receive-pack" | "--exec" => position += 1,
				"--repo" => {
					words.extend(args.get(position).cloned());
					position += 1;
				}
				text if text.starts_with("--force") => force = true,
				text if text.starts_with("--repo=") => words.push(part(arg, &text[7..])),
				text if text.starts_with("--") => {}
				text => {
					for letter in text.chars().skip(1) {
						match letter {
							'n' => return,
							'f' => force = true,
							'd' => erase = true,
							'o' => {
								position += usize::from(text.ends_with('o'));
								break;
							}
							_ => {}
						}
					}
				}
			}
		}
		let remote = words
			.first()
			.map(|remote| remote.text.clone())
			.unwrap_or_default();
		self.host(host::of_remote(&remote), true);
		let mut specs = words.get(1..).unwrap_or_default().iter();
		let mut targets: Vec<(Option<String>, bool, bool)> = Vec::new();
		if all {
			targets.push((None, force, erase));
		} else if specs.len() == 0 && !only_tags {
			// Out of any branch there is no way to know what git would do.
			targets.extend(
				self.branches
					.iter()
					.map(|name| (name.clone(), force, erase)),
			);
		}
		while let Some(spec) = specs.next() {
			if spec.is("tag") {
				specs.next();
				continue;
			}
			let text = spec.text.as_str();
			let (text, forced) = match text.strip_prefix('+') {
				Some(rest) => (rest, true),
				None => (text, force),
			};
			if !spec.whole || spec.glob || text.contains('*') {
				targets.push((None, forced, erase));
				continue;
			}
			let (from, to) = text.split_once(':').unwrap_or((text, text));
			if to.starts_with("refs/tags/") {
				continue;
			}
			let erase = erase || (from.is_empty() && !to.is_empty());
			if to.is_empty() {
				// `:` alone pushes every branch that is already there.
				targets.push((None, forced, erase));
			} else if to == "HEAD" || to == "@" {
				targets.extend(
					self.branches
						.iter()
						.map(|name| (name.clone(), forced, erase)),
				);
			} else {
				targets.push((Some(branch_name(to)), forced, erase));
			}
		}
		for (name, force, erase) in targets {
			let uses: &[BranchUse] = match (force, erase) {
				(_, true) => &[BranchUse::Erase],
				(true, _) => &[BranchUse::Force, BranchUse::Push],
				_ => &[BranchUse::Push],
			};
			for does in uses {
				self.add(Trace::Branch {
					does: *does,
					name: name.clone(),
				});
			}
		}
		if call.folder.is_none() {
			self.add(Trace::Branch {
				does: BranchUse::Push,
				name: None,
			});
		}
	}

	fn gh(&mut self, call: &Call) {
		let words = positionals(call.args(), &["-R", "--repo", "--hostname"]);
		let text = |at: usize| words.get(at).map_or("", |word| word.text.as_str());
		if words.iter().take(2).any(|word| !word.whole) {
			self.found.clear = false;
			return;
		}
		let host = Some("github.com".to_owned());
		if text(0) == "api" {
			let args = call.args();
			let method = args.iter().enumerate().find_map(|(at, arg)| {
				if arg.is("-X") || arg.is("--method") {
					Some(args.get(at + 1).map_or("?", |method| &method.text))
				} else {
					arg.text
						.strip_prefix("--method=")
						.or_else(|| arg.text.strip_prefix("-X"))
				}
			});
			let fields = args.iter().any(|arg| {
				["-f", "-F", "--field", "--raw-field", "--input"]
					.iter()
					.any(|option| arg.text.starts_with(option))
			});
			let question = text(1) == "graphql"
				&& !args
					.iter()
					.any(|arg| !arg.whole || arg.text.contains("mutation"));
			let sends = !question && method.map_or(fields, |method| !is_reading(method));
			self.host(host, sends);
			if sends
				&& ["merge", "git/refs", "contents/"]
					.iter()
					.any(|part| text(1).contains(part))
			{
				self.add(Trace::Branch {
					does: BranchUse::Merge,
					name: None,
				});
			}
			return;
		}
		if text(0) == "pr" && text(1) == "merge" {
			self.add(Trace::Branch {
				does: BranchUse::Merge,
				name: None,
			});
		}
		let reads = matches!(
			text(0),
			"" | "search" | "status" | "browse" | "auth" | "config" | "help" | "alias"
		) || GH_READS.contains(&text(1));
		self.host(host, !reads);
	}
}

/// The words that are not options nor the value of one.
pub(crate) fn positionals<'a>(args: &'a [Word], with_value: &[&str]) -> Vec<&'a Word> {
	let mut words = Vec::new();
	let mut position = 0;
	let mut plain = false;
	while let Some(arg) = args.get(position) {
		position += 1;
		if plain || !arg.is_option() {
			words.push(arg);
		} else if arg.is("--") {
			plain = true;
		} else if with_value.contains(&arg.text.as_str()) {
			position += 1;
		}
	}
	words
}

/// The options of `curl` and the like with their values, and what is not an option.
fn web_options(program: &str, args: &[Word]) -> (Vec<(String, Option<Word>)>, Vec<Word>) {
	const LONG: &[&str] = &[
		"--data",
		"--data-ascii",
		"--data-binary",
		"--data-raw",
		"--data-urlencode",
		"--json",
		"--form",
		"--form-string",
		"--upload-file",
		"--post-data",
		"--post-file",
		"--body-data",
		"--body-file",
		"--request",
		"--method",
		"--output",
		"--output-document",
		"--url",
		"--header",
		"--user",
		"--user-agent",
		"--cookie",
		"--cookie-jar",
		"--referer",
		"--max-time",
		"--connect-timeout",
		"--retry",
		"--retry-delay",
		"--write-out",
		"--proxy",
		"--cert",
		"--key",
		"--cacert",
		"--config",
		"--execute",
		"--resolve",
		"--tries",
		"--timeout",
		"--output-dir",
		"--directory-prefix",
		"--auth",
		"--range",
		"--dump-header",
		"--unix-socket",
		"--wait",
		"--limit-rate",
	];
	let short = match program {
		"wget" => "OPUtTioaeBwQ",
		"curl" => "dFTXoHuAbcemwxEKrCYyzPQDU",
		_ => "oaAj",
	};
	let (mut options, mut names) = (Vec::new(), Vec::new());
	let mut position = 0;
	while let Some(arg) = args.get(position) {
		position += 1;
		if !arg.is_option() {
			names.push(arg.clone());
		} else if arg.text.starts_with("--") {
			let (name, value) = match arg.text.split_once('=') {
				Some((name, value)) => (name, Some(part(arg, value))),
				None => (arg.text.as_str(), None),
			};
			// The first letters are enough, and `--head` is another one.
			let long = LONG.contains(&name).then_some(name).or_else(|| {
				let in_short = matches!(program, "curl" | "wget") && name.len() > 3;
				let mut all = LONG.iter().filter(|_| in_short && name != "--head");
				all.find(|long| long.starts_with(name)).copied()
			});
			match (long, value) {
				(Some(long), None) => {
					options.push((long.into(), args.get(position).cloned()));
					position += 1;
				}
				(long, value) => options.push((long.unwrap_or(name).into(), value)),
			}
		} else {
			// `-sSLo file`: the last of a row of letters can take a value.
			for (at, letter) in arg.text.char_indices().skip(1) {
				let name = format!("-{letter}");
				if !short.contains(letter) {
					options.push((name, None));
					continue;
				}
				let rest = &arg.text[at + letter.len_utf8()..];
				if rest.is_empty() {
					options.push((name, args.get(position).cloned()));
					position += 1;
				} else {
					options.push((name, Some(part(arg, rest))));
				}
				break;
			}
		}
	}
	if program == "wget" {
		// `-T`, `-d` and `-F` are other things there.
		options.retain(|(name, _)| !matches!(name.as_str(), "-T" | "-d" | "-F" | "-o"));
	}
	(options, names)
}

/// The words as a line that a shell would read as the same words.
fn quoted(words: &[Word]) -> Word {
	let quote = |word: &Word| format!("'{}'", word.text.replace('\'', r"'\''"));
	Word {
		whole: words.iter().all(|word| word.whole),
		..Word::known(words.iter().map(quote).collect::<Vec<_>>().join(" "))
	}
}

/// A piece of a word, as known as the word is.
fn part(word: &Word, text: &str) -> Word {
	Word {
		text: text.into(),
		..word.clone()
	}
}

fn known(word: &Word) -> Option<String> {
	(word.whole && !word.glob).then(|| branch_name(&word.text))
}

fn branch_name(text: &str) -> String {
	text.strip_prefix("refs/heads/")
		.or_else(|| text.strip_prefix("heads/"))
		.unwrap_or(text)
		.into()
}

fn is_reading(method: &str) -> bool {
	["GET", "HEAD", "OPTIONS"].contains(&method.to_uppercase().as_str())
}

/// `name=value` and `name:=3`, which `http` sends.
fn is_field(text: &str) -> bool {
	!text.contains("://")
		&& text.split_once('=').is_some_and(|(name, _)| {
			!name.is_empty() && !name.contains(['/', '?', '.']) && !name.ends_with('=')
		})
}

fn in_place(args: &[Word]) -> bool {
	args.iter().any(|arg| {
		arg.text.starts_with("--in-place")
			|| arg.is_option()
				&& !arg.text.starts_with("--")
				&& arg.text[1..]
					.split('.')
					.next()
					.is_some_and(|letters| letters.contains('i'))
	})
}

/// The program that `npx`, `uv run` and the like start, with its words.
pub(crate) fn behind(words: &[Word]) -> &[Word] {
	let mut words = words;
	for _ in 0..4 {
		let inner = one_behind(words);
		if inner.len() == words.len() || inner.is_empty() {
			break;
		}
		words = inner;
	}
	words
}

fn one_behind(words: &[Word]) -> &[Word] {
	let Some(program) = words.first() else {
		return words;
	};
	let args = &words[1..];
	let after = |from: usize, with_value: &[&str]| {
		let rest = args.get(from..).unwrap_or_default();
		rest.get(options(rest, with_value)..).unwrap_or_default()
	};
	let first = args.first().map_or("", |arg| arg.text.as_str());
	let second = args.get(1).map_or("", |arg| arg.text.as_str());
	match name(&program.text) {
		"npx" | "bunx" | "pnpx" | "uvx" => {
			after(0, &["-p", "--package", "--from", "--with", "--python"])
		}
		"npm" if matches!(first, "exec" | "x") => {
			after(1, &["-p", "--package", "-w", "--workspace"])
		}
		"pnpm" | "yarn" | "bun" if matches!(first, "exec" | "dlx" | "x") => {
			after(1, &["-p", "--package"])
		}
		"corepack" => after(0, &[]),
		"pipx" if first == "run" => after(1, &["--spec", "--python"]),
		"bundle" if first == "exec" => after(1, &[]),
		"uv" if first == "run" => after(
			1,
			&[
				"--with",
				"--python",
				"-p",
				"--group",
				"--extra",
				"--project",
				"--directory",
				"--package",
				"--env-file",
			],
		),
		"uv" if first == "tool" && second == "run" => after(2, &["--from", "--with", "--python"]),
		"poetry" | "pipenv" | "pdm" | "rye" | "hatch" if first == "run" => after(1, &[]),
		"conda" | "mamba" | "micromamba" if first == "run" => {
			after(1, &["-n", "-p", "--name", "--prefix"])
		}
		"mise" if matches!(first, "exec" | "x") => match args.iter().position(|arg| arg.is("--")) {
			Some(at) => &args[at + 1..],
			None => words,
		},
		"dotenv" | "cross-env" | "env-cmd" => {
			let rest = after(0, &["-e", "-f"]);
			let given = rest.iter().take_while(|arg| arg.text.contains('=')).count();
			&rest[given..]
		}
		"docker" | "podman" if first == "compose" && matches!(second, "exec" | "run") => after(
			2,
			&["-e", "-u", "-w", "--env", "--user", "--workdir", "--index"],
		)
		.get(1..)
		.unwrap_or_default(),
		"docker-compose" | "docker" | "podman" if first == "exec" => {
			after(1, &["-e", "-u", "-w", "--env", "--user", "--workdir"])
				.get(1..)
				.unwrap_or_default()
		}
		"python" | "python3" | "py" => match args.iter().position(|arg| arg.is("-m")) {
			Some(at) if args[..at].iter().all(Word::is_option) => &args[at + 1..],
			_ => words,
		},
		"php" | "node" | "ruby" => {
			let rest = after(0, &["-d", "-r", "--require", "--import", "-I"]);
			let tool = rest.first().is_some_and(|word| {
				word.text.contains("/bin/")
					|| word.text.contains("/.bin/")
					|| word.text.ends_with("artisan")
			});
			if tool { rest } else { words }
		}
		_ => words,
	}
}
