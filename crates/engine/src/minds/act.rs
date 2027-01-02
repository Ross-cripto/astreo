//! What each tool of a bot does.
//!
//! What it asks for was written by a model that may have read something put there to fool it. So each
//! thing is checked here, and what acts is asked to [`Voice::may`] at the moment of doing it.

use std::{
	collections::HashMap,
	fs,
	path::PathBuf,
	sync::{
		Arc, Mutex,
		atomic::{AtomicBool, AtomicU32, Ordering},
	},
	time::{Duration, Instant, SystemTime},
};

use chrono::{Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::{
	agents, card, helper,
	inputs::{
		AboutMe, Amount, Ask, AskBot, AskLeave, ChangeJob, DayIn, Every, Files, History, JobIn,
		Kind, Lets, Nothing, OpenTask, Outcome, Read, Remember, Run, Search, ShowChart,
		ShowFinding, ShowPictures, ShowRows, Tasks, TellsIn, ViewIn, What, When, read,
	},
	less,
	look::{Ground, bot, named, short},
	others,
	place::Nest,
	run, upload,
	web::{self, Web},
};
use crate::{
	JobId, ProjectId,
	bots::{
		BotCommand, Chart, Day, Figure, Finding, Heard, Hour, JobChange, Learnt, Measure, Memory,
		NewJob, NotKept, Owner, Picture, Piece, Point, Power, Row, Schedule, Source, Tells,
		Verdict, View, Voice, Why, begins_with_yes,
	},
	forge::Slug,
	others::Fork,
	tools::Reply,
};

/// What a bot has at hand while it answers.
#[derive(Clone)]
pub(super) struct Hands {
	pub voice: Voice,
	pub why: Why,
	/// The task of its own that it does, also with what another bot answered.
	pub job: Option<JobId>,
	/// What the person, another bot or its own task told it. One that the person only chose says nothing,
	/// as a bot wrote it.
	pub told: Arc<str>,
	pub kind: Kind,
	pub nest: Nest,
	/// It has said something in this turn.
	pub spoke: Arc<AtomicBool>,
	/// Its turn ended, and what it was still doing is for nobody.
	pub over: Arc<AtomicBool>,
	/// The projects that it was let read in this turn, and when.
	pub read: Arc<Mutex<HashMap<ProjectId, SystemTime>>>,
	pub opened: Arc<AtomicU32>,
	pub web: Option<Arc<Web>>,
	/// The project of others that it has to ask about before it is brought.
	pub to_bring: Arc<Mutex<Option<(Slug, Fork)>>>,
}

/// What came of a tool.
pub(super) struct Done {
	pub reply: Reply,
	/// The turn is over: what it says after this is for nobody.
	pub ends: bool,
}

impl From<Result<String, String>> for Done {
	fn from(result: Result<String, String>) -> Self {
		Self {
			reply: match result {
				Ok(text) => Reply::text(text),
				Err(why) => Reply::failed(why),
			},
			ends: false,
		}
	}
}

fn not_kept(why: NotKept) -> &'static str {
	match why {
		NotKept::Empty => "Say what to remember.",
		NotKept::Known => "You remember it already, or it waits for the yes of the person.",
		NotKept::NoRoom => {
			"There is no room for more. Use `instead_of` to join it with a line that says something \
			 close to it."
		}
		NotKept::Never => "The person does not want anything to be kept.",
		NotKept::Gone => "`instead_of` is not one of the lines that you remember now.",
		NotKept::Secret => "It looks like a password or a key, and those are never kept.",
		NotKept::Refused => "The person took it out before. Do not try again.",
	}
}

/// The ones that go under what it has just said.
pub(super) fn goes_under_words(tool: &str) -> bool {
	let asks = matches!(
		tool,
		"ask" | "ask_leave" | "make_bot" | "make_agent" | "upload_project" | "web_hand_over"
	);
	asks || tool.starts_with("show_")
}

/// The ones that take their time and do something that the next one needs.
pub(super) fn is_alone(tool: &str) -> bool {
	tool.starts_with("web_") && tool != "web_hand_over"
}

