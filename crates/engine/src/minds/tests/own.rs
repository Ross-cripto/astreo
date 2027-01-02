//! The projects of the person: what they begin with, those that come from a link and those that go up
//! to GitHub, with a script in the place of `gh` and folders in the place of its repositories.

use std::os::unix::fs::PermissionsExt;

use super::*;
use crate::{
	Origin,
	forge::slug,
	git::run::{Git, STRANGERS},
	others::{
		AddStep, AddTrouble, Fork, Stage, Upload, UploadStage, UploadStep, UploadTrouble,
		tests::user,
	},
	project::testing::git_in,
};

const GH: &str = r#"here=$(dirname "$0")
printf '%s\n' "$*" >>"$here/asked"
missing() { echo 'gh: Not Found (HTTP 404)' >&2; exit 1; }
case "$*" in
	*"-X POST user/repos"*)
		input=$(cat)
		printf '%s\n' "$input" >>"$here/made"
		name=$(printf '%s' "$input" | sed 's/.*"name":"\([^"]*\)".*/\1/')
		private=$(printf '%s' "$input" | sed 's/.*"private":\([a-z]*\).*/\1/')
		if [ -e "$here/ada/$name.json" ]; then
			echo '{"message":"Repository creation failed.","errors":[{"message":"name already exists on this account"}]}'
			echo 'gh: Repository creation failed. (HTTP 422)' >&2
			exit 1
		fi
		mkdir -p "$here/ada"
		[ -e "$here/broken" ] || git init -q --bare "$here/ada/$name"
		[ -e "$here/open" ] && private=false
		printf '{"full_name":"ada/%s","default_branch":"main","size":0,"private":%s,"permissions":{"push":true}}' \
			"$name" "$private" >"$here/ada/$name.json"
		cat "$here/ada/$name.json"
		;;
	*" user")
		[ -e "$here/out" ] && exit 4
		if [ -e "$here/slow" ]; then
			touch "$here/waits"
			while [ -e "$here/slow" ]; do sleep 0.02; done
			exit 1
		fi
		cat "$here/user" ;;
	"config get git_protocol --host github.com")
		while [ -e "$here/hold" ]; do sleep 0.02; done
		cat "$here/protocol" ;;
	*" repos/"*) cat "$here/$(echo "$*" | sed 's,.* repos/,,').json" 2>/dev/null || missing ;;
	*) exit 1 ;;
esac
"#;

/// Whose eyes see a project, and what the person can do there.
const THEIRS: &str = r#""private":true,"permissions":{"push":true}"#;
const ONLY_READ: &str = r#""private":true,"permissions":{"push":false}"#;

