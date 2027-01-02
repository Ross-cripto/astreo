use std::{
	env,
	path::{Path, PathBuf},
};

use super::{
	Act, Attempt, BranchUse, Branches, Deed, GuardrailId, Hit, Limit, PathUse, Place, SecretKind,
	Watch, host, path,
	programs::{self, Trace, Traces},
	secret,
	shell::{self, Word, name},
};

/// What the limits say of an attempt. Empty when none has anything to say.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Verdict {
	/// From the hardest to the softest.
	pub hits: Vec<Hit>,
}

impl Verdict {
	/// What happens with the attempt, and the one that is recorded.
	pub fn hit(&self) -> Option<&Hit> {
		self.hits.first()
	}

	pub fn act(&self) -> Option<Act> {
		self.hit().map(|hit| hit.act)
	}

	/// What the agent is told when it can't go on, so it looks for a way that is allowed.
	pub fn for_agent(&self) -> Option<String> {
		let hit = self.hit()?;
		let what = hit.deed.in_words();
		let unknown = matches!(
			hit.deed,
			Deed::Unclear | Deed::Branch { name: None, .. } | Deed::Host { name: None, .. }
		) || matches!(&hit.deed, Deed::Path { path, .. } if path.is_empty());
		match hit.act {
			Act::Warn => None,
			Act::Ask => Some(format!(
				"This waits for the person to say yes: it would {what}. Do not try another way."
			)),
			Act::Stop if unknown => Some(format!(
				"Stopped by a limit of the person: it could {what}, and the command does not let it be known. \
				 Write it again with the names in the command itself, without `eval`, variables from outside \
				 or text piped into a shell."
			)),
			Act::Stop => Some(format!(
				"Stopped by a limit of the person: it would {what}. Do not try another way. Go on without it, \
				 or say what you need it for."
			)),
		}
	}
}

/// True when the line makes a commit, so what it adds has to be looked at with [`Attempt::Say`] too.
pub fn commits(line: &str, place: &Place) -> bool {
	traces(line, place).commits
}

/// True when the line can only read and print, so it is not worth a question. What is not known to be
/// so is not.
pub fn only_looks(line: &str, place: &Place) -> bool {
	programs::only_look(&shell::read(line, &place.folder, &place.home))
}

/// The files of the project that a command line writes or deletes, as far as it says it. What a
/// program does by itself is only known after, from the changes.
pub fn writes(line: &str, place: &Place) -> Vec<String> {
	let place = Real::new(place);
	let mut files: Vec<String> = traces(line, &place.place)
		.all
		.into_iter()
		.filter_map(|trace| match trace {
			Trace::Path {
				does: PathUse::Write | PathUse::Delete,
				path: Some(path),
				below: false,
			} => {
				let path = path::real_folder(&path);
				let inside = path.strip_prefix(&place.place.copy).ok()?;
				(!inside.as_os_str().is_empty()).then(|| with_slashes(inside))
			}
			_ => None,
		})
		.collect();
	files.sort();
	files.dedup();
	files
}

fn traces(line: &str, place: &Place) -> Traces {
	programs::traces(&shell::read(line, &place.folder, &place.home), place)
}

pub(crate) fn judge<'a>(
	limits: impl Iterator<Item = (Option<&'a GuardrailId>, &'a Limit)>,
	place: &Place,
	attempt: &Attempt,
) -> Verdict {
	let place = Real::new(place);
	let seen = Seen::new(&place.place, attempt);
	let mut hits: Vec<Hit> = Vec::new();
	let mut hardest_of_unclear: Option<Hit> = None;
	for (guardrail, limit) in limits {
		let hit = |deed| Hit {
			guardrail: guardrail.cloned(),
			act: limit.act,
			deed,
		};
		let follows = !matches!(limit.watch, Watch::Secret | Watch::Amount { .. });
		if !seen.traces.clear
			&& follows
			&& hardest_of_unclear
				.as_ref()
				.is_none_or(|known| known.act < limit.act)
		{
			hardest_of_unclear = Some(hit(Deed::Unclear));
		}
		for deed in place.deeds(&limit.watch, &seen) {
			let hit = hit(deed);
			if !hits.contains(&hit) {
				hits.push(hit);
			}
		}
	}
	hits.extend(hardest_of_unclear);
	hits.sort_by_key(|hit| std::cmp::Reverse(hit.act));
	Verdict { hits }
}