/// The ones that can take their time, and change nothing that the next one could need.
pub(super) fn is_slow(tool: &str) -> bool {
	matches!(
		tool,
		"files"
			| "read"
			| "search"
			| "history"
			| "tasks"
			| "run"
			| "overview"
			| "agents"
			| "find_folder"
			| "add_project"
			| "new_project"
			| "guardrails"
			| "set_guardrail"
			| "show_pictures"
			| "show_finding"
			| "find_projects"
			| "study_project"
			| "find_work"
			| "bring_project"
			| "upload_project"
	)
}

/// The most tasks of a project that one turn opens, whatever it was let do.
const MOST_OPENED: u32 = 5;
const MOST_JOBS: usize = 12;
const SHORTEST_PAUSE: u32 = 5;
const MOST_POWERS: usize = 6;

/// An agent that answers nothing is asked again by its own program.
const OVER: &str = "Done. Your turn is over: end it with \"ok\", which nobody sees.";
pub(super) const NO_YES: &str = "The first answer is the one that says yes: begin it with a plain yes, «Yes» or «Sí», and make the others different. For example «Yes, do it» and «No».";
pub(super) const TOO_LATE: &str = "Your turn is over: end it with \"ok\", which nobody sees.";
pub(super) const NO_PERSON: &str = "Only when the person asks for it in this conversation, and now nobody did. Propose it with `ask`.";

pub(super) fn act(hands: &Hands, tool: &str, input: Value) -> Done {
	match tool {
		"files" => read(input)
			.and_then(|asked: Files| {
				let ground = hands.ground(&asked.project)?;
				hands.step(&asked.step, || ground.files(&asked.find))
			})
			.into(),
		"read" => read(input)
			.and_then(|asked: Read| {
				let ground = hands.ground(&asked.project)?;
				hands.step(&asked.step, || {
					ground.read(&asked.path, asked.first, asked.last)
				})
			})
			.into(),
		"search" => read(input)
			.and_then(|asked: Search| {
				let ground = hands.ground(&asked.project)?;
				hands.step(&asked.step, || {
					ground.search(&asked.text, asked.path.as_deref())
				})
			})
			.into(),
		"history" => read(input)
			.and_then(|asked: History| {
				let ground = hands.ground(&asked.project)?;
				hands.step(&asked.step, || match &asked.commit {
					Some(commit) => ground.commit(commit),
					None => ground.history(asked.path.as_deref(), asked.most),
				})
			})
			.into(),
		"tasks" => read(input)
			.and_then(|asked: Tasks| {
				let ground = hands.ground(&asked.project)?;
				hands.step(&asked.step, || {
					helper::tasks(&hands.voice, ground.project, asked.task)
				})
			})
			.into(),
		"run" => read(input).and_then(|asked: Run| hands.run(&asked)).into(),
		"show_finding" => read(input)
			.and_then(|asked| hands.show_finding(asked))
			.into(),
		"show_rows" => read(input).and_then(|asked| hands.show_rows(asked)).into(),
		"show_chart" => read(input).and_then(|asked| hands.show_chart(asked)).into(),
		"show_pictures" => read(input)
			.and_then(|asked| hands.show_pictures(asked))
			.into(),
		"ask" => hands.ending(read(input).and_then(|asked| hands.ask(asked))),
		"ask_leave" => hands.ending(read(input).and_then(|asked| hands.ask_leave(asked))),
		"ask_bot" => hands.ending(read(input).and_then(|asked| hands.ask_bot(asked))),
		"open_task" => read(input).and_then(|asked| hands.open_task(asked)).into(),
		"remember" => read(input).and_then(|asked| hands.remember(asked)).into(),
		"new_job" => read(input).and_then(|asked| hands.new_job(asked)).into(),
		"change_job" => read(input).and_then(|asked| hands.change_job(asked)).into(),
		"card" => read(input)
			.and_then(|asked| card::about(hands, asked))
			.into(),
		"do_less" => read(input)
			.and_then(|asked| less::do_less(hands, asked))
			.into(),
		"pause" => read(input).and_then(|Nothing {}| less::pause(hands)).into(),
		"pause_bot" => read(input)
			.and_then(|asked| less::pause_bot(hands, asked))
			.into(),
		"result" => read(input).and_then(|asked| hands.result(asked)).into(),
		"about_me" => read(input).and_then(|asked| hands.about_me(asked)).into(),
		"web_hand_over" => {
			hands.ending(read(input).and_then(|asked| web::hand_over(hands, &asked)))
		}
		_ if is_alone(tool) => Done {
			reply: web::act(hands, tool, input).unwrap_or_else(Reply::failed),
			ends: false,
		},
		"make_bot" => hands.ending(read(input).and_then(|asked| helper::make_bot(hands, asked))),
		"make_agent" => hands.ending(read(input).and_then(|asked| agents::make(hands, asked))),
		"agents" => agents::act(hands, input).into(),
		"upload_project" => upload::act(hands, input),
		"overview" | "find_folder" | "add_project" | "new_project" | "guardrails"
		| "set_guardrail" | "remove_guardrail" => helper::act(hands, tool, input).into(),
		"find_projects" | "study_project" | "find_work" | "bring_project" => {
			others::act(hands, tool, input).into()
		}
		_ => Err("There is no such tool.".into()).into(),
	}
}

