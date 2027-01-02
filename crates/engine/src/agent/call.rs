//! What is known of a call to a tool, which comes in pieces, and the steps that are drawn of it.

use std::{
	path::{Path, PathBuf},
	time::Duration,
};

use agent_client_protocol_schema::v1::{
	Diff, Meta, ToolCallContent, ToolCallStatus, ToolCallUpdateFields, ToolKind,
};
use serde_json::Value;

use super::{
	codex,
	lines::Lines,
	outcome::{failure, outcome},
	story::{one_line, text},
};
use crate::{
	CodeLine, CodeText, Outcome, Step,
	audit::test_counts,
	others::words,
	syntax::{Pieces, Syntax, line_without_end},
	tools, untrusted,
};

#[derive(Default)]
pub(super) struct Call {
	pub(super) kind: ToolKind,
	pub(super) name: String,
	pub(super) title: String,
	pub(super) command: Option<String>,
	/// What it looks for, or the page it opens.
	pub(super) what: Option<String>,
	pub(super) paths: Vec<PathBuf>,
	pub(super) changes: Vec<(String, Lines)>,
	pub(super) erases: Vec<PathBuf>,
	pub(super) output: String,
	pub(super) said: String,
	/// The last lines of an edit that has not ended.
	pub(super) written: Vec<(u32, CodeText)>,
	pub(super) exit: Option<i64>,
	pub(super) end: Option<End>,
	pub(super) compacts: bool,
	/// It goes on by itself behind the agent, and how it ends is not known.
	pub(super) behind: bool,
	pub(super) since: Duration,
	pub(super) until: Option<Duration>,
	pub(super) entry: Option<usize>,
	pub(super) steps: Vec<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum End {
	Well,
	Badly,
	Refused,
	Interrupted,
}

/// What is kept of what a command prints: enough to find how it ended.
pub(super) const OUTPUT: usize = 64 * 1024;

pub(super) enum Drawn {
	/// It is too soon to tell.
	Nothing,
	Look,
	Steps(Vec<Step>),
}

/// Where the agent works.
pub(super) struct Folder {
	pub(super) given: PathBuf,
	/// Without links: agents tell paths either way.
	pub(super) real: PathBuf,
}

impl Call {
	pub(super) fn learn(
		&mut self,
		fields: ToolCallUpdateFields,
		meta: Option<&Meta>,
		folder: &Folder,
		now: Duration,
		refused: bool,
	) {
		if let Some(kind) = fields.kind {
			self.kind = kind;
		}
		if let Some(name) = fields.name {
			self.name = name;
		}
		if let Some(title) = fields.title {
			self.title = title;
		}
		if let Some(places) = fields.locations.filter(|places| !places.is_empty()) {
			self.paths = places.into_iter().map(|place| place.path).collect();
		}
		if let Some(input) = fields.raw_input {
			self.learn_input(&input, now);
		}
		self.learn_content(fields.content.unwrap_or_default(), folder);
		if let Some(output) = fields.raw_output {
			self.exit = self.exit.or(output["exit_code"].as_i64());
			if self.output.is_empty()
				&& let Some(text) = output["formatted_output"].as_str()
			{
				self.output = text.into();
			}
		}
		let meta = |path: &[&str]| {
			let (first, rest) = path.split_first()?;
			rest.iter()
				.try_fold(meta?.get(*first)?, |value, key| value.get(key))
		};
		if let Some(all) = meta(&["terminal_output", "data"]).and_then(Value::as_str) {
			self.output = all.into();
		}
		if let Some(more) = meta(&["terminal_output_delta", "data"]).and_then(Value::as_str) {
			self.output.push_str(more);
		}
		keep_end(&mut self.output, OUTPUT);
		self.exit = meta(&["terminal_exit", "exit_code"])
			.and_then(Value::as_i64)
			.or(self.exit);
		if self.name == tools::RUN {
			self.kind = ToolKind::Execute;
			self.output = words::unframed(&self.said).to_owned();
		}
		self.compacts |= self.name == "compact"
			|| self.kind == ToolKind::Think && self.title == "Compact conversation"
			|| meta(&["contextCompaction"]).is_some();

		let not_run = meta(&["claudeCode", "nonExecutionKind"]).and_then(Value::as_str);
		self.end = match (self.end, fields.status) {
			(Some(End::Interrupted), _) => self.end,
			(_, Some(ToolCallStatus::Completed)) => Some(End::Well),
			(_, Some(ToolCallStatus::Failed)) => Some(match not_run {
				Some("interrupted" | "cancelled") => End::Interrupted,
				Some(_) => End::Refused,
				None if refused || self.said.starts_with("Permission denied") => End::Refused,
				None => End::Badly,
			}),
			(end, _) => end,
		};
	}

