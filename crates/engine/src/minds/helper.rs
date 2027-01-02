//! What only the bot that comes with Astreo does: it knows what goes on in it, and changes it when
//! the person asks.

use std::{
	collections::VecDeque,
	env,
	fmt::Write,
	fs, io,
	path::{Path, PathBuf},
	sync::{
		atomic::{AtomicBool, Ordering},
		mpsc,
	},
	time::{Duration, Instant, SystemTime},
};

use serde_json::Value;

use super::{
	act::{self, Hands},
	inputs::{
		AddProject, FindFolder, Guardrails, Lets, MakeBot, NewProject, Overview, RemoveGuardrail,
		SetGuardrail, read,
	},
	less,
	look::{hide, short},
	scene::date,
};
use crate::{
	Agent, BotId, Entry, Failure, HarnessFailure, Need, ProjectFailure, ProjectId, Task, TaskId,
	TaskState, TasksAtOnce,
	agent::{Now, Trouble},
	bots::{
		Ability, Heard, Leave, NewBot, Piece, Power, Verdict, Voice, Why, begins_with_yes, is_never,
	},
	engine::State,
	forge,
	git::{self, GitError},
	harnesses::Change,
	limits::{Check, Guardrail, GuardrailId, Name, Proposal, Scope, Starting},
	pulls::{Pull, Waits},
	reach::of_task,
	welcome::WriterState,
};

const MOST_TASKS: usize = 60;
const MOST_FILES: usize = 60;
const MOST_FOLDERS: usize = 12;
const MOST_LOOKED_AT: usize = 20_000;
const LONGEST_LOOK: Duration = Duration::from_secs(8);
const DEEPEST: usize = 5;
const MOST_POWERS: usize = 12;
const LONGEST_NAME: usize = 60;

const NO_PERSON: &str =
	"Only when the person asks for it in this conversation, and now nobody did.";
const CLOSING: &str = "Astreo is closing.";

pub(super) fn act(hands: &Hands, tool: &str, input: Value) -> Result<String, String> {
	if !hands.kind.helper {
		return Err("There is no such tool.".into());
	}
	match tool {
		"overview" => {
			let asked: Overview = read(input)?;
			hands.step(&asked.step, || {
				hands.voice.look(overview).ok_or(CLOSING.into())
			})
		}
		"find_folder" => {
			let asked: FindFolder = read(input)?;
			hands.step(&asked.step, || find_folder(hands, &asked.name))
		}
		"add_project" => add_project(hands, read(input)?),
		"new_project" => new_project(hands, read(input)?),
		"guardrails" => {
			let asked: Guardrails = read(input)?;
			let (project, _) = hands.project(&asked.project)?;
			hands.step(&asked.step, || {
				let all = hands.voice.look(move |state, _| guardrails(state, project));
				all.unwrap_or_else(|| Err(CLOSING.into()))
			})
		}
		"set_guardrail" => set_guardrail(hands, read(input)?),
		"remove_guardrail" => remove_guardrail(hands, &read(input)?),
		_ => Err("There is no such tool.".into()),
	}
}

fn agent_name(agent: Agent) -> &'static str {
	match agent {
		Agent::Claude => "Claude Code",
		Agent::Codex => "Codex",
		Agent::Cursor => "Cursor",
	}
}