impl Hands {
	pub fn ending(&self, result: Result<(), String>) -> Done {
		match result {
			Ok(()) => Done {
				reply: Reply::text(OVER),
				ends: true,
			},
			Err(why) => Err(why).into(),
		}
	}

	/// Tells the person what it is at, and then what it did.
	pub fn step<T>(
		&self,
		step: &str,
		work: impl FnOnce() -> Result<T, String>,
	) -> Result<T, String> {
		let text = short(step, 60);
		self.voice.tell(Heard::Doing(text.clone()));
		let from = Instant::now();
		let result = work();
		if !text.is_empty() {
			self.voice.tell(Heard::Did {
				text,
				seconds: from.elapsed().as_secs_f32(),
				command: None,
				good: true,
			});
		}
		result
	}

	/// The project that it calls like that, whether it may do anything in it or not.
	pub fn project(&self, wanted: &str) -> Result<(ProjectId, String), String> {
		let wanted = wanted.to_owned();
		let found = self.voice.look(move |state, _| {
			let projects = state.data.world.projects.iter();
			named(projects, &wanted, |project| (&project.name, project.id.0))
				.map(|project| (project.id, project.name.clone()))
		});
		match found {
			Some(Ok(found)) => Ok(found),
			Some(Err(why)) => Err(format!("{why} The projects are in <astreo>.")),
			None => Err("Astreo is closing.".into()),
		}
	}

	/// A project to read, if it may.
	pub fn ground(&self, wanted: &str) -> Result<Ground, String> {
		let (project, name) = self.project(wanted)?;
		// It is asked once for each turn: a look at many files is one thing for the person.
		let power = Power::Read { project };
		let given = self.read.lock().ok();
		let given = given.and_then(|read| read.get(&project).copied());
		let now = SystemTime::now();
		if given.is_none_or(|since| less::was_taken(&self.voice, &power, since)) {
			match self.voice.may(power) {
				Verdict::Yes | Verdict::YesOnce => {
					if let Ok(mut read) = self.read.lock() {
						read.insert(project, now);
					}
				}
				Verdict::Ask => {
					return Err(format!(
						"The person wants to be asked each time you read {name}: use `ask` with `lets`."
					));
				}
				Verdict::No => {
					return Err(format!(
						"You may not read {name}. If you need to, use `ask_leave`."
					));
				}
			}
		}
		let data = self.nest.data.clone();
		let ground = self.voice.look(move |state, _| {
			Some(Ground {
				project,
				folder: state.data.world.project(project)?.path.clone(),
				harness: state.harness(project).ok()?,
				data,
			})
		});
		ground.flatten().ok_or_else(|| {
			format!("Nobody knows what the guardrails of {name} are now, so nothing is done in it.")
		})
	}