	pub(super) fn learn_input(&mut self, input: &Value, now: Duration) {
		let command = match &input["command"] {
			Value::String(command) => Some(command.clone()),
			Value::Array(words) => {
				let words: Vec<_> = words.iter().filter_map(Value::as_str).collect();
				Some(words.join(" "))
			}
			_ => None,
		};
		self.behind |= input["run_in_background"] == true;
		if let Some(command) = command.filter(|command| !command.trim().is_empty()) {
			if self.command.is_none() {
				// Until here it was writing it.
				self.since = now;
			}
			self.command = Some(codex::line(&command).unwrap_or(command));
		}
		let what = ["pattern", "query", "url"]
			.iter()
			.find_map(|key| input[*key].as_str());
		if let Some(what) = what {
			self.what = Some(what.into());
		}
	}

	pub(super) fn learn_content(&mut self, content: Vec<ToolCallContent>, folder: &Folder) {
		let mut changes: Vec<(String, Lines)> = Vec::new();
		let mut erases = Vec::new();
		let mut said = String::new();
		for content in content {
			match content {
				ToolCallContent::Diff(diff) => {
					let path = folder.show(&diff.path);
					let kind = diff.meta.as_ref().and_then(|meta| meta.get("kind"));
					if kind.and_then(Value::as_str) == Some("delete") {
						erases.push(diff.path.clone());
					}
					let old = diff.old_text.as_deref().unwrap_or_default();
					let lines = Lines::between(old, &diff.new_text);
					// Only the first file is shown while it is written.
					if self.end.is_none() && changes.is_empty() {
						self.written = folder.written(&diff.path, old, &diff.new_text);
					}
					// An edit in several places of a file comes in pieces.
					match changes.iter_mut().find(|(changed, _)| *changed == path) {
						Some((_, all)) => *all = all.and(lines),
						None => changes.push((path, lines)),
					}
				}
				ToolCallContent::Content(content) => {
					if let Some(text) = text(&content.content) {
						said.push_str(text);
						said.push('\n');
					}
				}
				_ => {}
			}
		}
		if !changes.is_empty() {
			self.changes = changes;
			self.erases = erases;
		}
		if !said.is_empty() {
			keep_end(&mut said, OUTPUT);
			// One that takes too long is sent there without anybody asking for it.
			self.behind |= said.starts_with("Command running in background with ID");
			self.said = said;
		}
	}