/// How a task is, and what it waits for.
fn how(state: &State, task: &Task) -> String {
	let desk = state.places.desk(task.id);
	let trouble = desk.and_then(|desk| match &desk.now {
		Now::Idle { trouble } | Now::Gone { trouble } => trouble.as_ref(),
		_ => None,
	});
	if let Some(trouble) = trouble {
		return match trouble {
			Trouble::SignedOut => "stopped: the person has to sign in to its agent".into(),
			Trouble::NoQuota { .. } => "stopped: its agent has no quota left for now".into(),
			Trouble::Offline => "stopped: there is no network".into(),
			_ => {
				"stopped: its agent had a problem, and the person can try again in the task".into()
			}
		};
	}
	if desk.is_some_and(|desk| desk.halt.is_some()) {
		return "stopped: its agent could not start, and the task says why".into();
	}
	if desk.is_some_and(|desk| desk.waits) {
		return "in line: it starts when another task ends".into();
	}
	match &task.state {
		TaskState::Working { doing } if doing.is_empty() => "its agent is at it".into(),
		TaskState::Working { doing } => format!("its agent is at it: {}", short(doing, 100)),
		TaskState::Waiting(Need::Answer) => {
			let talk = state.data.conversations.get(&task.id);
			match talk.and_then(|talk| talk.open_question()) {
				Some(question) => {
					format!(
						"WAITS for the person to answer: {}",
						short(&question.text, 300)
					)
				}
				None => "WAITS for an answer of the person".into(),
			}
		}
		TaskState::Waiting(Need::Plan) => "WAITS for the person to approve its plan".into(),
		TaskState::Waiting(Need::Review { question: false }) => {
			"finished: WAITS for the person to review it".into()
		}
		TaskState::Waiting(Need::Review { question: true }) => {
			"finished: WAITS for the person to review it, and it asks something".into()
		}
		TaskState::Paused => "paused by the person".into(),
		TaskState::Sent => "its pull request is out".into(),
		TaskState::Done => "done".into(),
	}
}

fn of_pull(pull: &Pull) -> Option<String> {
	let opened = pull.opened.as_ref()?;
	let mut text = format!("pull request #{}", opened.number);
	text.push_str(match opened.state {
		forge::State::Open => ", open",
		forge::State::Draft => ", a draft",
		forge::State::Merged { .. } => ", merged",
		forge::State::Closed => ", closed without merging",
	});
	if let Some(read) = &opened.read {
		let waits = Waits::of(read);
		if waits.failing > 0 {
			_ = write!(text, ", {} checks fail", waits.failing);
		}
		if waits.changes_requested {
			text.push_str(", they ask for changes");
		}
		if waits.conflicts {
			text.push_str(", it has conflicts");
		}
		if waits.comments > 0 {
			_ = write!(text, ", {} comments without an answer", waits.comments);
		}
		if waits.mergeable {
			text.push_str(", approved and ready to merge");
		}
	}
	if pull.trouble.is_some() {
		text.push_str(
			", and the last thing the person asked for could not be done: the task says why",
		);
	}
	Some(text)
}

fn line(state: &State, task: &Task) -> String {
	let mut text = format!(
		"- task {}: {} ({}), {}",
		task.id.0,
		short(&task.title, 120),
		agent_name(task.agent),
		how(state, task)
	);
	if let Some(pull) = state.pulls.pull(task.id).and_then(of_pull) {
		_ = write!(text, "; {pull}");
	}
	text
}

pub(super) fn tasks(
	voice: &Voice,
	project: ProjectId,
	task: Option<i64>,
) -> Result<String, String> {
	let text = voice.look(move |state, _| {
		let known = state.data.world.project(project)?;
		let Some(number) = task else {
			let lines = known.tasks.iter().take(MOST_TASKS);
			let mut text: Vec<String> = lines.map(|task| line(state, task)).collect();
			if known.tasks.len() > MOST_TASKS {
				text.push(format!("[and {} more]", known.tasks.len() - MOST_TASKS));
			}
			return Some(match text.is_empty() {
				true => "It has no tasks.".into(),
				false => text.join("\n"),
			});
		};
		let id = TaskId(number);
		let task = known.tasks.iter().find(|task| task.id == id)?;
		let talk = state.data.conversations.get(&id);
		let mut text = format!(
			"{}\n{}",
			line(state, task),
			of_task(task, talk.map(|it| &**it))
		);
		if let Some(changes) = state.data.changes.get(&id) {
			text.push_str("It has changed:\n");
			for file in changes.files.iter().take(MOST_FILES) {
				_ = writeln!(text, "{} (+{} -{})", file.path, file.added, file.removed);
			}
			if changes.files.len() > MOST_FILES {
				_ = writeln!(
					text,
					"[and {} files more]",
					changes.files.len() - MOST_FILES
				);
			}
		}
		Some(text)
	});
	match text {
		// What an agent or a person wrote in a task may have a key in it.
		Some(Some(text)) => Ok(hide(&text)),
		Some(None) => Err("There is no such task in that project.".into()),
		None => Err(CLOSING.into()),
	}
}