	fn run(&self, asked: &Run) -> Result<String, String> {
		let line = asked.command.trim();
		if line.is_empty() || line.len() > 4000 || line.contains('\0') {
			return Err("Write one command line.".into());
		}
		let (project, name) = self.project(&asked.project)?;
		let (power, now) = (Power::Run { project }, SystemTime::now());
		let why = less::because(self, &power, asked.why.as_deref())?;
		match self.voice.may(power.clone()) {
			Verdict::Yes | Verdict::YesOnce => {}
			Verdict::Ask => {
				return Err(format!(
					"The person wants to be asked each time you run something in {name}: use `ask` with `lets`."
				));
			}
			Verdict::No => {
				return Err(format!(
					"You may not run commands in {name}. If you need to, use `ask_leave`."
				));
			}
		}
		let data = self.nest.data.clone();
		let ground = self.voice.look(move |state, _| {
			let ground = Ground {
				project,
				folder: state.data.world.project(project)?.path.clone(),
				harness: state.harness(project).ok()?,
				data,
			};
			Some((ground, state.permissions(project).starts_web))
		});
		let (ground, starts_web) = ground.flatten().ok_or("The project is not there.")?;
		less::say_why(self, why);
		self.voice.tell(Heard::Doing(short(&asked.step, 60)));
		let is_taken = || less::was_taken(&self.voice, &power, now);
		let is_over = || self.over.load(Ordering::Relaxed) || is_taken();
		let ran = run::run(line, &ground, starts_web, &self.nest, &is_over)?;
		self.voice.tell(Heard::Did {
			text: short(&asked.step, 60),
			seconds: ran.seconds,
			command: Some(line.into()),
			good: ran.good,
		});
		if is_taken() {
			return Err(format!(
				"The person has just taken back that you run commands in {name}, and it was stopped."
			));
		}
		Ok(ran.said)
	}

	fn show(&self, piece: Piece) -> Result<String, String> {
		self.voice.tell(Heard::Show(piece));
		Ok("It is shown. Do not repeat it in words.".into())
	}

	fn show_finding(&self, asked: ShowFinding) -> Result<String, String> {
		let lines = self
			.ground(&asked.project)?
			.lines(&asked.path, asked.line)?;
		self.show(Piece::Finding(Finding {
			title: short(&asked.title, 120),
			detail: short(&asked.detail, 120),
			new: asked.new,
			lines,
			fails: Some(asked.line),
		}))
	}

	fn show_rows(&self, asked: ShowRows) -> Result<String, String> {
		if asked.rows.is_empty() || asked.rows.len() > 8 {
			return Err("It takes from 1 to 8 rows.".into());
		}
		let rows = asked.rows.into_iter().map(|row| {
			if let Some(link) = &row.link
				&& !crate::reach::is_address(link)
			{
				return Err(format!("{link} is not the address of a page."));
			}
			Ok(Row {
				title: short(&row.title, 80),
				best: row.best.map(|best| short(&best, 24)),
				detail: short(&row.detail, 100),
				value: short(&row.value, 24),
				link: row.link,
			})
		});
		let rows = rows.collect::<Result<Vec<_>, _>>()?;
		self.show(Piece::Rows(rows))
	}

	fn show_chart(&self, asked: ShowChart) -> Result<String, String> {
		if !(2..=400).contains(&asked.points.len()) {
			return Err("It takes from 2 to 400 points.".into());
		}
		let unit = short(&asked.unit, 8);
		let measure = |amount: f64| Measure {
			amount,
			unit: unit.clone(),
		};
		let points = asked.points.iter().map(|point| {
			let at = time(&point.at)
				.ok_or_else(|| format!("{} is not a day like 2026-12-31.", short(&point.at, 40)))?;
			Ok(Point {
				at,
				value: measure(point.value),
			})
		});
		let mut points = points.collect::<Result<Vec<_>, String>>()?;
		points.sort_by_key(|point| point.at);
		self.show(Piece::Chart(Chart {
			title: short(&asked.title, 80),
			points,
			limit: asked.limit.map(measure),
		}))
	}