	pub(super) fn steps(&self, now: Duration, folder: &Folder) -> Drawn {
		let seconds = self
			.until
			.unwrap_or(now)
			.saturating_sub(self.since)
			.as_secs_f32();
		let other = |outcome| Step::Other {
			title: one_line(&self.title),
			outcome,
			seconds,
		};
		let steps = match (self.kind, self.end) {
			(_, Some(End::Refused)) => {
				vec![Step::Stopped {
					line: self.subject(folder),
				}]
			}
			(ToolKind::Edit, None) => {
				let path = match (self.changes.first(), self.paths.first()) {
					(Some((path, _)), _) => path.clone(),
					(None, Some(path)) => folder.show(path),
					(None, None) => return Drawn::Nothing,
				};
				let added = self.changes.first().map_or(0, |(_, lines)| lines.added);
				vec![Step::Writing {
					path,
					added,
					lines: self.written.clone(),
				}]
			}
			(ToolKind::Delete | ToolKind::Move, None) => return Drawn::Nothing,
			(ToolKind::Edit | ToolKind::Delete | ToolKind::Move, Some(End::Well)) => {
				let mut changes = self.changes.clone();
				if changes.is_empty() {
					let paths = self
						.paths
						.iter()
						.map(|path| (folder.show(path), Lines::default()));
					changes.extend(paths);
				}
				if changes.is_empty() {
					return Drawn::Steps(vec![other(self.outcome())]);
				}
				let edit = |(path, lines): (String, Lines)| Step::Edit {
					path,
					added: lines.added,
					removed: lines.removed,
					seconds,
				};
				changes.into_iter().map(edit).collect()
			}
			(ToolKind::Edit | ToolKind::Delete | ToolKind::Move, _) => vec![Step::Other {
				title: self.subject(folder),
				outcome: self.outcome(),
				seconds,
			}],
			_ if self.runs() => vec![match self.tests(folder) {
				Some((passed, failed)) => Step::Tests {
					line: self.line(),
					passed,
					failed,
					seconds,
				},
				None => Step::Command {
					line: self.line(),
					outcome: self.outcome(),
					seconds,
				},
			}],
			(ToolKind::Execute, None) => return Drawn::Nothing,
			(ToolKind::Read | ToolKind::Search, None) => return Drawn::Nothing,
			(ToolKind::Read | ToolKind::Search, _) => return Drawn::Look,
			(ToolKind::Fetch, _) => vec![Step::Web {
				what: self.looks_for(),
				seconds,
			}],
			_ => vec![other(self.outcome())],
		};
		Drawn::Steps(steps)
	}

	/// Codex says of `ls` that it reads and of `rg` that it searches, with a title in its own words.
	pub(super) fn runs(&self) -> bool {
		self.command.is_some()
			&& match self.kind {
				ToolKind::Execute | ToolKind::Search => true,
				ToolKind::Read => self.paths.is_empty(),
				_ => false,
			}
	}

	/// The counts of a run of tests that came to its end.
	pub(super) fn tests(&self, folder: &Folder) -> Option<(usize, usize)> {
		let end = self.end?;
		if self.behind || end == End::Interrupted {
			return None;
		}
		let line = self.command.as_deref()?;
		let output = match self.output.trim() {
			"" => &self.said,
			_ => &self.output,
		};
		let exit = self.exit.unwrap_or(i64::from(end != End::Well));
		test_counts(line, &folder.given, exit as i32, output)
	}

	pub(super) fn outcome(&self) -> Option<Outcome> {
		let end = self.end?;
		let good = self.went_well();
		let text = match end {
			End::Interrupted => String::new(),
			_ if self.command.is_some() => outcome(&self.output, good),
			_ if good => String::new(),
			_ => failure(&self.said),
		};
		Some(Outcome { text, good })
	}

	pub(super) fn went_well(&self) -> bool {
		self.end == Some(End::Well) && self.exit.unwrap_or_default() == 0
	}

	pub(super) fn line(&self) -> String {
		one_line(self.command.as_deref().unwrap_or(&self.title))
	}

	pub(super) fn looks_for(&self) -> String {
		one_line(self.what.as_deref().unwrap_or(&self.title))
	}

	/// What it was going to touch.
	pub(super) fn subject(&self, folder: &Folder) -> String {
		match (&self.command, self.changes.first(), self.paths.first()) {
			(Some(_), _, _) => self.line(),
			(_, Some((path, _)), _) => path.clone(),
			(_, _, Some(path)) => folder.show(path),
			_ => one_line(&self.title),
		}
	}
}

/// What the agent does for itself, which is shown in another way or not worth a line.
pub(super) fn is_hidden(call: &Call) -> bool {
	const HIDDEN: [&str; 11] = [
		"AskUserQuestion",
		"EnterPlanMode",
		"ExitPlanMode",
		"TodoWrite",
		"TodoRead",
		"TaskCreate",
		"TaskUpdate",
		"TaskList",
		"TaskGet",
		"ToolSearch",
		"request_user_input",
	];
	call.compacts || call.kind == ToolKind::SwitchMode || HIDDEN.contains(&call.name.as_str())
}

/// Whether it comes from an agent that works for the one the person talks to.
pub(super) fn from_helper(meta: &Option<Meta>) -> bool {
	let helper = meta
		.as_ref()
		.and_then(|meta| meta.get("claudeCode")?.get("parentToolUseId"));
	helper.is_some_and(Value::is_string)
}

/// Forgets the start of what is too long.
pub(super) fn keep_end(text: &mut String, most: usize) {
	// Not each time something arrives, but when there is enough to take away.
	if text.len() > most * 2 {
		let mut start = text.len() - most;
		while !text.is_char_boundary(start) {
			start += 1;
		}
		text.drain(..start);
	}
}

impl Folder {
	pub(super) fn new(folder: &Path) -> Self {
		Self {
			given: folder.to_owned(),
			real: folder.canonicalize().unwrap_or_else(|_| folder.to_owned()),
		}
	}