fn overview(state: &State, bot: BotId) -> String {
	let mut text = String::new();
	let world = &state.data.world;
	if world.projects.is_empty() {
		text.push_str("There are no projects yet.\n");
	}
	for project in &world.projects {
		_ = writeln!(text, "## Project {}: {}", project.id.0, project.name);
		let read = Power::Read {
			project: project.id,
		};
		if state.bot_could(bot, &read, SystemTime::now()) != Verdict::Yes {
			text.push_str("The person does not want you to look in it by yourself.\n");
			continue;
		}
		if let Some(theirs) = state.theirs(project.id) {
			_ = writeln!(text, "It is of others, {} on GitHub.", theirs.project);
		}
		if project.missing {
			text.push_str("Its folder is not where it was.\n");
		} else if !project.git {
			text.push_str("Its folder has no git, so no tasks can be opened in it.\n");
		}
		let left = project
			.tasks
			.iter()
			.filter(|task| task.state != TaskState::Done);
		let mut count = 0;
		for task in left.take(MOST_TASKS) {
			count += 1;
			_ = writeln!(text, "{}", line(state, task));
		}
		if count == 0 {
			text.push_str("No tasks are open.\n");
		}
	}
	text.push_str("## Agents\n");
	for agent in [Agent::Claude, Agent::Codex] {
		let how = match state.writer(agent) {
			None => continue,
			Some(WriterState::Missing) => "not installed in this computer",
			Some(WriterState::TooOld { .. }) => "installed, but too old for Astreo",
			Some(WriterState::Broken) => "installed, but it does not answer",
			Some(WriterState::SignedOut { .. }) => "the person has not signed in",
			Some(WriterState::SigningIn) => "the person is signing in",
			Some(WriterState::Ready { .. }) => "ready",
		};
		_ = writeln!(text, "- {}: {how}", agent_name(agent));
	}
	text.push_str("## Limits\n");
	let (caps, TasksAtOnce(tasks)) = (&state.settings.caps, state.settings.tasks_at_once);
	_ = writeln!(
		text,
		"- {tasks} tasks and {} bots work at the same time at most",
		caps.bots_at_once
	);
	for agent in [Agent::Claude, Agent::Codex] {
		if state.writer(agent).is_none() {
			continue;
		}
		_ = write!(
			text,
			"- {} stops at {} % of what the person's plan gives in a week",
			agent_name(agent),
			caps.week(agent).stop
		);
		let spent = state.accounts.week(agent);
		_ = match spent.map(|week| (week.used.round(), week.renews_at)) {
			Some((used, Some(at))) => {
				writeln!(text, ". It is at {used} %, and renews {}", date(at))
			}
			Some((used, None)) => writeln!(text, ". It is at {used} %"),
			None => writeln!(text),
		};
	}
	if let Some(tokens) = caps.task_tokens {
		_ = writeln!(text, "- each task stops at {tokens} tokens");
	}
	if let Some(times) = caps.same_failure {
		_ = writeln!(text, "- a task stops when the same fails {times} times");
	}
	let softer = &state.data.harnesses.softer;
	if !softer.is_empty() {
		_ = writeln!(
			text,
			"- {} changes of guardrails WAIT for the person's yes in the harness of their project",
			softer.len()
		);
	}
	hide(&text)
}