/// A project with two branches in the account of somebody.
fn on_github(app: &App, name: &str, about: &str) {
	let place = app.folder.path();
	signs_in(app);
	let there = place.join(name);
	fs::create_dir_all(&there).unwrap();
	git_in(&there, &["init", "-q", "-b", "trunk"]);
	fs::write(there.join("leeme.txt"), "uno\n").unwrap();
	git_in(&there, &["add", "."]);
	git_in(&there, &["commit", "-q", "-m", "start"]);
	git_in(&there, &["branch", "other"]);
	let about = format!(r#"{{"full_name":"{name}","default_branch":"trunk","size":1,{about}}}"#);
	fs::write(place.join(format!("{name}.json")), about).unwrap();
	// It would run in any other that is made.
	let hooks = place.join("template/hooks");
	fs::create_dir_all(&hooks).unwrap();
	fs::write(hooks.join("post-checkout"), "#!/bin/sh\ntouch ../ran\n").unwrap();
	let config = format!(
		"[init]\n\ttemplateDir = {}\n",
		place.join("template").display()
	);
	fs::write(place.join("person.gitconfig"), config).unwrap();
}

/// The person has their account at hand.
fn signs_in(app: &App) {
	let place = app.folder.path();
	fs::write(place.join("gh"), GH).unwrap();
	fs::write(place.join("protocol"), "https\n").unwrap();
	fs::write(place.join("user"), user("ada")).unwrap();
	app.reaches();
}

/// What goes up with the project of the tests, which has more than what should.
fn shop_to_send(app: &App) -> PathBuf {
	signs_in(app);
	let shop = app.folder.path().join("shop");
	git_in(&shop, &["branch", "draft"]);
	git_in(&shop, &["tag", "v1"]);
	let hook = shop.join(".git/hooks/pre-push");
	fs::create_dir_all(hook.parent().unwrap()).unwrap();
	fs::write(&hook, "#!/bin/sh\ntouch ran\n").unwrap();
	fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
	shop
}

fn proposes(name: &str) -> Value {
	let with = json!({ "step": "Look", "project": "shop", "name": name, "yes": "Sí", "no": "No" });
	uses("upload_project", with)
}

fn bring(name: &str) -> Value {
	let with = json!({ "step": "Bring it", "project": name, "to_send": false });
	uses("bring_project", with)
}

fn said(folder: &Path, args: &[&str]) -> String {
	let output = std::process::Command::new("git")
		.current_dir(folder)
		.args(args)
		.env("GIT_CONFIG_GLOBAL", "/dev/null")
		.output()
		.unwrap();
	String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

impl App {
	fn brought(&self) -> Arc<crate::Project> {
		let adding = self.adding().unwrap();
		let Stage::Added(id) = adding.stage else {
			panic!("{adding:?}");
		};
		self.world.project(id).unwrap().clone()
	}

	fn upload(&self) -> Option<Upload> {
		let said = self.talks.get(&HELPER)?.said.iter().rev();
		let pieces = said.flat_map(|said| match &said.what {
			What::Bot { pieces } => pieces.as_slice(),
			What::Person { .. } => &[],
		});
		let mut uploads = pieces.filter_map(|piece| match &**piece {
			Piece::Upload(upload) => Some(upload.clone()),
			_ => None,
		});
		uploads.next()
	}

	fn answers_upload(&self, answer: &str, public: bool) {
		self.bot(BotCommand::Upload {
			bot: HELPER,
			question: self.asked().id,
			answer: answer.into(),
			public,
		});
	}

	#[track_caller]
	fn uploads(&mut self) -> Upload {
		self.until("the end of it", |app| {
			(app.upload()).is_some_and(|upload| !upload.is_under_way())
		});
		self.rests();
		self.upload().unwrap()
	}

	#[track_caller]
	fn fails(&mut self) -> UploadTrouble {
		match self.uploads().stage {
			UploadStage::Failed(trouble) => trouble,
			stage => panic!("{stage:?}"),
		}
	}

	/// What was asked to be made in the account.
	fn made(&self) -> Vec<Value> {
		let made = fs::read_to_string(self.folder.path().join("made")).unwrap_or_default();
		made.lines()
			.map(|it| serde_json::from_str(it).unwrap())
			.collect()
	}

	fn projects_folder(&self) -> PathBuf {
		self.folder.path().canonicalize().unwrap().join("Astreo")
	}

	fn first_steps(&mut self, project: ProjectId) -> Vec<String> {
		self.engine.send(Command::OpenTasks(project));
		let reads = |app: &App| {
			app.state(move |state| {
				let page = state.data.tasks_pages.get(&project);
				page.filter(|page| page.copies.is_some())
					.map(|page| page.first_steps.clone())
			})
		};
		self.until("its page", |app| reads(app).is_some());
		reads(self).unwrap()
	}

	fn project(&self, name: &str) -> ProjectId {
		let mut all = self.world.projects.iter();
		all.find(|project| project.name == name).unwrap().id
	}
}

#[test]
fn a_new_project_says_what_to_do_first_until_it_has_a_task() {
	let mut app = App::new();
	let steps = ["A first version, to see it", "Note it with a tap"];
	let with = json!({ "name": "riego", "first_steps": steps });
	app.does(json!([[uses("new_project", with)]]));
	app.ask("A page to write down when I water the plants");
	app.until("the project", |app| app.world.projects.len() == 2);
	let riego = app.project("riego");
	assert_eq!(app.first_steps(riego), steps);
	assert!(app.first_steps(SHOP).is_empty());

	let mut app = app.reopen();
	assert_eq!(app.first_steps(riego), steps);
	app.state(move |state| state.make_task(riego, "A first version".into(), Agent::Claude));
	app.until("the task", |app| {
		let riego = app.world.project(riego).unwrap();
		!riego.tasks.is_empty()
	});
	app.engine.send(Command::OpenTasks(riego));
	app.until("no more ideas", |app| {
		app.state(move |state| state.data.tasks_pages[&riego].first_steps.is_empty())
	});

	// It has begun, whatever becomes of that task.
	let left: i64 = app.state(|state| {
		let store = state.store.as_ref().unwrap();
		let count = "SELECT COUNT(*) FROM first_steps";
		store.db().query_row(count, [], |row| row.get(0)).unwrap()
	});
	assert_eq!(left, 0);
}

#[test]
fn one_of_the_person_comes_from_its_link_as_one_more() {
	let mut app = App::new();
	on_github(&app, "ada/riego", THEIRS);
	app.does(json!([
		[bring("ada/riego"), say("Here")],
		[bring("ada/riego")]
	]));
	app.ask("Trae https://github.com/ada/riego");
	assert_eq!(app.said(), "Here");
	let adding = app.adding().unwrap();
	assert_eq!(adding.fork, Fork::Own);
	let steps: Vec<_> = adding.took.iter().map(|took| took.step).collect();
	assert_eq!(steps, [AddStep::Bring]);
	assert!(app.answers()[0].contains("It is of the person"));

	let riego = app.brought();
	assert_eq!((&*riego.name, riego.origin), ("riego", Origin::Own));
	let place = app.projects_folder().join("riego");
	assert_eq!(riego.path, place);
	assert_eq!(
		app.state(move |state| state.theirs(riego.id).cloned()),
		None
	);
	assert_eq!(
		fs::read_to_string(place.join("leeme.txt")).unwrap(),
		"uno\n"
	);
	assert_eq!(
		said(&place, &["status", "--short", "--branch"]),
		"## trunk...origin/trunk"
	);
	let refs = said(&place, &["for-each-ref", "--format=%(refname)"]);
	let all = [
		"refs/heads/trunk",
		"refs/remotes/origin/HEAD",
		"refs/remotes/origin/other",
		"refs/remotes/origin/trunk",
	];
	assert_eq!(refs.lines().collect::<Vec<_>>(), all);
	let origin = said(&place, &["config", "remote.origin.url"]);
	assert_eq!(origin, "https://github.com/ada/riego.git");
	assert!(!place.join(".git/hooks").exists());
	let there = fs::read_dir(app.projects_folder()).unwrap();
	assert_eq!(
		there.count(),
		1,
		"nothing ran and nothing is left half done"
	);

	// Once it is here there is nothing to bring.
	app.ask("¿Está ada/riego?");
	assert!(
		app.answers()[1].starts_with("It is here"),
		"{:?}",
		app.answers()
	);
	assert_eq!(app.world.projects.len(), 2);
}

#[test]
fn a_private_one_that_can_only_be_read_comes_in_a_box() {
	let mut app = App::new();
	on_github(&app, "club/mapas", ONLY_READ);
	app.does(json!([[bring("club/mapas"), say("Here")]]));
	app.ask("Trae club/mapas");
	assert_eq!(app.adding().unwrap().fork, Fork::Private);
	let maps = app.brought();
	assert_eq!(maps.origin, Origin::Others);
	assert_eq!(maps.path, app.projects_folder().join("mapas"));
	let (key, value) = STRANGERS;
	assert_eq!(said(&maps.path, &["config", "--local", key]), value);
	let id = maps.id;
	let theirs = app.state(move |state| state.theirs(id).cloned()).unwrap();
	assert_eq!(
		(Some(theirs.project), theirs.copy),
		(slug("club/mapas"), None)
	);

	// What is new comes before each task, and what the person has there is not touched.
	let there = app.folder.path().join("club/mapas");
	fs::write(there.join("leeme.txt"), "dos\n").unwrap();
	git_in(&there, &["commit", "-q", "-a", "-m", "two"]);
	let config = format!(
		"[url \"{}\"]\n\tinsteadOf = https://github.com/club/mapas.git\n",
		there.display()
	);
	fs::write(app.folder.path().join("person.gitconfig"), config).unwrap();
	crate::others::refresh(&maps.path, "trunk");
	assert_eq!(said(&maps.path, &["show", "origin/trunk:leeme.txt"]), "dos");
	assert_eq!(
		fs::read_to_string(maps.path.join("leeme.txt")).unwrap(),
		"uno\n"
	);
	assert_eq!(said(&maps.path, &["branch", "--show-current"]), "trunk");
}

#[test]
fn what_the_person_did_not_write_is_asked_and_what_they_have_is_not_touched() {
	let mut app = App::new();
	on_github(&app, "ada/riego", THEIRS);
	let mine = app.projects_folder().join("riego");
	fs::create_dir_all(&mine).unwrap();
	fs::write(mine.join("notas.txt"), "mías").unwrap();
	let ask = json!({ "options": ["Sí", "No"], "bring": "ada/riego" });
	app.does(json!([
		[
			bring("ada/riego"),
			say("It is yours. Do I?"),
			uses("ask", ask)
		],
		[bring("ada/riego"), say("Here")],
	]));
	app.ask("The one of the plants");
	assert!(
		app.answers()[0].starts_with("Not yet"),
		"{:?}",
		app.answers()
	);
	assert!(!app.answers()[0].contains("box"), "{:?}", app.answers());
	let asked = app.asked();
	app.nothing_was_made();

	app.answer(asked.id, "Sí");
	app.until("its answer", |app| app.said().ends_with("Here"));
	app.rests();
	assert_eq!(app.brought().path, app.projects_folder().join("ada-riego"));
	assert_eq!(fs::read_dir(&mine).unwrap().count(), 1);
}

#[test]
fn one_that_was_added_by_its_folder_is_that_one() {
	let mut app = App::new();
	on_github(&app, "ada/shop", THEIRS);
	let shop = app.folder.path().join("shop");
	git_in(
		&shop,
		&["remote", "add", "origin", "git@github.com:Ada/shop.git"],
	);
	app.does(json!([[bring("ada/shop")]]));
	app.ask("Trae ada/shop");
	let answer = format!("It is here: it is the project {}, shop.", SHOP.0);
	assert!(app.answers()[0].starts_with(&answer), "{:?}", app.answers());
	assert_eq!(app.world.projects.len(), 1);
	assert!(!app.projects_folder().exists());
}

#[test]
fn it_can_be_stopped_and_tried_again() {
	let mut app = App::new();
	on_github(&app, "ada/riego", THEIRS);
	fs::write(app.folder.path().join("protocol"), "ssh\n").unwrap();
	app.does(json!([
		[bring("ada/riego")],
		[bring("ada/riego"), say("Here")]
	]));
	let hold = app.folder.path().join("hold");
	fs::write(&hold, "").unwrap();
	app.say("Trae ada/riego");
	app.until("the first step", |app| {
		(app.adding()).is_some_and(|adding| adding.stage == Stage::Doing(AddStep::Bring))
	});
	app.bot(BotCommand::Stop(HELPER));
	app.rests();
	assert!(app.adding().unwrap().is_under_way());
	fs::remove_file(&hold).unwrap();
	let is_stopped = |app: &App| app.adding().unwrap().stage == Stage::Failed(AddTrouble::Stopped);
	app.until("that it stopped", is_stopped);
	assert_eq!(app.world.projects.len(), 1);
	let left = fs::read_dir(app.projects_folder());
	assert_eq!(left.map_or(0, Iterator::count), 0);

	app.bot(BotCommand::BringAgain {
		bot: HELPER,
		answer: "Otra vez".into(),
	});
	app.until("its answer", |app| app.said() == "Here");
	app.rests();
	let origin = said(&app.brought().path, &["config", "remote.origin.url"]);
	assert_eq!(origin, "git@github.com:ada/riego.git");
}

#[test]
fn one_where_nobody_sent_anything_begins_here() {
	let mut app = App::new();
	on_github(&app, "ada/riego", THEIRS);
	let there = app.folder.path().join("ada/riego");
	fs::remove_dir_all(&there).unwrap();
	git_in(app.folder.path(), &["init", "-q", "--bare", "ada/riego"]);
	app.does(json!([[bring("ada/riego")]]));
	app.ask("Trae ada/riego");
	let place = app.brought().path.clone();
	assert_eq!(
		said(&place, &["log", "--format=%s", "trunk"]),
		"First commit"
	);
}

#[test]
fn only_the_yes_of_the_person_sends_a_project_and_only_its_main_branch() {
	let mut app = App::new();
	let shop = shop_to_send(&app);
	app.does(json!([
		[say("To your account, private. Do I?"), proposes("tienda")],
		[proposes("tienda"), say("Done")],
		[say("Again?"), proposes("otra")],
	]));
	app.ask("Súbelo a GitHub");
	let asked = app.asked();
	let power = Power::UploadProject {
		project: SHOP,
		to: slug("ada/tienda").unwrap(),
		public: false,
	};
	assert_eq!(asked.power, Some(power));
	assert_eq!((app.made().len(), app.upload()), (0, None));
	assert_eq!(said(&shop, &["remote"]), "");

	app.answers_upload("Sí", false);
	let upload = app.uploads();
	assert_eq!(upload.stage, UploadStage::Done);
	let steps: Vec<_> = upload.took.iter().map(|(step, _)| *step).collect();
	assert_eq!(
		steps,
		[UploadStep::Check, UploadStep::Make, UploadStep::Send]
	);
	app.until("its answer", |app| app.said() == "Done");
	assert!(app.answers().last().unwrap().contains("only they see it"));

	let made = json!({ "name": "tienda", "private": true, "auto_init": false });
	assert_eq!(app.made(), [made]);
	let there = app.folder.path().join("ada/tienda");
	let refs = ["for-each-ref", "--format=%(refname) %(objectname)"];
	let main = said(&shop, &["rev-parse", "main"]);
	assert_eq!(said(&there, &refs), format!("refs/heads/main {main}"));
	assert!(!shop.join("ran").exists());
	let status = said(&shop, &["status", "--short", "--branch"]);
	assert_eq!(status, "## main...origin/main");
	let origin = said(&shop, &["config", "remote.origin.url"]);
	assert_eq!(origin, "https://github.com/ada/tienda.git");

	// Now it goes somewhere, and that is not changed.
	app.rests();
	app.ask("Súbelo otra vez");
	assert!(app.answers().last().unwrap().contains("already has"));
	assert_eq!(app.made().len(), 1);
}

#[test]
fn everybody_sees_it_only_when_the_person_says_so_there() {
	for (public, answer) in [(true, "Sí"), (false, "sí")] {
		let mut app = App::new();
		shop_to_send(&app);
		app.does(json!([[say("Do I?"), proposes("tienda")], [say("Done")]]));
		app.ask("Súbelo, y que lo vea todo el mundo");
		if public {
			app.answers_upload(answer, true);
		} else {
			// With their words, which are for the question as it is at the start.
			app.reads();
			app.say(answer);
		}
		let upload = app.uploads();
		assert_eq!((upload.stage, upload.public), (UploadStage::Done, public));
		assert_eq!(app.made()[0]["private"], !public);
	}
}

#[test]
fn a_no_or_anything_else_sends_nothing() {
	let mut app = App::new();
	shop_to_send(&app);
	let asks = json!([say("Do I?"), proposes("tienda")]);
	let plain = json!([
		say("It is public. Do I?"),
		uses(
			"upload_project",
			json!({ "step": "Look", "project": "shop", "name": "tienda", "yes": "Sí, público", "no": "No" })
		)
	]);
	app.does(json!([
		asks,
		[say("Fine")],
		plain,
		asks,
		[say("Which?")],
		asks
	]));
	app.ask("Súbelo");
	app.answers_upload("No", true);
	app.until("its answer", |app| app.said() == "Fine");
	app.rests();
	app.ask("Súbelo");
	assert!(app.answers().last().unwrap().contains("are plain"));
	app.ask("Súbelo");
	app.ask("sí, pero con otro nombre");
	assert_eq!((app.upload(), app.made().len()), (None, 0));

	app.state(|state| {
		Arc::make_mut(state.data.bots.insides.get_mut(&HELPER).unwrap()).helper = false;
	});
	app.ask("Súbelo");
	assert_eq!(
		app.answers().last().unwrap(),
		"There is no tool with that name."
	);
	assert_eq!(app.made().len(), 0);
}

#[test]
fn a_key_that_was_once_in_it_stops_it_before_anything_is_made() {
	let mut app = App::new();
	let shop = shop_to_send(&app);
	let key = format!("{}{}", "ghp_", "a8Kq2LmZ7xWc4VtB9nRy3PdF6gHjS5uE1oTi");
	fs::write(shop.join("config.ts"), format!("const key = '{key}'\n")).unwrap();
	git_in(&shop, &["add", "config.ts"]);
	git_in(&shop, &["commit", "-q", "-m", "key"]);
	git_in(&shop, &["rm", "-q", "config.ts"]);
	git_in(&shop, &["commit", "-q", "-m", "no key"]);
	app.does(json!([
		[say("Do I?"), proposes("tienda")],
		[proposes("tienda"), say("There is a key")],
	]));
	app.ask("Súbelo");
	app.answers_upload("Sí", false);
	let secret = UploadTrouble::Secret {
		file: "config.ts".into(),
	};
	assert_eq!(app.fails(), secret);
	app.until("its answer", |app| app.said() == "There is a key");
	assert!(app.answers().last().unwrap().contains("config.ts"));
	assert_eq!(app.made().len(), 0);
	assert_eq!(said(&shop, &["remote"]), "");
}

#[test]
fn what_is_in_the_way_is_said_there_and_trying_again_goes_on() {
	let mut app = App::new();
	let shop = shop_to_send(&app);
	let place = app.folder.path().to_owned();
	let again = || BotCommand::UploadAgain {
		bot: HELPER,
		answer: "Otra vez".into(),
	};
	app.does(json!([[say("Do I?"), proposes("tienda")]]));
	app.ask("Súbelo");
	fs::write(place.join("out"), "").unwrap();
	app.answers_upload("Sí", false);
	assert_eq!(
		app.fails(),
		UploadTrouble::Forge(crate::forge::Error::SignedOut)
	);

	// What is made and gets nothing is the one that is tried again.
	fs::remove_file(place.join("out")).unwrap();
	fs::write(place.join("broken"), "").unwrap();
	app.bot(again());
	app.until("that it was made", |app| app.made().len() == 1);
	assert!(matches!(app.fails(), UploadTrouble::Forge(_)));
	assert_eq!(said(&shop, &["remote"]), "");
	git_in(&place, &["init", "-q", "--bare", "ada/tienda"]);
	app.bot(again());
	app.until("the end", |app| {
		app.upload().unwrap().stage == UploadStage::Done
	});
	assert_eq!(app.made().len(), 1);
	assert_eq!(said(&shop, &["remote"]), "origin");
	app.rests();

	// What went well is not done again.
	app.bot(again());
	thread::sleep(Duration::from_millis(150));
	assert_eq!(app.made().len(), 1);
}

#[test]
fn a_name_that_is_taken_and_one_that_is_not_private_get_nothing() {
	let mut app = App::new();
	let shop = shop_to_send(&app);
	let place = app.folder.path().to_owned();
	let taken = r#"{"full_name":"ada/tienda","default_branch":"main","private":false}"#;
	app.does(json!([
		[say("Do I?"), proposes("tienda")],
		[proposes("tienda"), say("And as shop?"), proposes("shop")],
	]));
	app.ask("Súbelo");
	fs::create_dir_all(place.join("ada")).unwrap();
	fs::write(place.join("ada/tienda.json"), taken).unwrap();
	app.answers_upload("Sí", false);
	assert_eq!(app.fails(), UploadTrouble::Taken);
	// With another name it is asked again.
	app.until("the question", |app| {
		matches!(
			app.pieces().last().map(|it| &**it),
			Some(Piece::Question(_))
		)
	});
	assert_eq!(app.made().len(), 0);

	fs::write(place.join("open"), "").unwrap();
	app.answers_upload("Sí", false);
	app.until("that it was made", |app| app.made().len() == 1);
	assert_eq!(app.fails(), UploadTrouble::NotAsSaid);
	assert_eq!(said(&place.join("ada/shop"), &["for-each-ref"]), "");
	assert_eq!(said(&shop, &["remote"]), "");
}

#[test]
fn closing_astreo_in_the_middle_is_said_and_it_can_go_on() {
	let mut app = App::new();
	shop_to_send(&app);
	let place = app.folder.path().to_owned();
	app.does(json!([[say("Do I?"), proposes("tienda")]]));
	app.ask("Súbelo");
	fs::write(place.join("slow"), "").unwrap();
	app.answers_upload("Sí", false);
	app.until("that it is under way", |app| app.upload().is_some());
	app.until("that it asks who it is", |_| place.join("waits").exists());
	let mut app = app.reopen();
	app.reaches();
	app.until("the conversation", |app| app.upload().is_some());
	assert_eq!(app.fails(), UploadTrouble::Cut);
	assert_eq!(app.made().len(), 0);
	fs::remove_file(place.join("slow")).unwrap();
	app.bot(BotCommand::UploadAgain {
		bot: HELPER,
		answer: "Otra vez".into(),
	});
	app.until("the end", |app| {
		app.upload().unwrap().stage == UploadStage::Done
	});
	assert_eq!(app.made().len(), 1);
}

/// Neither `gh` nor git leave this computer from here, whatever a test forgets.
#[test]
fn nothing_here_goes_out() {
	let app = App::new();
	let shop = app.folder.path().join("shop");
	let asked = Git::going_out(&shop).run(["ls-remote", "https://example.invalid/a/b.git"]);
	let why = format!("{:?}", asked.unwrap_err());
	assert!(why.contains("not allowed"), "{why}");
	let person = app.state(|state| state.pulls.github.person());
	assert_eq!(person.unwrap_err(), crate::forge::Error::NotInstalled);
}