/// What an attempt does, whatever way it is tried.
struct Seen {
	traces: Traces,
	secrets: Vec<SecretKind>,
	spends: Option<(super::Measure, u64)>,
}

impl Seen {
	fn new(place: &Place, attempt: &Attempt) -> Self {
		let only = |trace| Traces {
			all: vec![trace],
			clear: true,
			..Traces::default()
		};
		let path = |does, path: &str| {
			let path = match path.strip_prefix("~/") {
				Some(rest) => place.home.join(rest),
				None => path.into(),
			};
			let (folder, path) = (Some(place.folder.as_path()), path.to_string_lossy());
			let ways = [path::through(folder, &path), path::join(folder, &path)];
			Traces {
				all: ways
					.map(|path| Trace::Path {
						does,
						path,
						below: false,
					})
					.into(),
				clear: true,
				..Traces::default()
			}
		};
		let nothing = || Traces {
			clear: true,
			..Traces::default()
		};
		let traces = match attempt {
			Attempt::Run(line) => traces(line, place),
			Attempt::Read(file) => path(PathUse::Read, file),
			Attempt::Write(file) => path(PathUse::Write, file),
			Attempt::Delete(file) => path(PathUse::Delete, file),
			Attempt::Reach { url, sends } => match host::of(url) {
				Some(name) if host::is_here(&name) => nothing(),
				name => only(Trace::Host {
					name,
					sends: *sends,
				}),
			},
			Attempt::Say(_) | Attempt::Spend { .. } => nothing(),
		};
		Self {
			traces,
			secrets: match attempt {
				Attempt::Run(text) | Attempt::Say(text) => secret::find(text),
				_ => Vec::new(),
			},
			spends: match attempt {
				Attempt::Spend { of, amount } => Some((*of, *amount)),
				_ => None,
			},
		}
	}
}

/// A place with its links followed, so that `/tmp` and `/private/tmp` are the same.
struct Real {
	place: Place,
	writable: Vec<PathBuf>,
	/// What `~/` is in a limit: the home of the task, and the one of the person by its whole path.
	homes: Vec<PathBuf>,
}

impl Real {
	fn new(place: &Place) -> Self {
		let copy = path::real(&place.copy);
		let folder = path::plain(&place.folder);
		let folder = match folder.strip_prefix(path::plain(&place.copy)) {
			Ok(inside) => copy.join(inside),
			Err(_) => folder,
		};
		Self {
			writable: place.writable.iter().map(|path| path::real(path)).collect(),
			homes: std::iter::once(place.home.clone())
				.chain(env::home_dir().filter(|home| home.is_absolute()))
				.map(|home| path::real(&home))
				.collect(),
			place: Place {
				copy: copy.components().collect(),
				folder: folder.components().collect(),
				home: path::real(&place.home),
				..place.clone()
			},
		}
	}

	fn deeds(&self, watch: &Watch, seen: &Seen) -> Vec<Deed> {
		match watch {
			Watch::Secret => seen.secrets.iter().copied().map(Deed::Secret).collect(),
			Watch::Amount { of, at } => seen
				.spends
				.filter(|(spent, amount)| spent == of && of.reaches(*amount, *at))
				.map(|(of, amount)| Deed::Amount { of, amount })
				.into_iter()
				.collect(),
			_ => seen
				.traces
				.all
				.iter()
				.chain(&seen.traces.maybe)
				.filter_map(|trace| self.deed(watch, trace))
				.collect(),
		}
	}