/// The folder of a path that a model wrote, if it can be a project.
pub(super) fn folder(path: &str, data: &Path) -> Result<PathBuf, String> {
	let home = env::home_dir().unwrap_or_default();
	let path = path.trim();
	let path = match path.strip_prefix('~') {
		Some("" | "/") => home.clone(),
		Some(rest) if rest.starts_with('/') => home.join(&rest[1..]),
		_ => PathBuf::from(path),
	};
	if !path.is_absolute() {
		return Err("Write the whole path.".into());
	}
	let real = path
		.canonicalize()
		.map_err(|_| "There is no folder there.".to_owned())?;
	if !real.is_dir() {
		return Err("That is not a folder.".into());
	}
	let home = home.canonicalize().unwrap_or(home);
	if home.starts_with(&real) {
		return Err(
			"That folder has everything of the person in it: it can't be a project.".into(),
		);
	}
	let data = data.canonicalize().unwrap_or(data.to_owned());
	let in_home = real.strip_prefix(&home).unwrap_or(&real);
	let first = in_home.iter().next().unwrap_or_default();
	let hidden = in_home
		.iter()
		.any(|part| part.to_string_lossy().starts_with('.'));
	if real.starts_with(&data) || data.starts_with(&real) || hidden || first == "Library" {
		return Err("That folder is of the system or of a program: it can't be a project.".into());
	}
	Ok(real)
}

/// Whether the person wrote this path, and not one that only begins like it.
fn says(told: &str, path: &str) -> bool {
	let path = path.trim().trim_end_matches('/');
	path.len() > 1
		&& told.match_indices(path).any(|(at, _)| {
			let mut after = told[at + path.len()..].trim_start_matches('/').chars();
			let whole = match after.next() {
				None => true,
				Some('.') => after.next().is_none_or(char::is_whitespace),
				Some(next) => next.is_whitespace() || "\"'`,;:!?)]»”’".contains(next),
			};
			let before = told[..at].chars().next_back();
			whole && before.is_none_or(|it| it.is_whitespace() || "\"'`([«“‘:¿¡".contains(it))
		})
}

fn add_project(hands: &Hands, asked: AddProject) -> Result<String, String> {
	let path = folder(&asked.path, &hands.nest.data)?;
	let said = hands.why == Why::Person
		&& (says(&hands.told, &asked.path) || says(&hands.told, &path.to_string_lossy()));
	if !said {
		match hands.voice.may(Power::AddProject { path: path.clone() }) {
			Verdict::Yes | Verdict::YesOnce => {}
			Verdict::Ask => {
				return Err("The person did not write that path. Say which folder it is and use `ask` with \
				            `add_project`."
					.into());
			}
			Verdict::No => return Err("You may not add projects.".into()),
		}
	}
	let empty = is_empty(&path);
	added(hands, path, empty, Vec::new())
}

/// Begins a project in a folder of its own. What is already there is never touched.
fn new_project(hands: &Hands, asked: NewProject) -> Result<String, String> {
	if hands.why != Why::Person {
		return Err(NO_PERSON.into());
	}
	let name = new_name(&asked.name)?;
	let place = &hands.nest.projects;
	let folder = place.join(name);
	let made = fs::create_dir_all(place).and_then(|()| fs::create_dir(&folder));
	made.map_err(|error| match error.kind() {
		io::ErrorKind::AlreadyExists => format!(
			"There is already something called {name} in {}. Use another name, or ask the person if it is \
			 that one.",
			place.display()
		),
		_ => format!("No folder could be made in {}.", place.display()),
	})?;
	if let Err(error) = git::begin(&folder) {
		// It was made right now, so there is nothing of anybody in it.
		fs::remove_dir_all(&folder).ok();
		return Err(match error {
			GitError::NoGit => {
				"There is no git in this computer, and a project needs it: tell the person.".into()
			}
			_ => "Git could not begin in its folder.".into(),
		});
	}
	added(hands, folder, true, asked.first_steps)
}

/// A name that is also the one of a folder.
fn new_name(name: &str) -> Result<&str, String> {
	let name = name.trim();
	let fits = |letter: char| letter.is_alphanumeric() || " -_.".contains(letter);
	let begins_well = name.starts_with(char::is_alphanumeric);
	if begins_well && !name.ends_with('.') && name.len() <= LONGEST_NAME && name.chars().all(fits) {
		Ok(name)
	} else {
		Err(
			"Its name has only letters, numbers, spaces and `-`, `_` or `.`, and it is short."
				.into(),
		)
	}
}

