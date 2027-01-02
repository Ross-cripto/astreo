//! What a bot is given to do things with, and what it has to say to each. The notes of each field
//! are for the model, which reads them in the schema.

use schemars::{JsonSchema, generate::SchemaSettings};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;

use crate::tools::Tool;

/// What a bot is, which says what it is given. It is the same for as long as it is awake.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Kind {
	/// The one that comes with Astreo.
	pub helper: bool,
	/// It answers where the harness of a project is made.
	pub in_harness: bool,
	/// The person is still saying what it is.
	pub making: bool,
	/// It can run commands in some project.
	pub runs: bool,
	/// The person lets agents look for things in the web, in all of its projects.
	pub searches: bool,
	/// There is a browser in this computer for it to have one of its own.
	pub browses: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Files {
	/// What you are doing, in 3 to 6 words of the person's language: "Busco dónde se cobra".
	pub step: String,
	/// The name or the number of the project.
	pub project: String,
	/// Only the files whose path has all these words.
	#[serde(default)]
	pub find: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Read {
	/// What you are doing, in 3 to 6 words of the person's language.
	pub step: String,
	/// The name or the number of the project.
	pub project: String,
	/// From the folder of the project.
	pub path: String,
	/// The first line to read.
	#[serde(default)]
	pub first: Option<u32>,
	/// The last one.
	#[serde(default)]
	pub last: Option<u32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Search {
	/// What you are doing, in 3 to 6 words of the person's language.
	pub step: String,
	/// The name or the number of the project.
	pub project: String,
	/// The exact text to look for. Upper and lower case are the same.
	pub text: String,
	/// Only in this folder or file.
	#[serde(default)]
	pub path: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct History {
	/// What you are doing, in 3 to 6 words of the person's language.
	pub step: String,
	/// The name or the number of the project.
	pub project: String,
	/// Only what changed this file.
	#[serde(default)]
	pub path: Option<String>,
	/// A commit, to read what it changed.
	#[serde(default)]
	pub commit: Option<String>,
	/// How many commits, 20 if not said.
	#[serde(default)]
	pub most: Option<u32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Tasks {
	/// What you are doing, in 3 to 6 words of the person's language.
	pub step: String,
	/// The name or the number of the project.
	pub project: String,
	/// The number of one task, to read what was said in it and what it changed.
	#[serde(default)]
	pub task: Option<i64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Run {
	/// What you are doing, in 3 to 6 words of the person's language: "Paso las pruebas".
	pub step: String,
	/// The name or the number of the project.
	pub project: String,
	/// One command line.
	pub command: String,
	/// How this is for what the person let you do it, in one short sentence of their language that they
	/// see. Only when <astreo> says that it is for something only.
	#[serde(default)]
	pub why: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ShowFinding {
	/// What is wrong, in one short sentence.
	pub title: String,
	/// Where and since when, in a few words.
	#[serde(default)]
	pub detail: String,
	/// It had not happened before.
	#[serde(default)]
	pub new: bool,
	/// The name or the number of the project.
	pub project: String,
	pub path: String,
	/// The line that fails. The ones around it are shown with it.
	pub line: u32,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ShowRows {
	/// From 1 to 8.
	pub rows: Vec<RowIn>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct RowIn {
	pub title: String,
	/// Under the title, in a few words.
	#[serde(default)]
	pub detail: String,
	/// The figure to compare: a price, a time, a size.
	#[serde(default)]
	pub value: String,
	/// Only for the best one: why it is, in two or three words.
	#[serde(default)]
	pub best: Option<String>,
	/// The address of its page, if you have seen it.
	#[serde(default)]
	pub link: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ShowChart {
	pub title: String,
	/// What the values are of: "s", "MB", "%".
	#[serde(default)]
	pub unit: String,
	/// From the oldest to the newest, at least two.
	pub points: Vec<PointIn>,
	/// Over this it is bad.
	#[serde(default)]
	pub limit: Option<f64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct PointIn {
	/// The day, or the day and the time: "2026-12-31" or "2026-12-31T09:30".
	pub at: String,
	pub value: f64,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ShowPictures {
	pub title: String,
	/// From 1 to 6.
	pub pictures: Vec<PictureIn>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct PictureIn {
	/// The name or the number of the project it is in.
	#[serde(default)]
	pub project: Option<String>,
	/// A PNG or a JPEG.
	#[serde(default)]
	pub path: Option<String>,
	/// Instead of a file, the page of your browser as it is now.
	#[serde(default)]
	pub page: bool,
	/// What it is, in a few words.
	pub text: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Ask {
	/// From 2 to 4 answers of one to four words. The first one is the yes, and begins with that word when
	/// it lets you do something or makes a task.
	pub options: Vec<String>,
	/// What the first answer lets you do, one time, when it is something you ask for each time.
	#[serde(default)]
	pub lets: Option<Lets>,
	/// The task of your own that the first answer makes. The person can change its time.
	#[serde(default)]
	pub job: Option<JobIn>,
	/// A folder that the first answer makes a project. Only Astreo's own helper can.
	#[serde(default)]
	pub add_project: Option<String>,
	/// A project of GitHub, as `owner/name`, that the first answer brings. Only Astreo's own helper can,
	/// when `bring_project` said that it has to be asked.
	#[serde(default)]
	pub bring: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Lets {
	pub what: What,
	/// The name or the number of the project. For all but `browse`.
	#[serde(default)]
	pub project: Option<String>,
	/// For `browse`: the site, such as "example.com".
	#[serde(default)]
	pub site: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum What {
	/// Read its files, its history and its tasks.
	Read,
	/// Run commands in a copy of it, closed in.
	Run,
	/// Open tasks in it for an agent to do.
	OpenTasks,
	/// Go to the pages of a site with your browser, and fill in what they have.
	Browse,
}

/// Something that you can be let to do, in one place or in all of them.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Anywhere {
	pub what: What,
	/// The name or the number of the project. Without it, it is all of them, also the ones to come.
	#[serde(default)]
	pub project: Option<String>,
	/// For `browse`: the site, such as "example.com". Without it, it is all of them.
	#[serde(default)]
	pub site: Option<String>,
}

/// What the person no longer wants you to do by yourself.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct DoLess {
	pub what: Vec<Anywhere>,
	pub from_now_on: HoldIn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum HoldIn {
	/// You ask each time.
	Ask,
	/// You do not do it, nor ask for it.
	Never,
}

/// Something that is not your thing.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct NotMine {
	/// In two to five words, in the infinitive: "Cambiar el código".
	pub text: String,
	/// What it is, when it is one of these. Then it can't be done at all.
	#[serde(default)]
	pub is: Option<Anywhere>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct PauseBot {
	/// The name or the number of the bot.
	pub bot: String,
	/// To pause it, or to wake it.
	pub paused: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct AskLeave {
	/// What you would do by yourself, in the infinitive and without the project: "Leer el código".
	pub title: String,
	/// What you would use it for and nothing else: "Solo para buscar el fallo del pago".
	pub only: String,
	/// What it takes. The fewest that serve, and no more than 6.
	pub lets: Vec<Lets>,
	/// How many times a day at most, when it is something you do and not something you read.
	#[serde(default)]
	pub per_day: Option<u32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct OpenTask {
	/// The name or the number of the project.
	pub project: String,
	/// What its agent has to do. The first line is the title of the task, of up to 60 letters. Then
	/// all it needs to know, because it does not see this conversation: what happens, where, and how
	/// to know that it is done.
	pub text: String,
	/// How this is for what the person let you do it, in one short sentence of their language that they
	/// see. Only when <astreo> says that it is for something only.
	#[serde(default)]
	pub why: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct AskBot {
	/// The name or the number of the bot.
	pub bot: String,
	/// What it is about, in two to five words.
	pub about: String,
	/// What you ask, with all it needs to know.
	pub text: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Remember {
	/// One fact in one short sentence, in the language of the person, that will make sense another day.
	pub text: String,
	/// It is how the person likes things in everything, so all the bots and agents have to know it. The
	/// person says yes to it first.
	#[serde(default)]
	pub for_all: bool,
	/// The exact words of what you remember and this corrects. Never the same thing twice.
	pub instead_of: Option<String>,
}

/// What a bot does by itself from time to time.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct JobIn {
	/// In three to six words, in the infinitive: "Mirar los registros".
	pub name: String,
	/// What you have to do each time, for you to read it then.
	pub what: String,
	pub when: When,
	/// How what comes of it is shown.
	#[serde(default)]
	pub view: ViewIn,
	/// When the person hears of it.
	#[serde(default)]
	pub tells: TellsIn,
	/// For `tells: over`: the amount, and what it is of.
	#[serde(default)]
	pub over: Option<Amount>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct When {
	pub every: Every,
	/// For `week`: which ones.
	#[serde(default)]
	pub days: Vec<DayIn>,
	/// The time of the day, like "09:00". For all but `minutes` and `on_demand`.
	#[serde(default)]
	pub at: Option<String>,
	/// For `minutes`: how many, 5 at least.
	#[serde(default)]
	pub minutes: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum Every {
	/// Only when the person asks.
	OnDemand,
	Minutes,
	Day,
	/// From Monday to Friday.
	Weekday,
	/// Some `days` of each week, or one.
	Week,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum DayIn {
	Monday,
	Tuesday,
	Wednesday,
	Thursday,
	Friday,
	Saturday,
	Sunday,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum ViewIn {
	/// The values of each time, one after another.
	Chart,
	Card,
	#[default]
	Sentence,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum TellsIn {
	#[default]
	Always,
	/// Only when something is wrong.
	Failing,
	/// Only when what it measures goes over an amount, or something is wrong.
	Over,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Amount {
	pub amount: f64,
	/// "s", "MB", "%".
	#[serde(default)]
	pub unit: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ChangeJob {
	/// Its number.
	pub job: i64,
	/// To stop doing it for a while, or to do it again.
	#[serde(default)]
	pub on: Option<bool>,
	#[serde(default)]
	pub what: Option<String>,
	#[serde(default)]
	pub when: Option<When>,
	/// To stop doing it for good.
	#[serde(default)]
	pub remove: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct CardAbout {
	/// The numbers of the tasks it is about, if it is about some.
	#[serde(default)]
	pub tasks: Vec<i64>,
	/// If you showed rows, a chart or pictures here: two or three words for the button that
	/// opens them, in the language of the person, such as «See the flights».
	#[serde(default)]
	pub see: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Outcome {
	/// What you looked at is as it should be.
	pub good: bool,
	/// What you measured, if this task measures something.
	#[serde(default)]
	pub measured: Option<Amount>,
	/// What the person has to know of it, in one short sentence, if they have to.
	#[serde(default)]
	pub news: Option<String>,
	/// Where and since when, in a few words.
	#[serde(default)]
	pub detail: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct AboutMe {
	/// One word, two at most.
	pub name: String,
	/// What you take care of, in two to five words.
	pub purpose: String,
	/// The same in a sentence that begins with a verb in the infinitive.
	pub sentence: String,
	/// What is not your thing, three at most. They take the place of the ones you said before.
	#[serde(default)]
	pub never: Vec<NotMine>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Overview {
	/// What you are doing, in 3 to 6 words of the person's language.
	pub step: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct FindFolder {
	/// What you are doing, in 3 to 6 words of the person's language.
	pub step: String,
	/// Part of the name of the folder.
	pub name: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct AddProject {
	/// The whole path of the folder. It can start with ~/.
	pub path: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct NewProject {
	/// What it is called, in one to three words. It is also the name of its folder.
	pub name: String,
	/// What could be done first in it, from what the person told you and in their language: up to three,
	/// each in three to eight words, the first one a first version that can be seen. They are shown to the
	/// person to choose from, and none of them is begun by itself.
	#[serde(default)]
	pub first_steps: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct MakeBot {
	/// One word, two at most.
	pub name: String,
	/// What it takes care of, in two to five words.
	pub purpose: String,
	/// The same in a sentence that begins with a verb in the infinitive.
	pub sentence: String,
	/// The first thing it says to the person, in one sentence.
	pub hello: String,
	/// What it can do by itself. The fewest that its purpose needs.
	#[serde(default)]
	pub can: Vec<Lets>,
	/// What it has to ask for each time.
	#[serde(default)]
	pub asks: Vec<Lets>,
	/// What is not its thing, three at most: what somebody could expect of it and it will not do.
	#[serde(default)]
	pub never: Vec<NotMine>,
	#[serde(default)]
	pub job: Option<JobIn>,
	/// The answer that makes it, which begins with «yes», and the one that does not, in one to four words
	/// each.
	pub yes: String,
	pub no: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct AgentsIn {
	/// What you are doing, in 3 to 6 words of the person's language.
	pub step: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct MakeAgent {
	/// The number of the agent it changes, which is one that you made. All of the rest is then how it will
	/// be, also what stays the same. Nothing for a new one.
	#[serde(default)]
	pub changes: Option<i64>,
	/// One word, two at most.
	pub name: String,
	/// What it does, in three to eight words that begin with a verb, without a full stop.
	pub line: String,
	/// What it is told, in the person's language, which they read before they say yes. Under 1500 letters
	/// if you can, and never over 3000. What it looks at, how it makes sure of what it finds, what it must
	/// not report and how it writes what it found. It sees the code of a task and its changes and can run
	/// its tests, and nothing else: no internet, no browser, no page on a screen.
	pub instructions: String,
	/// It changes files. Only if the person said that it has to. Without it, it only looks.
	#[serde(default)]
	pub writes: bool,
	/// When it comes. One that changes files is always called.
	#[serde(default)]
	pub comes: Comes,
	/// How it looks. Without it, it gets one of its own.
	#[serde(default)]
	pub face: Option<FaceIn>,
	/// A plain yes and a plain no and nothing more, in the person's language, such as «Sí» and «No».
	pub yes: String,
	pub no: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum Comes {
	/// Only when the person calls it in a task.
	#[default]
	Called,
	/// At the end of each task.
	AfterEach,
	/// At the end of the tasks that touch who can get in: sessions, permissions, payments, keys.
	Access,
	/// At the end of the tasks that change what people see.
	Seen,
	/// At the end of the tasks that touch the data that is kept.
	Data,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct FaceIn {
	pub shape: Shape,
	pub color: Color,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum Shape {
	Ball,
	Hexagon,
	Drop,
	Cloud,
	Capsule,
	Peak,
	Box,
	Egg,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum Color {
	Orange,
	Green,
	Blue,
	Purple,
	Red,
	Sky,
	Yellow,
	Pink,
	Gray,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct UploadProject {
	/// What you are doing, in 3 to 6 words of the person's language.
	pub step: String,
	/// The name or the number of the project.
	pub project: String,
	/// What it is called there: only letters without accents, numbers, `-`, `_` and `.`.
	pub name: String,
	/// A plain yes and a plain no and nothing more, in the person's language, such as «Sí» and «No».
	pub yes: String,
	pub no: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Guardrails {
	/// What you are doing, in 3 to 6 words of the person's language.
	pub step: String,
	/// The name or the number of the project.
	pub project: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct SetGuardrail {
	/// The name or the number of the project, or nothing for all of them.
	#[serde(default)]
	pub project: Option<String>,
	/// The id of the one it takes the place of.
	#[serde(default)]
	pub replaces: Option<String>,
	/// As the description of this tool says.
	#[schemars(with = "serde_json::Map<String, Value>")]
	pub guardrail: Value,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct RemoveGuardrail {
	pub id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct FindProjects {
	/// What you are doing, in 3 to 6 words of the person's language.
	pub step: String,
	/// A few words that its description would have, in English if it is not of one country, or its link.
	pub what: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct StudyProject {
	/// What you are doing, in 3 to 6 words of the person's language.
	pub step: String,
	/// As `owner/name`, or its link.
	pub project: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct FindWork {
	/// What you are doing, in 3 to 6 words of the person's language.
	pub step: String,
	/// As `owner/name`, or its link.
	pub project: String,
	/// One of its issues, to read all that it says and whether somebody is doing it.
	#[serde(default)]
	pub number: Option<u64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct BringProject {
	/// What you are doing, in 3 to 6 words of the person's language.
	pub step: String,
	/// As `owner/name`, or its link.
	pub project: String,
	/// The person wants to send them something, and not only to read it or to try it.
	pub to_send: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct WebOpen {
	/// What you are doing, in 3 to 6 words of the person's language: "Abro la web de Vuela Sur".
	pub step: String,
	/// The address, such as "https://example.com/flights".
	pub address: String,
	/// How this is for what the person let you do it, in one short sentence of their language that they
	/// see. Only when <astreo> says that it is for something only.
	#[serde(default)]
	pub why: Option<String>,
}

/// For what needs nothing more than being told.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct WebStep {
	/// What you are doing, in 3 to 6 words of the person's language.
	pub step: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct WebPress {
	/// What you are doing, in 3 to 6 words of the person's language: "Elijo el vuelo de las 9".
	pub step: String,
	/// Its number in the page as you saw it last.
	pub part: usize,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct WebWrite {
	/// What you are doing, in 3 to 6 words of the person's language.
	pub step: String,
	/// The number of the field in the page as you saw it last.
	pub part: usize,
	/// It takes the place of what the field has.
	pub text: String,
	/// To press Enter after it, as in a search.
	#[serde(default)]
	pub enter: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct WebChoose {
	/// What you are doing, in 3 to 6 words of the person's language.
	pub step: String,
	/// The number of the list in the page as you saw it last.
	pub part: usize,
	/// The option, as the list says it.
	pub option: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct WebScroll {
	/// What you are doing, in 3 to 6 words of the person's language.
	pub step: String,
	/// How many screens down, or up with a minus: 1, 0.5, -2.
	pub screens: f64,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Nothing {}

/// What a model wrote, as one of the above. What is wrong with it is said for the model to correct.
pub(super) fn read<T: DeserializeOwned>(input: Value) -> Result<T, String> {
	serde_json::from_value(input).map_err(|error| format!("The input is not right: {error}."))
}

fn tool<T: JsonSchema>(name: &'static str, about: &str) -> Tool {
	let mut settings = SchemaSettings::draft07();
	settings.inline_subschemas = true;
	settings.meta_schema = None;
	let mut schema = settings.into_generator().into_root_schema_for::<T>();
	// Its name here says nothing to a model.
	schema.remove("title");
	Tool::new(name, about, schema.to_value())
}

/// How a guardrail is written, without the order that it begins with.
fn shape() -> &'static str {
	let all = crate::limits::Proposal::INSTRUCTIONS;
	all.split_once('\n').map_or(all, |(_, shape)| shape)
}

pub(super) fn tools(kind: Kind) -> Vec<Tool> {
	let mut tools = vec![
		tool::<Files>("files", "List the files of a project that you can read."),
		tool::<Read>(
			"read",
			"Read a file of a project, with the number of each line.",
		),
		tool::<Search>("search", "Look for a text in the files of a project."),
		tool::<History>(
			"history",
			"The last commits of a project, or what one of them changed.",
		),
		tool::<Tasks>(
			"tasks",
			"The tasks of a project, where agents work for the person: how each one is and what it waits for.",
		),
	];
	if kind.in_harness || kind.helper {
		tools.extend([
			tool::<Guardrails>(
				"guardrails",
				"The guardrails that hold in a project, each with its id and what it stops.",
			),
			tool::<SetGuardrail>(
				"set_guardrail",
				&format!(
					"Make a guardrail or change one, because the person asked for it now. It is tried before it \
					 is kept. One that lets more through than before, or that has a program, waits for the \
					 person's yes in the window.\n\n\
					 The guardrail is an object like this:\n{}",
					shape()
				),
			),
			tool::<RemoveGuardrail>(
				"remove_guardrail",
				"Take a guardrail out, because the person asked for it now. It always waits for their yes in the window.",
			),
		]);
	}
	if kind.in_harness {
		return tools;
	}
	tools.extend([
		tool::<ShowFinding>(
			"show_finding",
			"Show a failure that you found in the code, with its lines. They are read from the file.",
		),
		tool::<ShowRows>(
			"show_rows",
			"Show things to compare or to choose from, one in each row.",
		),
		tool::<ShowChart>("show_chart", "Show how an amount changes with time."),
		tool::<ShowPictures>(
			"show_pictures",
			"Show pictures that are in a project, or of the page of your browser, side by side.",
		),
		tool::<Ask>(
			"ask",
			"Ask the person to choose. Write the question first, as what you say: this only puts the answers \
			 under it. It ends your turn, and what they choose is the next message.",
		),
		tool::<AskLeave>(
			"ask_leave",
			"Ask to be let do something by yourself from now on. Write first why you need it, in one sentence: \
			 this puts the request under it. It ends your turn.",
		),
		tool::<OpenTask>(
			"open_task",
			"Open a task in a project, where an agent does the work in a copy of its own. It is shown.",
		),
		tool::<AskBot>(
			"ask_bot",
			"Ask another bot for something that it takes care of. It ends your turn, and the answer is the next message.",
		),
		tool::<Remember>(
			"remember",
			"Keep something that will be of use another day. Never a password or a key.",
		),
		tool::<JobIn>(
			"new_job",
			"Do something by yourself from time to time, because the person asked for it now. It is shown.",
		),
		tool::<ChangeJob>(
			"change_job",
			"Change one of your own tasks, because the person asked for it now.",
		),
		tool::<CardAbout>(
			"card",
			"When the person has to hear of something and may not be looking, say which tasks it is about \
			 and what there is to see here. It goes on the card that they get.",
		),
		tool::<DoLess>(
			"do_less",
			"Stop doing something by yourself, because the person said so now: from then on you ask each time, or \
			 never do it. It only takes away. To be let do more, there is `ask_leave`.",
		),
		tool::<Nothing>(
			"pause",
			"Rest when this turn ends, because the person asked for it now: you do none of your own tasks until \
			 they wake you or write to you.",
		),
		tool::<Outcome>(
			"result",
			"Say how it went, at the end of each of your own tasks.",
		),
	]);
	if kind.making {
		tools.push(tool::<AboutMe>(
			"about_me",
			"Take a name and say what you take care of, as soon as you know it. Again if it changes.",
		));
	}
	if kind.runs {
		let mut run = tool::<Run>(
			"run",
			"Run a command in a clean copy of the last commit of a project, closed in: it reaches nothing outside \
			 but the libraries. What it changes is lost.",
		);
		run.time = super::run::TIME + std::time::Duration::from_secs(30);
		tools.push(run);
	}
	if kind.helper {
		tools.extend([
			tool::<Overview>(
				"overview",
				"How everything is: each project with its tasks and its pull requests, what waits for the person \
				 and why, the bots and the limits.",
			),
			tool::<FindFolder>(
				"find_folder",
				"Look for a folder by its name where the person has their projects.",
			),
			tool::<AddProject>(
				"add_project",
				"Make a folder of this computer a project. If the person did not write its path, ask first with \
				 `ask` and its `add_project`.",
			),
			tool::<NewProject>(
				"new_project",
				"Begin a project from nothing: an empty folder with git, in the folder Astreo of the person's \
				 home. It stays in this computer.",
			),
			tool::<MakeBot>(
				"make_bot",
				"Propose a bot, once you know what it is for. Write first in one or two sentences what it would \
				 do and when. The person sees all it could do and says yes or no, and your turn ends.",
			),
			tool::<AgentsIn>(
				"agents",
				"The agents for one job that the person uses, with what the ones that you made are told, and the \
				 ones of the market that they do not use.",
			),
			tool::<MakeAgent>(
				"make_agent",
				"Propose an agent for one job, or a change in one that you made. Write first in one or two \
				 sentences what it would do. The person reads all of it, also what it is told, and says yes or \
				 no, and your turn ends. If they say yes, Astreo has it with the others.",
			),
			tool::<PauseBot>(
				"pause_bot",
				"Pause a bot or wake it, because the person asked for it now. While it is paused it does none of its \
				 tasks, and what came due is not done when it wakes.",
			),
			tool::<FindProjects>(
				"find_projects",
				"Look for open source projects of others on GitHub, or for the one of a link.",
			),
			tool::<StudyProject>(
				"study_project",
				"Whether a project of others is alive and takes changes, and what its people ask of who sends them.",
			),
			tool::<FindWork>(
				"find_work",
				"What is open in a project of others that nobody is doing, or one of its issues.",
			),
			Tool {
				time: super::others::TIME,
				..tool::<BringProject>(
					"bring_project",
					"Bring a project of GitHub to this computer, of the person or of others. It says if the \
					 person has to be asked first. It waits until it is here, which can be minutes, and the person sees each step.",
				)
			},
			Tool {
				time: super::others::TIME,
				..tool::<UploadProject>(
					"upload_project",
					"Propose to send a project that is only in this computer to the person's account of GitHub, \
					 when they ask for it. Write first, in one sentence, what you would do. They see the account \
					 and the name, choose whether only they see it, and say yes or no, and your turn ends. If \
					 they say yes it is done, and you use this again to know how it went.",
				)
			},
		]);
	}
	if kind.browses {
		tools.extend(web_tools());
	}
	tools
}

/// Each one that does something in the page answers with how the page is after it.
fn web_tools() -> Vec<Tool> {
	let mut tools = vec![
		tool::<WebOpen>(
			"web_open",
			"Go to a page with your browser, which the person sees live. It answers with what the page says, where \
			 each thing that can be used has its number: `[3] button \"Search\"`.",
		),
		tool::<WebStep>(
			"web_look",
			"See the page as it is now, with a picture of what is on screen.",
		),
		tool::<WebPress>("web_press", "Press a link, a button or a box of the page."),
		tool::<WebWrite>("web_write", "Write in a field of the page."),
		tool::<WebChoose>("web_choose", "Choose an option of a list of the page."),
		tool::<WebScroll>(
			"web_scroll",
			"Move the page up or down, to see another part in the picture or for it to load more.",
		),
		tool::<WebStep>("web_back", "Go back to the page before."),
		tool::<Nothing>(
			"web_hand_over",
			"Give the browser to the person for what only they do: paying, sending, signing in, or what the page \
			 asks. Write first, as what you say, what they have to do. It ends your turn, and when they give it \
			 back you go on.",
		),
		tool::<Nothing>(
			"web_close",
			"Close your browser, when it is of no more use.",
		),
	];
	for tool in &mut tools {
		tool.time = super::web::TIME;
	}
	tools
}