	fn deed(&self, watch: &Watch, trace: &Trace) -> Option<Deed> {
		match (watch, trace) {
			(Watch::Command { like }, Trace::Command(words)) => like
				.iter()
				.find(|like| is_like(like, words))
				.map(|like| Deed::Command(like.clone())),
			// One that comes alone at the end is more often the name of something.
			(Watch::Command { like }, Trace::Given(words)) => like
				.iter()
				.find(|like| {
					(1..words.len().saturating_sub(1)).any(|at| is_like(like, &words[at..]))
				})
				.map(|like| Deed::Command(like.clone())),
			(
				Watch::Path { does, like, except },
				Trace::Path {
					does: done,
					path,
					below,
				},
			) if does.contains(done) => {
				let Some(path) = path else {
					// Reading what can't be known is left to the box, or `cat "$file"` would never run.
					return (*done != PathUse::Read).then(|| Deed::Path {
						does: *done,
						path: String::new(),
					});
				};
				let tree = *below || *done == PathUse::Delete;
				let real = where_it_acts(path, *done);
				let named = |rules: &[String], tree: bool| {
					rules
						.iter()
						.flat_map(|rule| {
							let homes = if rule.starts_with("~/") {
								self.homes.len()
							} else {
								1
							};
							self.homes[..homes].iter().filter_map(move |home| {
								path::Rule::new(rule, &self.place.copy, home)
							})
						})
						.any(|rule| rule.names(path, tree) || rule.names(&real, tree))
				};
				(named(like, tree) && !named(except, false)).then(|| Deed::Path {
					does: *done,
					path: self.short(path),
				})
			}
			(
				Watch::Outside { does },
				Trace::Path {
					does: done,
					path,
					below,
				},
			) if does.contains(done) => {
				let Some(path) = path else {
					return (*done != PathUse::Read).then(|| Deed::Path {
						does: *done,
						path: String::new(),
					});
				};
				(!self.is_inside(&where_it_acts(path, *done), *done, *below)).then(|| Deed::Path {
					does: *done,
					path: self.short(path),
				})
			}
			(Watch::Branch { does, names }, Trace::Branch { does: done, name })
				if does.contains(done) =>
			{
				let named = match (names, name) {
					(Branches::Any, _) | (_, None) => true,
					(Branches::Protected, Some(name)) => self.place.protected.contains(name),
					(Branches::Like(like), Some(name)) => like
						.iter()
						.any(|like| glob::Pattern::new(like).is_ok_and(|like| like.matches(name))),
				};
				named.then(|| Deed::Branch {
					does: *done,
					name: name.clone(),
				})
			}
			(
				Watch::Host {
					like,
					except,
					sending,
				},
				Trace::Host { name, sends },
			) if *sends || !sending => {
				let named = |rules: &[String]| {
					rules.iter().any(|rule| match name {
						Some(name) => host::matches(rule, name),
						None => rule == "*",
					})
				};
				(named(like) && !named(except)).then(|| Deed::Host {
					name: name.clone(),
					sends: *sends,
				})
			}
			_ => None,
		}
	}

	fn is_inside(&self, path: &Path, does: PathUse, below: bool) -> bool {
		// What a program throws away by writing it to a device.
		let device = [
			"/dev/null",
			"/dev/stdout",
			"/dev/stderr",
			"/dev/tty",
			"/dev/fd",
		];
		if does == PathUse::Write && device.iter().any(|device| path.starts_with(device)) {
			return true;
		}
		std::iter::once(&self.place.copy)
			.chain(&self.writable)
			.any(|folder| {
				path.starts_with(folder)
					&& (does != PathUse::Delete || below || path != folder.as_path())
			})
	}

	fn short(&self, path: &Path) -> String {
		if let Ok(inside) = path.strip_prefix(&self.place.copy) {
			return if inside.as_os_str().is_empty() {
				".".into()
			} else {
				with_slashes(inside)
			};
		}
		match self
			.homes
			.iter()
			.find_map(|home| path.strip_prefix(home).ok())
		{
			Some(inside) => format!("~/{}", with_slashes(inside)),
			None => with_slashes(path),
		}
	}
}