	/// The path from the folder, or the whole path when it is outside.
	pub(super) fn show(&self, path: &Path) -> String {
		let inside = path
			.strip_prefix(&self.given)
			.or_else(|_| path.strip_prefix(&self.real));
		match inside {
			Ok(inside) if inside.as_os_str().is_empty() => ".".into(),
			Ok(inside) => inside.to_string_lossy().into_owned(),
			Err(_) => path.to_string_lossy().into_owned(),
		}
	}

	/// The agent can name any file of the computer: only those of the folder are opened.
	pub(super) fn read(&self, path: &Path) -> Option<(String, String)> {
		const LARGEST: u64 = 2 * 1024 * 1024;
		let real = self.real.join(path).canonicalize().ok()?;
		let inside = real.strip_prefix(&self.real).ok()?;
		let text = untrusted::read(&self.real, inside, LARGEST).ok()?;
		Some((self.show(&real), String::from_utf8(text).ok()?))
	}

	/// The last lines that an edit writes, numbered as they are in the file. None when it is not known
	/// where in the file they go.
	pub(super) fn written(&self, path: &Path, old: &str, new: &str) -> Vec<(u32, CodeText)> {
		const SHOWN: usize = 5;
		let (whole, before) = if old.is_empty() {
			(new.to_owned(), 0)
		} else {
			let Some((_, text)) = self.read(path) else {
				return Vec::new();
			};
			// Before it is written the file has the old words, and after it the new ones, which can
			// have the old ones inside.
			let written = text.find(new).filter(|_| new.contains(old));
			let (at, whole) = match (written, text.find(old), text.find(new)) {
				(Some(at), _, _) | (None, None, Some(at)) => (at, None),
				(None, Some(at), _) => (at, Some(text.replacen(old, new, 1))),
				(None, None, None) => return Vec::new(),
			};
			let before = text[..at].matches('\n').count();
			(whole.unwrap_or(text), before)
		};
		let part = Lines::new_part(old, new);
		let first = before + part.end.saturating_sub(SHOWN).max(part.start);
		let last = before + part.end;
		let name = self.show(path);
		let syntax = Syntax::of_file(&name, &whole, None);
		let pieces = syntax.map_or_else(Vec::new, |it| it.pieces(&whole, 0..whole.len()));
		let mut pieces = Pieces::new(&pieces);
		let mut start = 0;
		let mut lines = Vec::new();
		for (at, line) in whole.split_inclusive('\n').enumerate().take(last) {
			let code = pieces.line(&whole, start..start + line_without_end(line).len());
			start += line.len();
			if at >= first {
				lines.push((at as u32 + 1, code));
			}
		}
		lines
	}

	pub(super) fn line(&self, path: &Path, number: u32) -> Option<CodeLine> {
		let (path, text) = self.read(path)?;
		let code = text.lines().nth(number.checked_sub(1)? as usize)?;
		Some(code_line(path, number, code))
	}

	/// The first line that a change touches.
	pub(super) fn changed_line(&self, diff: &Diff) -> Option<CodeLine> {
		let old = diff.old_text.as_deref().filter(|old| !old.is_empty())?;
		let (path, text) = self.read(&diff.path)?;
		let before = text[..text.find(old)?].matches('\n').count();
		let same = old
			.lines()
			.zip(diff.new_text.lines())
			.take_while(|(a, b)| a == b)
			.count();
		let number = before + same;
		let code = text.lines().nth(number)?;
		Some(code_line(path, number as u32 + 1, code))
	}
}

pub(super) fn code_line(path: String, number: u32, code: &str) -> CodeLine {
	let code = CodeText {
		text: code.into(),
		spans: Vec::new(),
	};
	CodeLine { path, number, code }
}