	fn show_pictures(&self, asked: ShowPictures) -> Result<String, String> {
		if asked.pictures.is_empty() || asked.pictures.len() > 6 {
			return Err("It takes from 1 to 6 pictures.".into());
		}
		let mut figures = Vec::new();
		for picture in &asked.pictures {
			let (bytes, project) = if picture.page {
				(card::of_page(self)?.into(), None)
			} else {
				let (Some(project), Some(path)) = (&picture.project, &picture.path) else {
					return Err("Say the `project` and the `path`, or `page`.".into());
				};
				let ground = self.ground(project)?;
				(ground.picture(path)?, Some(ground.project))
			};
			figures.push(Figure {
				picture: Picture::File(self.keep(&bytes)?),
				text: short(&picture.text, 80),
				project,
			});
		}
		self.show(Piece::Pictures {
			title: short(&asked.title, 80),
			figures,
		})
	}

	/// A copy of a picture, which is as it was shown when the project changes it.
	fn keep(&self, bytes: &[u8]) -> Result<PathBuf, String> {
		let folder = self.nest.own.join("pictures");
		let name = Sha256::digest(bytes)[..12]
			.iter()
			.map(|byte| format!("{byte:02x}"))
			.collect::<String>();
		let kind = if bytes.starts_with(b"\x89PNG") {
			"png"
		} else {
			"jpg"
		};
		let path = folder.join(format!("{name}.{kind}"));
		let kept = path.exists()
			|| crate::desk::private_folder(&folder)
				.and_then(|()| fs::write(&path, bytes))
				.is_ok();
		kept.then_some(path)
			.ok_or_else(|| "The picture could not be kept.".into())
	}

	/// What it asks for, as what the engine knows how to let it do.
	pub fn power(&self, lets: &Lets) -> Result<Power, String> {
		if lets.what == What::Browse {
			let site = lets.site.as_deref().ok_or("Say which `site`.")?;
			let host = web::site(site)?;
			return Ok(Power::Browse { host });
		}
		let project = lets.project.as_deref().ok_or("Say which `project`.")?;
		let (project, _) = self.project(project)?;
		Ok(match lets.what {
			What::Read => Power::Read { project },
			What::Run => Power::Run { project },
			What::OpenTasks | What::Browse => Power::OpenTasks { project },
		})
	}

	/// What goes under a question is nothing without it.
	pub fn has_asked(&self) -> Result<(), String> {
		if self.spoke.load(Ordering::Relaxed) {
			Ok(())
		} else {
			Err(
				"Write first, as what you say, the question and its reason. Then use this again."
					.into(),
			)
		}
	}

	/// It has said and opened nothing, so its turn can begin again without doing anything twice.
	pub fn is_fresh(&self) -> bool {
		!self.spoke.load(Ordering::Relaxed) && self.opened.load(Ordering::Relaxed) == 0
	}

	/// What one bot asks another is between them, and the person would not see a question there.
	pub fn is_heard(&self) -> Result<(), String> {
		match self.why {
			Why::Bot(_) => Err(
				"Another bot is asking you, and the person is not here. Answer with what you \
			                    may do by yourself, and say what would be missing."
					.into(),
			),
			_ => Ok(()),
		}
	}

	fn ask(&self, asked: Ask) -> Result<(), String> {
		self.is_heard()?;
		self.has_asked()?;
		let options: Vec<String> = asked
			.options
			.iter()
			.map(|option| short(option, 40))
			.filter(|option| !option.is_empty())
			.collect();
		if !(2..=4).contains(&options.len()) {
			return Err("It takes from 2 to 4 answers.".into());
		}
		let grants = asked.lets.is_some()
			|| asked.add_project.is_some()
			|| asked.bring.is_some()
			|| asked.job.is_some();
		if grants && !begins_with_yes(&options) {
			return Err(NO_YES.into());
		}
		let power = match (&asked.lets, &asked.add_project, &asked.bring) {
			(Some(lets), None, None) => Some(self.power(lets)?),
			(None, Some(path), None) => Some(Power::AddProject {
				path: helper::folder(path, &self.nest.data)?,
			}),
			(None, None, Some(project)) if asked.job.is_none() => {
				Some(others::to_bring(self, project, &options)?)
			}
			(None, None, None) => None,
			_ => return Err("Ask for one thing at a time.".into()),
		};
		if let Some(power) = &power {
			less::is_its_thing(self, power)?;
			match self.voice.could(power.clone()) {
				// It is for what it was not let do by itself.
				Verdict::Yes if less::only_for(self, power).is_some() => {}
				Verdict::Yes | Verdict::YesOnce => {
					return Err("You may already do it without asking: do it.".into());
				}
				Verdict::Ask => {}
				Verdict::No => {
					return Err("You were never let do that: use `ask_leave`.".into());
				}
			}
		}
		let job = asked.job.map(|job| self.job(job)).transpose()?;
		self.voice.tell(Heard::Question {
			options,
			power,
			job,
			bot: None,
			agent: None,
		});
		Ok(())
	}