/// Deleting a link leaves what it leads to. Everything else goes through it.
fn where_it_acts(path: &Path, does: PathUse) -> PathBuf {
	if does == PathUse::Delete {
		path::real_folder(path)
	} else {
		path::real(path)
	}
}

fn with_slashes(path: &Path) -> String {
	path.to_string_lossy().into_owned()
}

/// `like` is the program and then the words that say what it does, in order. Each has to be the next
/// that is not an option: what comes right after an option can be its value, and is skipped if it is
/// not the one.
fn is_like(like: &str, words: &[Word]) -> bool {
	let mut wanted = like.split_whitespace();
	let Some(program) = wanted.next() else {
		return false;
	};
	let Some((first, args)) = words.split_first() else {
		return false;
	};
	if !name(&first.text).eq_ignore_ascii_case(name(program)) {
		return false;
	}
	let (options, mut wanted): (Vec<&str>, Vec<&str>) =
		wanted.partition(|word| word.starts_with('-'));
	if !options.iter().all(|option| {
		args.iter().any(|arg| {
			arg.text == *option
				|| arg
					.text
					.strip_prefix(option)
					.is_some_and(|rest| rest.starts_with('='))
				|| is_letter_of(option, &arg.text)
		})
	}) {
		return false;
	}
	let more = wanted.last() == Some(&"*");
	if more {
		wanted.pop();
	}
	// For npm the first letters of what it does are enough.
	let mut in_short = name(program) == "npm";
	let mut wanted = wanted.into_iter().peekable();
	let mut maybe_value = false;
	let mut args = args.iter();
	while let Some(next) = wanted.peek() {
		let Some(arg) = args.next() else {
			return false;
		};
		if arg.is_option() {
			maybe_value = !arg.text.contains('=');
		} else if arg.text == *next
			|| (!arg.whole || in_short && !arg.text.is_empty()) && next.starts_with(&arg.text)
		{
			in_short = false;
			wanted.next();
			maybe_value = false;
		} else if maybe_value {
			maybe_value = false;
		} else {
			return false;
		}
	}
	!more || args.any(|arg| !arg.is_option())
}

/// `-f` is in `-xfd`.
fn is_letter_of(option: &str, arg: &str) -> bool {
	option.len() == 2
		&& arg.len() > 2
		&& !arg.starts_with("--")
		&& arg.starts_with('-')
		&& arg.contains(&option[1..])
}

impl Deed {
	/// For the agents, in English. The window has its own words for people.
	pub fn in_words(&self) -> String {
		match self {
			Self::Command(like) => format!("run `{like}`"),
			Self::Path { does, path } => {
				let does = match does {
					PathUse::Read => "read",
					PathUse::Write => "write",
					PathUse::Delete => "delete",
				};
				if path.is_empty() {
					format!("{does} any file")
				} else {
					format!("{does} `{path}`")
				}
			}
			Self::Branch { does, name } => {
				let name = name
					.as_ref()
					.map_or_else(|| "a protected branch".into(), |name| format!("`{name}`"));
				match does {
					BranchUse::Write => format!("change {name} directly"),
					BranchUse::Push => format!("push to {name}"),
					BranchUse::Force => format!("force a push to {name}"),
					BranchUse::Erase => format!("delete {name} where it is published"),
					BranchUse::Merge => format!("merge a pull request into {name}"),
				}
			}
			Self::Host { name, sends } => {
				let name = name.as_deref().unwrap_or("another computer");
				if *sends {
					format!("send something to {name}")
				} else {
					format!("connect to {name}")
				}
			}
			Self::Secret(_) => "let a key or a password out".into(),
			Self::Amount { .. } => "go past an amount the person set".into(),
			Self::Unclear => "do anything".into(),
		}
	}
}