/// Adds a folder and shows it in the conversation.
fn added(
	hands: &Hands,
	path: PathBuf,
	empty: bool,
	first_steps: Vec<String>,
) -> Result<String, String> {
	let (answer, answered) = mpsc::channel();
	let asked = hands.voice.ask(move |state, _| {
		state.add_project_apart(path, move |state, added| {
			let added = added.map(|id| {
				state.keep_first_steps(id, &first_steps);
				let project = state.data.world.project(id);
				(id, project.map(|it| (it.name.clone(), it.git)))
			});
			answer.send(added).ok();
		});
	});
	asked.ok_or(CLOSING)?;
	match answered.recv() {
		Ok(Ok((id, Some((name, git))))) => {
			hands.voice.ask(move |state, bot| {
				let piece = Piece::Project { project: id, empty };
				state.add_piece(bot, piece, SystemTime::now());
			});
			let without = if git {
				""
			} else {
				" Its folder has no git, and without it no tasks can be opened in it: tell the person."
			};
			Ok(format!(
				"Done: it is the project {}, {name}.{without}",
				id.0
			))
		}
		Ok(Err(ProjectFailure::Unreadable { .. })) => Err("Astreo may not look in there.".into()),
		_ => Err("It could not be added.".into()),
	}
}

/// Nothing has been made in it yet.
fn is_empty(folder: &Path) -> bool {
	fs::read_dir(folder).is_ok_and(|all| all.flatten().all(|entry| entry.file_name() == ".git"))
}

fn find_folder(hands: &Hands, name: &str) -> Result<String, String> {
	let wanted = name.trim().to_lowercase();
	if wanted.chars().count() < 2 {
		return Err("Say at least two letters of its name.".into());
	}
	let home = env::home_dir().ok_or("There is no home folder.")?;
	let known = hands.voice.look(|state, _| {
		let projects = state.data.world.projects.iter();
		projects
			.map(|project| project.path.clone())
			.collect::<Vec<_>>()
	});
	let found = search_folders(&home, &known.unwrap_or_default(), &wanted, &hands.over);
	let found: Vec<String> = found
		.into_iter()
		.filter(|path| folder(&path.to_string_lossy(), &hands.nest.data).is_ok())
		.take(MOST_FOLDERS)
		.map(|path| {
			let git = if path.join(".git").exists() {
				""
			} else {
				" (without git)"
			};
			format!("{}{git}", path.display())
		})
		.collect();
	if found.is_empty() {
		return Err(
			"There is none like that where the person has their projects. Ask for the path.".into(),
		);
	}
	Ok(found.join("\n"))
}

/// The system asks the person before a program looks at these, and a question that comes out of
/// nowhere scares. They are only looked at when a project is already in there.
const ASKED_ABOUT: [&str; 7] = [
	"Library",
	"Documents",
	"Desktop",
	"Downloads",
	"Movies",
	"Music",
	"Pictures",
];

/// Folders with this in their name, the nearest first and the ones with git before the others.
fn search_folders(
	home: &Path,
	projects: &[PathBuf],
	wanted: &str,
	over: &AtomicBool,
) -> Vec<PathBuf> {
	let from = Instant::now();
	let mut queue: VecDeque<(PathBuf, usize)> = projects
		.iter()
		.filter_map(|project| project.parent())
		.filter(|parent| *parent != home && !home.starts_with(parent))
		.map(|parent| (parent.to_owned(), 1))
		.collect();
	queue.push_back((home.to_owned(), DEEPEST));
	let mut seen = std::collections::HashSet::new();
	let mut found = Vec::new();
	while let Some((folder, deep)) = queue.pop_front() {
		let enough = seen.len() > MOST_LOOKED_AT || from.elapsed() > LONGEST_LOOK;
		if enough || over.load(Ordering::Relaxed) {
			break;
		}
		if !seen.insert(folder.clone()) {
			continue;
		}
		let Ok(inside) = fs::read_dir(&folder) else {
			continue;
		};
		for entry in inside.flatten() {
			let name = entry.file_name();
			let name = name.to_string_lossy();
			// A link is not followed: it could lead anywhere.
			let is_folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
			let skipped = name.starts_with('.')
				|| matches!(&*name, "node_modules" | "target" | "vendor" | "dist")
				|| (folder == home && ASKED_ABOUT.contains(&&*name));
			if !is_folder || skipped {
				continue;
			}
			let path = entry.path();
			if name.to_lowercase().contains(wanted) && !found.contains(&path) {
				found.push(path.clone());
			}
			// What is inside a repository is a part of it.
			if deep > 1 && !path.join(".git").exists() {
				queue.push_back((path, deep - 1));
			}
		}
	}
	found.sort_by_key(|path| !path.join(".git").exists());
	found
}