	fn ask_leave(&self, asked: AskLeave) -> Result<(), String> {
		self.is_heard()?;
		self.has_asked()?;
		let (title, only) = (short(&asked.title, 60), short(&asked.only, 140));
		if title.is_empty() || only.is_empty() {
			return Err("Say what you would do and what you would use it for.".into());
		}
		let mut powers: Vec<Power> = Vec::new();
		for lets in &asked.lets {
			let power = self.power(lets)?;
			less::is_its_thing(self, &power)?;
			if !powers.contains(&power) && self.voice.could(power.clone()) != Verdict::Yes {
				powers.push(power);
			}
		}
		if powers.is_empty() {
			return Err("You may already do all of it: do it.".into());
		}
		if powers.len() > MOST_POWERS {
			return Err(format!("Ask for {MOST_POWERS} things at most."));
		}
		// Reading is not counted: one look is many files.
		let counts = powers
			.iter()
			.any(|power| !matches!(power, Power::Read { .. }));
		let power = powers.remove(0);
		self.voice.tell(Heard::Wants {
			title,
			only,
			power,
			also: powers,
			per_day: asked
				.per_day
				.filter(|_| counts)
				.map(|most| most.clamp(1, 50)),
			options: None,
		});
		Ok(())
	}

	fn ask_bot(&self, asked: AskBot) -> Result<(), String> {
		if matches!(self.why, Why::Bot(_)) {
			return Err("Another bot is asking you: answer with what you know.".into());
		}
		let text = asked.text.trim().to_owned();
		if text.is_empty() {
			return Err("Say what you ask.".into());
		}
		if self.voice.look(|state, bot| state.bots.asks_others(bot)) != Some(true) {
			return Err(
				"You have asked other bots enough for this: end with what you already know.".into(),
			);
		}
		let (me, wanted) = (self.voice.bot, asked.bot);
		let found = self.voice.look(move |state, _| {
			let found = bot(&state.data.world.bots, &wanted).map(|bot| bot.id);
			found.map(|bot| (bot, state.inside(bot)))
		});
		let other = match found {
			Some(Ok((other, _))) if other == me => return Err("That is you.".into()),
			Some(Ok((_, it))) if it.making => return Err("That one is not made yet.".into()),
			Some(Ok((_, it))) if it.paused => {
				return Err("That one is paused, and only the person wakes it.".into());
			}
			Some(Ok((other, _))) => other,
			Some(Err(why)) => return Err(why.into()),
			None => return Err("Astreo is closing.".into()),
		};
		self.voice.tell(Heard::AskBot {
			bot: other,
			about: short(&asked.about, 40),
			text: text.chars().take(4000).collect(),
		});
		Ok(())
	}

	fn open_task(&self, asked: OpenTask) -> Result<String, String> {
		let text = asked.text.trim();
		if text.is_empty() || text.len() > 20_000 {
			return Err("Say what its agent has to do, in up to 20000 letters.".into());
		}
		if self.opened.load(Ordering::Relaxed) >= MOST_OPENED {
			return Err(format!(
				"{MOST_OPENED} tasks are enough for one time. Tell the person what is left."
			));
		}
		let (project, name) = self.project(&asked.project)?;
		let why = less::because(self, &Power::OpenTasks { project }, asked.why.as_deref())?;
		match self.voice.open_task(project, text.into(), why) {
			(Verdict::Yes | Verdict::YesOnce, Some(task)) => {
				self.opened.fetch_add(1, Ordering::Relaxed);
				Ok(format!(
					"Opened: it is the task {} of {name}, its agent is starting, and the person sees it.",
					task.0
				))
			}
			(Verdict::Ask, _) => Err(format!(
				"The person wants to be asked before a task is opened in {name}. Write what you would open and \
				 why, and use `ask` with `lets`."
			)),
			(Verdict::No, _) => Err(format!(
				"You may not open tasks in {name}. If you need to, use `ask_leave`."
			)),
			_ => Err("It could not be opened.".into()),
		}
	}

