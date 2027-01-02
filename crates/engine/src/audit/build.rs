use std::{
	path::Path,
	sync::Arc,
	time::{Duration, SystemTime},
};

use serde::{Deserialize, Serialize};

use super::{
	Check, CheckKind, Count, Facts, HandIn, Looked, Note, Opened, Run, What, check, facts::Role,
	hand_in::short,
};
use crate::{Changes, FileChange, limits::Hit};

/// What was asked, what was done, what was checked and what was not.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Audit {
	/// In the words of the person.
	pub asked: String,
	/// The last time that something in it could change.
	pub at: SystemTime,
	pub worked: Duration,
	/// What nobody has seen work. It only tells: nothing waits for it.
	pub unchecked: Vec<Unchecked>,
	pub checked: Vec<Checked>,
	pub changed: Changed,
	/// What the agent chose by itself.
	pub decided: Vec<Note>,
	/// From the last to the first.
	pub limits: Vec<Acted>,
	/// The agent has changed something after telling what it did, so its words can be old.
	pub behind: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Unchecked {
	/// To ask for this one. It stays the same while it is here.
	pub key: String,
	pub doubt: Doubt,
	/// The person asked to check it, and the agent has not answered yet.
	pub asked: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Doubt {
	/// The agent says that it did not try it.
	Said(Note),
	/// The agent says that it did, and nothing that ran proves it.
	Unproven(Note),
	/// It ended well, and then the code changed.
	Old(Proof),
	/// The last time it ended badly.
	Failed(Proof),
	/// The code changed and nothing was run.
	NothingRan,
	/// A guardrail that does not hold, or that held before the code changed.
	Guardrail(Arc<Looked>),
}

/// A check with the line that it comes from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Proof {
	pub check: Check,
	pub run: Arc<Run>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Checked {
	/// A check of the project that ended well.
	Ran(Proof),
	/// The words are of the agent. What ran and what was opened is what makes them count.
	Claim {
		note: Note,
		ran: Vec<Arc<Run>>,
		opened: Vec<Opened>,
	},
	/// Opened without a word about it.
	Opened(Vec<Opened>),
	/// A guardrail whose program ended well.
	Guardrail(Arc<Looked>),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Changed {
	pub added: usize,
	pub removed: usize,
	/// The ones that the agent explains.
	pub notes: Vec<ChangedFile>,
	/// The ones that it says nothing about.
	pub others: Vec<ChangedFile>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChangedFile {
	/// Empty in the ones that the agent does not explain.
	pub note: Note,
	pub path: String,
	pub added: usize,
	pub removed: usize,
}

/// A limit that acted, once for each thing that it saw.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Acted {
	pub hit: Hit,
	/// The last time.
	pub at: SystemTime,
	pub times: usize,
	/// What the person answered the last time, if it asked.
	pub allowed: Option<bool>,
}

impl Facts {
	/// Nothing of what the agent says counts as checked by itself. It needs a check that ended well, or
	/// something that was opened, after the last change of the code. What it does not prove is told as
	/// not checked, and what it admitted once stays until something proves it.
	pub fn audit(&self, changes: &Changes) -> Audit {
		let told = self.told();
		let (mut checked, mut unchecked) = self.runs();
		self.claims(&mut checked, &mut unchecked);
		let code = changes
			.files
			.iter()
			.any(|file| !matches!(Role::of(&file.path), Role::Prose | Role::Written));
		let ran = unchecked
			.iter()
			.any(|doubt| matches!(doubt.doubt, Doubt::Old(_) | Doubt::Failed(_)));
		if code && !ran && checked.is_empty() {
			unchecked.push(Doubt::NothingRan.into());
		}
		self.guardrails(&mut checked, &mut unchecked);
		self.mark_asked(&mut unchecked);
		Audit {
			asked: self.title(told.map(|(_, told)| told)),
			at: self
				.log
				.iter()
				.map(|fact| fact.at)
				.max()
				.unwrap_or(SystemTime::UNIX_EPOCH),
			worked: Duration::from_secs(self.worked),
			unchecked,
			checked,
			changed: changed(changes, told.map(|(_, told)| told)),
			decided: told.map_or_else(Vec::new, |(_, told)| told.decided.clone()),
			limits: self.limits(),
			behind: self.is_behind(),
		}
	}

	fn hand_ins(&self) -> impl Iterator<Item = (SystemTime, &HandIn)> {
		self.log.iter().filter_map(|fact| match &fact.what {
			What::HandedIn(told) => Some((fact.at, &**told)),
			_ => None,
		})
	}

	fn told(&self) -> Option<(SystemTime, &HandIn)> {
		self.hand_ins().last()
	}

	/// The agent can make the message of the person shorter, and not put words in their mouth.
	fn title(&self, told: Option<&HandIn>) -> String {
		let words = |text: &str| -> Vec<String> {
			text.split(|c: char| !c.is_alphanumeric())
				.filter(|word| !word.is_empty())
				.map(str::to_lowercase)
				.collect()
		};
		let said = words(&self.asked);
		let shorter = told.map(|told| &told.asked).filter(|asked| {
			let asked = words(asked);
			let mut said = said.iter();
			!asked.is_empty() && asked.iter().all(|word| said.any(|said| said == word))
		});
		short(shorter.unwrap_or(&self.asked), 160)
	}

	/// True when no change after it could alter what it said.
	fn is_fresh(&self, kind: CheckKind, (started, ended): (SystemTime, SystemTime)) -> bool {
		self.log.iter().all(|fact| {
			let What::Edited { path } = &fact.what else {
				return true;
			};
			match Role::of(path) {
				Role::Prose => true,
				Role::Written => fact.at <= ended,
				Role::Test if kind == CheckKind::Build => true,
				// It can read the code at any moment from its start, so that is the one that counts.
				Role::Test | Role::Code => fact.at < started,
			}
		})
	}

	/// The last time of each line, from the last to the first.
	fn last_runs(&self) -> Vec<&Arc<Run>> {
		let mut all: Vec<&Arc<Run>> = self
			.log
			.iter()
			.filter_map(|fact| match &fact.what {
				What::Ran(run) => Some(run),
				_ => None,
			})
			.collect();
		all.sort_by_key(|run| std::cmp::Reverse(run.started));
		let mut runs: Vec<&Arc<Run>> = Vec::new();
		for run in all {
			if !runs
				.iter()
				.any(|newer| newer.line == run.line && newer.folder == run.folder)
			{
				runs.push(run);
			}
		}
		runs
	}

	/// The checks of the project: the ones that hold now, and the ones that do not.
	fn runs(&self) -> (Vec<Checked>, Vec<Unchecked>) {
		let runs = self.last_runs();
		let (mut checked, mut unchecked) = (Vec::new(), Vec::new());
		for kind in CheckKind::ALL {
			let mut newest: Vec<Proof> = Vec::new();
			for run in &runs {
				let Some(check) = run.check(kind) else {
					continue;
				};
				let proof = Proof {
					check: check.clone(),
					run: Arc::clone(run),
				};
				if !newest.iter().any(|newer| newer.replaces(&proof)) {
					newest.push(proof);
				}
			}
			let (fresh, old): (Vec<_>, Vec<_>) = newest
				.into_iter()
				.partition(|proof| self.is_fresh(kind, proof.run.when()));
			// While it works an agent runs the same tests in many ways. One line says that they are old,
			// and it is about the one that says the most.
			let old = old
				.into_iter()
				.filter(|proof| proof.check.whole || fresh.is_empty())
				.max_by_key(|proof| (proof.check.whole, proof.run.started));
			for proof in fresh {
				if proof.check.good {
					checked.push(Checked::Ran(proof));
				} else {
					unchecked.push(Doubt::Failed(proof).into());
				}
			}
			unchecked.extend(old.map(|proof| {
				if proof.check.good {
					Doubt::Old(proof).into()
				} else {
					Doubt::Failed(proof).into()
				}
			}));
		}
		(checked, unchecked)
	}

	/// How the project's own check of this kind goes, told as the program of a guardrail would. It ends
	/// well only if all of it was seen to, after the last change.
	pub(crate) fn ends(&self, kind: CheckKind) -> Run {
		let (checked, unchecked) = self.runs();
		let good = checked.into_iter().find_map(|checked| match checked {
			Checked::Ran(proof) if proof.check.kind == kind && proof.check.whole => Some(proof.run),
			_ => None,
		});
		let bad = unchecked.into_iter().find_map(|doubt| match doubt.doubt {
			Doubt::Failed(proof) if proof.check.kind == kind => Some(proof.run),
			_ => None,
		});
		let is_over = |good: &Arc<Run>| bad.as_ref().is_none_or(|bad| bad.started < good.started);
		let (run, exit) = match (good.filter(is_over), &bad) {
			(Some(good), _) => (good, 0),
			(None, Some(bad)) => (bad.clone(), bad.exit.filter(|code| *code != 0).unwrap_or(1)),
			(None, None) => {
				let now = SystemTime::now();
				let name = format!("{kind:?}").to_lowercase();
				return Run::of_guardrail(&name, Path::new(""), (now, now), None, "");
			}
		};
		Run {
			exit: Some(exit),
			checks: Vec::new(),
			..Run::clone(&run)
		}
	}

	/// What the guardrails that are a program said. One that does not hold goes before anything else.
	fn guardrails(&self, checked: &mut Vec<Checked>, unchecked: &mut Vec<Unchecked>) {
		let mut broken = Vec::new();
		for fact in &self.log {
			let What::Looked(looked) = &fact.what else {
				continue;
			};
			// It can look at what is only read by people too.
			let is_last = self.log.iter().all(|fact| {
				let What::Edited { path } = &fact.what else {
					return true;
				};
				Role::of(path) != Role::Prose || fact.at < looked.run.started
			});
			if looked.is_good()
				&& !looked.outdated
				&& is_last
				&& self.is_fresh(CheckKind::Lint, looked.run.when())
			{
				checked.push(Checked::Guardrail(looked.clone()));
			} else {
				broken.push(Doubt::Guardrail(looked.clone()).into());
			}
		}
		unchecked.splice(0..0, broken);
	}

	/// What the agent says that it checked and what it says that it did not.
	fn claims(&self, checked: &mut Vec<Checked>, unchecked: &mut Vec<Unchecked>) {
		let opened: Vec<(SystemTime, &Opened)> = self
			.log
			.iter()
			.filter_map(|fact| match &fact.what {
				What::Opened(opened)
					if opened.good && self.is_fresh(CheckKind::Build, (fact.at, fact.at)) =>
				{
					Some((fact.at, opened))
				}
				_ => None,
			})
			.collect();
		let runs = self.last_runs();
		let mut named: Vec<&str> = Vec::new();
		let (mut proven, mut claims, mut doubts) = (Vec::new(), Vec::new(), Vec::new());
		if let Some((_, told)) = self.told() {
			for claim in &told.checked {
				let note = Note {
					what: claim.what.clone(),
					detail: claim.detail.clone(),
				};
				let since = self.admitted(&claim.what);
				let (mut ran, mut seen) = (Vec::new(), Vec::new());
				let all = claim.proof.iter().all(|proof| {
					let run = runs
						.iter()
						.find(|run| run.started > since && self.proves(run, proof));
					let page = opened
						.iter()
						.find(|(at, opened)| *at > since && is_page(proof, &opened.name));
					ran.extend(run.map(|run| Arc::clone(run)));
					seen.extend(page.map(|(_, opened)| *opened));
					run.is_some() || page.is_some()
				});
				if all && !claim.proof.is_empty() {
					named.extend(seen.iter().map(|opened| opened.name.as_str()));
					proven.push(key(&note.what));
					claims.push(Checked::Claim {
						note,
						ran,
						opened: seen.into_iter().cloned().collect(),
					});
				} else {
					doubts.push(Doubt::Unproven(note));
				}
			}
			doubts.extend(told.unchecked.iter().cloned().map(Doubt::Said));
		}
		// What it admitted before and does not tell any more.
		for (_, before) in self.hand_ins() {
			doubts.extend(before.unchecked.iter().cloned().map(Doubt::Said));
		}
		let mut keys: Vec<String> = Vec::new();
		let doubts = doubts.into_iter().map(Unchecked::from).filter(|doubt| {
			let new = !keys.contains(&doubt.key) && !proven.contains(&doubt.key);
			keys.push(doubt.key.clone());
			new
		});
		// What the agent says goes first: it is about what was asked.
		let of_runs = std::mem::take(unchecked);
		unchecked.extend(doubts);
		unchecked.extend(of_runs);
		checked.extend(claims);
		let silent: Vec<Opened> = opened
			.iter()
			.filter(|(_, opened)| !named.contains(&opened.name.as_str()))
			.map(|(_, opened)| (*opened).clone())
			.collect();
		if !silent.is_empty() {
			checked.push(Checked::Opened(silent));
		}
	}

	/// `npm test` is in `cd app && npm test 2>&1 | tail`.
	fn proves(&self, run: &Run, named: &str) -> bool {
		let holds = |check: &&Check| check.good && self.is_fresh(check.kind, run.when());
		if named.trim() == run.line {
			return !run.checks.is_empty() && run.checks.iter().all(|check| holds(&check));
		}
		let named = check::commands(named);
		run.checks
			.iter()
			.filter(holds)
			.any(|check| named.iter().any(|named| check.commands.contains(named)))
	}

	/// When the agent said for the last time that it had not tried something. What ran before that
	/// does not prove it.
	fn admitted(&self, what: &str) -> SystemTime {
		let what = key(what);
		self.hand_ins()
			.filter(|(_, told)| told.unchecked.iter().any(|note| key(&note.what) == what))
			.map(|(at, _)| at)
			.last()
			.unwrap_or(SystemTime::UNIX_EPOCH)
	}

	fn mark_asked(&self, unchecked: &mut [Unchecked]) {
		let told = self.told().map(|(at, _)| at);
		for fact in &self.log {
			if let What::AskedToCheck { key } = &fact.what
				&& told.is_none_or(|told| told < fact.at)
			{
				for doubt in &mut *unchecked {
					doubt.asked |= key.as_ref().is_none_or(|key| *key == doubt.key);
				}
			}
		}
	}

	fn limits(&self) -> Vec<Acted> {
		let mut acted: Vec<Acted> = Vec::new();
		for fact in self.log.iter().rev() {
			let What::Limit { hit, allowed } = &fact.what else {
				continue;
			};
			match acted.iter_mut().find(|acted| acted.hit == *hit) {
				Some(known) => known.times += 1,
				None => acted.push(Acted {
					hit: hit.clone(),
					at: fact.at,
					times: 1,
					allowed: *allowed,
				}),
			}
		}
		acted
	}
}

fn changed(changes: &Changes, told: Option<&HandIn>) -> Changed {
	let mut left: Vec<&FileChange> = changes.files.iter().map(|file| &**file).collect();
	let file = |note: Note, change: &FileChange| ChangedFile {
		note,
		path: change.path.clone(),
		added: change.added,
		removed: change.removed,
	};
	let mut notes = Vec::new();
	for note in told.iter().flat_map(|told| &told.changed) {
		// A note about a file that did not change tells something that did not happen.
		let path = note.file.trim_start_matches("./");
		if let Some(at) = left.iter().position(|change| change.path == path) {
			let words = Note {
				what: note.what.clone(),
				detail: note.detail.clone(),
			};
			notes.push(file(words, left.remove(at)));
		}
	}
	Changed {
		added: changes.files.iter().map(|file| file.added).sum(),
		removed: changes.files.iter().map(|file| file.removed).sum(),
		notes,
		others: left
			.into_iter()
			.map(|change| file(Note::default(), change))
			.collect(),
	}
}

/// What makes two notes the same one, though they are not written exactly the same.
fn key(what: &str) -> String {
	what.split(|c: char| !c.is_alphanumeric())
		.filter(|word| !word.is_empty())
		.collect::<Vec<_>>()
		.join(" ")
		.to_lowercase()
}

fn is_page(proof: &str, name: &str) -> bool {
	let tidy = |text: &str| {
		text.trim()
			.trim_start_matches("./")
			.trim_end_matches('/')
			.to_owned()
	};
	tidy(proof) == tidy(name)
}

impl Proof {
	/// True when after this one there is no need to look at `old`, which ran before.
	fn replaces(&self, old: &Self) -> bool {
		if self.run.folder != old.run.folder {
			return false;
		}
		if self.check.commands == old.check.commands {
			return true;
		}
		let same_tool = old.check.tools.is_empty()
			|| self.check.tools.is_empty()
			|| old
				.check
				.tools
				.iter()
				.any(|tool| self.check.tools.contains(tool));
		// Two whole ones, and the last with less tests: it is another set of them.
		let fewer = old.check.whole
			&& match (self.check.count, old.check.count) {
				(Some(new @ Count::Tests { .. }), Some(old)) => new.total() < old.total(),
				_ => false,
			};
		self.check.whole && same_tool && !fewer
	}
}

impl Count {
	pub fn total(self) -> u32 {
		match self {
			Self::Tests {
				passed,
				failed,
				skipped,
			} => passed + failed + skipped,
			Self::Problems { errors, warnings } => errors + warnings,
		}
	}
}

impl From<Doubt> for Unchecked {
	fn from(doubt: Doubt) -> Self {
		let key = match &doubt {
			Doubt::Said(note) | Doubt::Unproven(note) => key(&note.what),
			Doubt::Old(proof) | Doubt::Failed(proof) => format!("ran: {}", proof.run.line),
			Doubt::NothingRan => "ran: nothing".into(),
			Doubt::Guardrail(looked) => format!("guardrail: {}", looked.guardrail.0),
		};
		Self {
			key,
			doubt,
			asked: false,
		}
	}
}

impl Audit {
	/// The message to the agent when the person wants something checked: one, or all with nothing. It
	/// is not in it if what was asked is already checked.
	pub fn ask_to_check(&self, key: Option<&str>) -> Option<String> {
		let list: Vec<String> = self
			.unchecked
			.iter()
			.filter(|doubt| key.is_none_or(|key| key == doubt.key))
			.map(|doubt| match &doubt.doubt {
				Doubt::Said(note) | Doubt::Unproven(note) if note.detail.is_empty() => {
					format!("- {}", note.what)
				}
				Doubt::Said(note) | Doubt::Unproven(note) => {
					format!("- {}: {}", note.what, note.detail)
				}
				Doubt::Old(proof) => format!(
					"- `{}` ended well, but the code changed after it. Run it again.",
					proof.run.line
				),
				Doubt::Failed(proof) => format!(
					"- `{}` ended badly. Find out why and run it again.",
					proof.run.line
				),
				Doubt::NothingRan => {
					"- Nothing has been run since the change. Run what the project has for it."
						.into()
				}
				Doubt::Guardrail(looked) => looked.for_agent(),
			})
			.collect();
		(!list.is_empty()).then(|| {
			format!(
				"The person asks you to check this:\n\n{}\n\nTry it for real: run a test that covers it, or open it \
				 and look at it. If it fails, fix it. Then write {} again, with each one in `checked` with the same \
				 `what` and its proof. If you can't check one, leave it in `unchecked` and say why.",
				list.join("\n"),
				HandIn::FILE
			)
		})
	}
}