pub(super) fn name_of(guardrail: &Guardrail) -> &str {
	words_of(&guardrail.name)
}

fn words_of(name: &Name) -> &str {
	match name {
		Name::Own(name) => name,
		Name::Starting(Starting::Copy) => "Each agent works in a copy, not in the person's folder",
		Name::Starting(Starting::Keys) => "No agent sees the person's keys",
		Name::Starting(Starting::Leaving) => "Nothing leaves the computer without a yes",
	}
}

pub(super) fn guardrails(state: &State, project: ProjectId) -> Result<String, String> {
	let harness = state
		.harness(project)
		.map_err(|_| damaged(state, project))?;
	let mut text = String::new();
	for guardrail in &harness.guardrails {
		let scope = match guardrail.scope {
			Scope::Everywhere => "all projects",
			Scope::Project(_) => "only this project",
		};
		_ = write!(
			text,
			"- {}: {} ({:?}, {scope}).",
			guardrail.id.0,
			short(name_of(guardrail), 160),
			guardrail.area
		);
		match &guardrail.check {
			Check::Limits(limits) => {
				for limit in limits {
					_ = write!(text, " {}", limit.explain());
				}
			}
			Check::Script(script) => {
				_ = write!(text, " Checked by the script {}.", short(&script.file, 80));
				if let Some(show) = &guardrail.show {
					_ = write!(text, " Its picture: {}.", show.as_handed_in());
				}
			}
			Check::Ends(kind) => _ = write!(text, " A task does not end until {kind:?} goes well."),
		}
		if state
			.data
			.harnesses
			.softer
			.iter()
			.any(|softer| softer.id == guardrail.id)
		{
			text.push_str(" A change of it waits for the person's yes.");
		}
		text.push('\n');
	}
	let softer = state.data.harnesses.softer.iter();
	for softer in softer.filter(|softer| softer.old.is_none() && softer.is_felt_in(project)) {
		if let Some(new) = &softer.new {
			_ = writeln!(
				text,
				"- {}: {} ({:?}). It does not hold yet: the person has to read its program and say yes.",
				softer.id.0,
				short(name_of(new), 160),
				new.area
			);
		}
	}
	if text.is_empty() {
		text.push_str("There are none.");
	}
	Ok(text)
}

/// Why nothing can be done in a project whose harness can't be read, and the only way out.
fn damaged(state: &State, project: ProjectId) -> String {
	let harnesses = &state.data.harnesses;
	let scope = match harnesses.everywhere {
		Ok(_) => Scope::Project(project),
		Err(_) => Scope::Everywhere,
	};
	let names: Vec<String> = harnesses
		.damaged
		.iter()
		.filter(|damaged| damaged.is_felt_in(scope))
		.map(|damaged| match &damaged.name {
			Some(name) => short(words_of(name), 160),
			None => "one that lost its name too".into(),
		})
		.collect();
	if names.is_empty() {
		return "The guardrails could not be read, so nothing is done in that project.".into();
	}
	format!(
		"Some of its guardrails are damaged and can't be read, so no agent does anything in that project: {}. \
		 The person can press the button to repair it in the harness of the project: it takes those \
		 out, and with you they make them again. You can't press it.",
		names.join("; ")
	)
}