	fn remember(&self, asked: Remember) -> Result<String, String> {
		let text = short(&asked.text, 300);
		if text.is_empty() {
			return Err("Say what to remember.".into());
		}
		let (of_person, old) = (asked.for_all, asked.instead_of);
		let said = text.clone();
		let tried = self.voice.look(move |state, bot| {
			let owner = match of_person {
				true => Owner::Person,
				false => Owner::Bot(bot),
			};
			let mut memory = Memory::clone(&state.data.bots.memory);
			let line = match old {
				Some(old) => Some(memory.says(owner, &old).ok_or(NotKept::Gone)?.id),
				None => None,
			};
			let learnt = memory.learn(owner, line, &said, Source::Bot(bot), SystemTime::now())?;
			Ok((line, learnt))
		});
		let (line, learnt) = match tried.ok_or("It could not be kept.")? {
			Ok(tried) => tried,
			Err(why) => return Err(not_kept(why).into()),
		};
		self.voice.tell(Heard::Remember {
			text,
			of_person,
			line,
		});
		Ok(match learnt {
			Learnt::Kept(_) => "Kept, and the person sees it.",
			Learnt::Proposed(_) => "Not kept yet: it waits for the yes of the person, in Settings.",
		}
		.into())
	}

	pub fn job(&self, asked: JobIn) -> Result<NewJob, String> {
		let name = short(&asked.name, 60);
		if name.is_empty() || asked.what.trim().is_empty() {
			return Err("The task needs a name and what to do.".into());
		}
		let tells = match (asked.tells, asked.over) {
			(TellsIn::Always, _) => Tells::Always,
			(TellsIn::Failing, _) => Tells::Failing,
			(TellsIn::Over, Some(over)) => Tells::Over(measure(over)),
			(TellsIn::Over, None) => return Err("Say over which amount.".into()),
		};
		Ok(NewJob {
			name,
			what: asked.what.trim().chars().take(4000).collect(),
			when: schedule(&asked.when)?,
			view: match asked.view {
				ViewIn::Chart => View::Chart,
				ViewIn::Card => View::Card,
				ViewIn::Sentence => View::Sentence,
			},
			tells,
			runs: Vec::new(),
		})
	}

	fn new_job(&self, asked: JobIn) -> Result<String, String> {
		if self.why != Why::Person {
			return Err(NO_PERSON.into());
		}
		let job = self.job(asked)?;
		let jobs = self.voice.look(|state, bot| state.inside(bot).jobs.len());
		if jobs.is_none_or(|jobs| jobs >= MOST_JOBS) {
			return Err(format!(
				"You have {MOST_JOBS} tasks, which is as many as there can be."
			));
		}
		self.voice.tell(Heard::NewJob(job));
		Ok("Made, and the person sees it.".into())
	}

	fn change_job(&self, asked: ChangeJob) -> Result<String, String> {
		if self.why != Why::Person {
			return Err(NO_PERSON.into());
		}
		let job = JobId(asked.job);
		let when = asked.when.as_ref().map(schedule).transpose()?;
		let what = asked.what.map(|what| what.trim().to_owned());
		let changes: Vec<JobChange> = [
			asked.on.map(JobChange::On),
			what.filter(|what| !what.is_empty()).map(JobChange::What),
			when.map(JobChange::When),
		]
		.into_iter()
		.flatten()
		.collect();
		if changes.is_empty() && !asked.remove {
			return Err("Say what changes.".into());
		}
		let remove = asked.remove;
		let changed = self.voice.ask(move |state, bot| {
			if !state.inside(bot).jobs.iter().any(|known| known.id == job) {
				return false;
			}
			if remove {
				state.handle_bots(BotCommand::RemoveJob { bot, job });
			} else {
				for change in changes {
					state.handle_bots(BotCommand::ChangeJob { bot, job, change });
				}
			}
			true
		});
		match changed {
			Some(true) => Ok("Changed.".into()),
			_ => Err("You have no task with that number. They are in <astreo>.".into()),
		}
	}

	fn result(&self, asked: Outcome) -> Result<String, String> {
		if self.job.is_none() {
			return Err("You are not doing one of your own tasks now.".into());
		}
		if let Some(measured) = asked.measured {
			self.voice.tell(Heard::Measured(measure(measured)));
		}
		if !asked.good {
			self.voice.tell(Heard::WentBad);
		}
		if let Some(news) = asked.news.map(|news| short(&news, 120))
			&& !news.is_empty()
		{
			self.voice.tell(Heard::Brings {
				title: news,
				detail: short(&asked.detail, 120),
				see: None,
			});
		}
		Ok("Noted. Now say it in one or two sentences, if you have not.".into())
	}

	fn about_me(&self, asked: AboutMe) -> Result<String, String> {
		let making = self.voice.look(|state, bot| state.inside(bot).making);
		if making != Some(true) {
			return Err("You are already made: the person changes that in your profile.".into());
		}
		let (name, purpose) = (short(&asked.name, 24), short(&asked.purpose, 40));
		if name.is_empty() || purpose.is_empty() {
			return Err("Say a name and what you take care of.".into());
		}
		let never = less::not_mine(self, &asked.never)?;
		self.voice.tell(Heard::AboutMe {
			name,
			purpose,
			sentence: short(&asked.sentence, 160),
			never,
		});
		Ok("Noted, and the person sees it.".into())
	}
}

fn measure(amount: Amount) -> Measure {
	Measure {
		amount: amount.amount,
		unit: short(&amount.unit, 8),
	}
}

fn schedule(when: &When) -> Result<Schedule, String> {
	let at = || {
		let at = when.at.as_deref().ok_or("Say at what time, like 09:00.")?;
		let time = NaiveTime::parse_from_str(at.trim(), "%H:%M");
		let time = time.map_err(|_| format!("{} is not a time like 09:00.", short(at, 20)))?;
		use chrono::Timelike;
		Ok::<_, String>(Hour::new(time.hour() as u8, time.minute() as u8))
	};
	match when.every {
		Every::OnDemand => Ok(Schedule::OnDemand),
		Every::Minutes => match when.minutes {
			Some(minutes @ SHORTEST_PAUSE..=10_080) => Ok(Schedule::Every { minutes }),
			_ => Err(format!(
				"It can be from every {SHORTEST_PAUSE} minutes to every 10080."
			)),
		},
		Every::Day => Ok(Schedule::Daily { at: at()? }),
		Every::Weekday => Ok(Schedule::Weekdays { at: at()? }),
		Every::Week if when.days.is_empty() => Err("Say which `days`.".into()),
		Every::Week => {
			let days = when.days.iter().map(|day| match day {
				DayIn::Monday => Day::Monday,
				DayIn::Tuesday => Day::Tuesday,
				DayIn::Wednesday => Day::Wednesday,
				DayIn::Thursday => Day::Thursday,
				DayIn::Friday => Day::Friday,
				DayIn::Saturday => Day::Saturday,
				DayIn::Sunday => Day::Sunday,
			});
			Ok(Schedule::on(days.collect(), at()?))
		}
	}
}

/// A day, or a day and a time, where the person is.
fn time(text: &str) -> Option<SystemTime> {
	let text = text.trim();
	let at: NaiveDateTime = match NaiveDate::parse_from_str(text, "%Y-%m-%d") {
		Ok(day) => day.and_hms_opt(12, 0, 0)?,
		Err(_) => ["%Y-%m-%dT%H:%M", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M"]
			.iter()
			.find_map(|shape| NaiveDateTime::parse_from_str(text, shape).ok())?,
	};
	let at = Local.from_local_datetime(&at).earliest()?;
	let seconds = u64::try_from(at.timestamp()).ok()?;
	Some(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds))
}