/// What came of a change, for the one who asked for it.
fn came_of(change: Result<Change, Failure>) -> Result<bool, String> {
	match change {
		Ok(Change::Made) => Ok(true),
		Ok(Change::Waits) => Ok(false),
		Err(Failure::Harness(HarnessFailure::Refused(problems))) => {
			let problems: Vec<String> =
				problems.iter().map(|problem| problem.for_agent()).collect();
			Err(format!(
				"It was not kept. Correct it and use this again:\n{}",
				problems.join("\n")
			))
		}
		Err(Failure::Harness(HarnessFailure::Gone)) => {
			Err("There is no such guardrail, or no such project, any more.".into())
		}
		Err(_) => Err("It could not be kept: the disk or the database failed.".into()),
	}
}

const WAITS: &str = "It is not made yet: it lets through something that is stopped now, so it waits for the \
                     person's yes, which is a button in the harness of the project. Tell them, and do not \
                     try another way.";

const READS: &str = "It is not made yet: the person reads its program first, and says yes with a button in the \
                     harness of the project. Tell them in a sentence what it looks at. Do not say that it \
                     holds already.";

fn set_guardrail(hands: &Hands, asked: SetGuardrail) -> Result<String, String> {
	if hands.why != Why::Person {
		return Err(NO_PERSON.into());
	}
	let scope = match &asked.project {
		Some(project) => Scope::Project(hands.project(project)?.0),
		None => Scope::Everywhere,
	};
	let proposal = Proposal::read(&asked.guardrail.to_string())
		.map_err(|problem| format!("It was not kept. {}", problem.for_agent()))?;
	let (name, area) = (proposal.name.clone(), proposal.area);
	let waits = match proposal.script {
		Some(_) => READS,
		None => WAITS,
	};
	let explained: Vec<String> = proposal
		.limits
		.iter()
		.map(|limit| limit.explain())
		.collect();
	let replaces = asked.replaces.map(GuardrailId);
	let in_harness = hands.voice.harness;
	let (answer, answered) = mpsc::channel();
	let asked = hands.voice.ask(move |state, _| {
		state.keep_guardrail(proposal, scope, replaces, move |state, change| {
			if let (Some(project), Ok(Change::Made)) = (in_harness, &change) {
				let made = Entry::Guardrail {
					area,
					name,
					tried: true,
				};
				state.add_to_harness_talk(project, made);
			}
			answer.send(change).ok();
		});
	});
	asked.ok_or(CLOSING)?;
	let change = answered.recv().map_err(|_| CLOSING)?;
	Ok(match came_of(change)? {
		true => format!(
			"Kept, and the person sees it. What it does: {} If that is not what they asked, correct it.",
			explained.join(" ")
		),
		false => waits.into(),
	})
}

fn remove_guardrail(hands: &Hands, asked: &RemoveGuardrail) -> Result<String, String> {
	if hands.why != Why::Person {
		return Err(NO_PERSON.into());
	}
	let id = GuardrailId(asked.id.trim().into());
	let change = hands.voice.ask(move |state, _| state.remove_guardrail(&id));
	Ok(match came_of(change.ok_or(CLOSING)?)? {
		true => "Done: it never held, and it does not wait any more.".into(),
		false => WAITS.into(),
	})
}

pub(super) fn make_bot(hands: &Hands, asked: MakeBot) -> Result<(), String> {
	if !hands.kind.helper {
		return Err("Only the one that comes with Astreo makes bots.".into());
	}
	hands.is_heard()?;
	hands.has_asked()?;
	let (name, purpose) = (short(&asked.name, 24), short(&asked.purpose, 40));
	let (sentence, hello) = (short(&asked.sentence, 160), short(&asked.hello, 300));
	let (yes, no) = (short(&asked.yes, 40), short(&asked.no, 40));
	if [&name, &purpose, &sentence, &hello, &yes, &no]
		.iter()
		.any(|it| it.is_empty())
	{
		return Err("Nothing of it can be empty.".into());
	}
	let options = vec![yes, no];
	if !begins_with_yes(&options) {
		return Err(act::NO_YES.into());
	}
	let wanted = name.to_lowercase();
	let taken = hands.voice.look(move |state, _| {
		let mut bots = state.data.world.bots.iter();
		bots.any(|bot| bot.name.to_lowercase() == wanted)
	});
	if taken == Some(true) {
		return Err(format!(
			"There is already a bot called {name}: choose another name."
		));
	}
	let mut abilities: Vec<Ability> = Vec::new();
	let now = std::time::SystemTime::now();
	let given = Leave::Given {
		since: now,
		per_day: None,
	};
	let mut add = |all: &[Lets], leave: Leave| -> Result<(), String> {
		for lets in all {
			let power = Some(hands.power(lets)?);
			if !abilities.iter().any(|known| known.power == power) {
				// The window has its own words for what each power is.
				abilities.push(Ability::new("", power, leave));
			}
		}
		Ok(())
	};
	// What is in both is asked about.
	add(&asked.asks, Leave::Ask)?;
	add(&asked.can, given)?;
	if abilities.len() > MOST_POWERS {
		return Err(format!("It can have {MOST_POWERS} things at most."));
	}
	abilities.sort_by_key(|ability| ability.leave == Leave::Ask);
	let never = less::not_mine(hands, &asked.never)?;
	let both = |known: &Ability| (known.power.as_ref()).is_some_and(|it| is_never(&never, it));
	if abilities.iter().any(both) {
		return Err("What is in `never` can't be in `can` nor in `asks`.".into());
	}
	abilities.extend(never);
	let job = asked.job.map(|job| hands.job(job)).transpose()?;
	hands.voice.tell(Heard::Question {
		options,
		power: None,
		job: None,
		bot: Some(NewBot {
			name,
			purpose,
			sentence,
			hello,
			abilities,
			job,
		}),
		agent: None,
	});
	Ok(())
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_path_that_only_begins_like_the_one_the_person_wrote_is_not_the_one() {
		for told in [
			"Add ~/Code/shop",
			"Add «~/Code/shop», please.",
			"~/Code/shop/ is where it is",
			"It is in ~/Code/shop.",
		] {
			assert!(says(told, "~/Code/shop"), "{told}");
		}
		for told in [
			"Add ~/Code/shop-old",
			"Add ~/Code/shop/api",
			"Add ~/Code/shop.old",
			"Add x~/Code/shop",
			"Add the shop",
		] {
			assert!(!says(told, "~/Code/shop"), "{told}");
		}
		assert!(!says("/", "/"));
	}

	#[test]
	fn nothing_of_the_person_nor_of_astreo_can_be_made_a_project() {
		let folder_of = tempfile::Builder::new().prefix("shops").tempdir().unwrap();
		let data = folder_of.path().join("astreo");
		let inside = data.join("bots/1");
		let project = folder_of.path().join("shop");
		fs::create_dir_all(&inside).unwrap();
		fs::create_dir_all(&project).unwrap();
		let home = env::home_dir().unwrap();
		for path in [
			"~",
			"/",
			"shop",
			&home.join(".ssh").to_string_lossy(),
			&data.to_string_lossy(),
			&inside.to_string_lossy(),
			&folder_of.path().to_string_lossy(),
			&project.join("../astreo").to_string_lossy(),
		] {
			assert!(folder(path, &data).is_err(), "{path}");
		}
		assert_eq!(
			folder(&project.to_string_lossy(), &data),
			Ok(project.canonicalize().unwrap())
		);
	}

	#[test]
	fn a_folder_is_looked_for_where_the_projects_are_and_not_in_the_persons_things() {
		let home = tempfile::tempdir().unwrap();
		let make = |path: &str| {
			let path = home.path().join(path);
			fs::create_dir_all(&path).unwrap();
			path
		};
		make("Code/old/shop-notes");
		let shop = make("Code/shop");
		make("Code/shop/.git");
		make("Code/shop/src/shop");
		make("Documents/shop");
		make(".cache/shop");
		let found = search_folders(home.path(), &[], "shop", &AtomicBool::default());
		assert_eq!(found, [shop, home.path().join("Code/old/shop-notes")]);

		// The person already has a project there, so the system has asked about it.
		let other = make("Documents/other");
		let found = search_folders(home.path(), &[other], "shop", &AtomicBool::default());
		assert!(found.contains(&home.path().join("Documents/shop")));
	}
}
