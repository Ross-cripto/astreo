use super::*;
use crate::{BotShape, Face, Look, Manual, Project, Source, Title};

const REVIEWER: SpecialistId = SpecialistId(1);
const OTHER: SpecialistId = SpecialistId(2);

fn fault(what: &str, place: &str) -> Fault {
	Fault {
		what: what.into(),
		place: (!place.is_empty()).then(|| place.into()),
	}
}

fn glance(files: &[(&str, u64)], found: &[(&str, &str)]) -> Glance {
	let files = files
		.iter()
		.map(|(path, version)| ((*path).into(), *version));
	Glance {
		found: found
			.iter()
			.map(|(what, place)| fault(what, place))
			.collect(),
		..Glance::new(files.collect(), Duration::from_secs(7))
	}
}

#[test]
fn a_place_is_one_of_the_files_that_changed() {
	let seen = glance(&[("src/a.rs", 1), ("src/a.rs.txt", 1), ("a b.rs", 1)], &[]);
	let place = |text: &str| {
		let fault = fault("It fails", text);
		let place = seen.place_of(&fault);
		place.map(|(path, line)| (path.to_owned(), line))
	};
	let at = |path: &str, line: Option<u32>| Some((path.to_owned(), line));
	assert_eq!(place("src/a.rs:12"), at("src/a.rs", Some(12)));
	assert_eq!(place("./src/a.rs, line 12 to 20"), at("src/a.rs", Some(12)));
	assert_eq!(place("src/a.rs"), at("src/a.rs", None));
	assert_eq!(place("src/a.rs.txt:3"), at("src/a.rs.txt", Some(3)));
	assert_eq!(place("a b.rs:3"), at("a b.rs", Some(3)));
	assert_eq!(place("src/a.rs2:3"), None);
	assert_eq!(place("other/src/a.rs:3"), None);
	assert_eq!(place(""), None);
}

#[test]
fn only_what_was_seen_and_not_said_gets_away() {
	let silent = || {
		Some(glance(
			&[("a.rs", 5), ("b.rs", 6)],
			&[("It fails", "b.rs:1")],
		))
	};
	assert_eq!(missed(&[(REVIEWER, silent())], "a.rs", 5), [REVIEWER]);
	// It is another version, or it was not there.
	assert!(missed(&[(REVIEWER, silent())], "a.rs", 7).is_empty());
	assert!(missed(&[(REVIEWER, silent())], "c.rs", 5).is_empty());
	// A file that could not be read has no version.
	let unread = Some(glance(&[("a.rs", 0)], &[]));
	assert!(missed(&[(REVIEWER, unread)], "a.rs", 0).is_empty());

	// It said something of the file, now or another time, or it is not known where.
	assert!(missed(&[(REVIEWER, silent())], "b.rs", 6).is_empty());
	for place in ["a.rs:80", "somewhere", ""] {
		let spoke = Some(glance(&[("a.rs", 4)], &[("It fails", place)]));
		let looks = [(REVIEWER, silent()), (REVIEWER, spoke)];
		assert!(missed(&looks, "a.rs", 5).is_empty(), "{place}");
	}
	// Once it said something that was not kept.
	assert!(missed(&[(REVIEWER, silent()), (REVIEWER, None)], "a.rs", 5).is_empty());
	// What the others say is of them.
	let looks = [(OTHER, None), (REVIEWER, silent())];
	assert_eq!(missed(&looks, "a.rs", 5), [REVIEWER]);
}

#[test]
fn what_failed_as_a_whole_gets_away_from_who_saw_it_all_and_said_nothing() {
	let files = [("a.rs".to_owned(), 5), ("b.rs".to_owned(), 6)];
	let all = [("a.rs", 5), ("b.rs", 6)];
	let looks = |glance| [(REVIEWER, Some(glance))];
	assert_eq!(missed_all(&looks(glance(&all, &[])), &files), [REVIEWER]);
	assert!(missed_all(&looks(glance(&all, &[("It fails", "a.rs:1")])), &files).is_empty());
	assert!(missed_all(&looks(glance(&all[..1], &[])), &files).is_empty());
	assert!(missed_all(&looks(glance(&[], &[])), &[]).is_empty());
}

#[test]
fn two_say_the_same_when_it_is_in_the_same_place() {
	let files = [("a.rs", 5), ("b.rs", 6)];
	let rival = glance(
		&files,
		&[
			("An empty one breaks it", "a.rs:10"),
			("It says nothing when it fails", "a.rs:90"),
			("Two at once", ""),
			("The name is cut", "b.rs"),
		],
	);
	let new = glance(
		&files,
		&[
			("With nothing inside it stops", "./a.rs:14"),
			("A big one is lost", "a.rs:60"),
			("Two at once", "b.rs:400"),
			("Names of 41 letters", "b.rs:7"),
			("Somewhere it leaks", ""),
		],
	);
	let rows = rows(&rival, &new);
	let rows: Vec<_> = (rows.iter().map(|row| (&*row.text, row.rival, row.found))).collect();
	assert_eq!(
		rows,
		[
			("A big one is lost", false, true),
			("Somewhere it leaks", false, true),
			("With nothing inside it stops", true, true),
			("Two at once", true, true),
			("Names of 41 letters", true, true),
			("It says nothing when it fails", true, false),
		]
	);
}

fn mine(id: SpecialistId, listing: &str) -> Arc<Specialist> {
	Arc::new(Specialist {
		id,
		title: own(listing),
		face: FACE,
		manual: Manual::default(),
		source: Source::Included,
		listing: Some(listing.into()),
		when: None,
		uses: None,
		doing: None,
	})
}

const FACE: Face = Face {
	shape: BotShape::Ball,
	color: 0,
};

fn own(name: &str) -> Title {
	Title::Own {
		name: name.into(),
		summary: String::new(),
		pitch: None,
	}
}

fn seen(task: i64, hour: u64, glance: Glance) -> Seen {
	Seen {
		task: TaskId(task),
		title: format!("Task {task}"),
		glance,
		at: SystemTime::UNIX_EPOCH + Duration::from_secs(hour * 3600),
	}
}

#[test]
fn only_the_same_work_is_compared() {
	let reviewer = mine(REVIEWER, "reviewer");
	let fails = [("It fails", "a.rs:1")];
	let rivals = [
		seen(3, 6, glance(&[("a.rs", 9)], &[])),
		seen(2, 4, glance(&[("a.rs", 2)], &[])),
		seen(1, 2, glance(&[("a.rs", 1)], &[])),
	];
	let glances = [
		// It is not the version that the other one saw.
		seen(3, 7, glance(&[("a.rs", 8)], &fails)),
		// Neither of them found anything, and nobody asked.
		seen(2, 5, glance(&[("a.rs", 2)], &[])),
		seen(1, 3, glance(&[("a.rs", 1)], &fails)),
	];
	let tasks = |trials: &[Seen]| -> Vec<_> {
		let all = compared(&reviewer, &rivals, &glances, trials);
		all.into_iter()
			.map(|(task, trial)| (task.0, trial.rows.len()))
			.collect()
	};
	assert_eq!(tasks(&[]), [(1, 1)]);
	let asked = [seen(2, 8, glance(&[("a.rs", 2)], &[]))];
	assert_eq!(tasks(&asked), [(2, 0), (1, 1)]);

	let (_, trial) = compared(&reviewer, &rivals, &glances, &[]).remove(0);
	assert_eq!(trial.task, "Task 1");
	assert_eq!(trial.rival, (own("reviewer"), FACE));
	assert_eq!((trial.rival_seconds, trial.seconds), (7, 7));
}

fn escape(agent: SpecialistId, project: i64, what: &str) -> Escape {
	Escape {
		agent,
		task: TaskId(1),
		project: ProjectId(project),
		title: "Print".into(),
		proof: Proof {
			what: what.into(),
			by: Witness::Person,
			commit: None,
		},
		at: SystemTime::UNIX_EPOCH,
	}
}

fn listing(key: &str, instead_of: Option<&str>, added: bool) -> Arc<Listing> {
	let listings = crate::agents::catalog::listings();
	Arc::new(Listing {
		key: key.into(),
		instead_of: instead_of.map(Into::into),
		added,
		..Listing::clone(&listings[0])
	})
}

#[test]
fn one_that_does_the_job_is_recommended_only_with_proof() {
	let project = |id| {
		Arc::new(Project {
			id: ProjectId(id),
			name: format!("project {id}"),
			look: Look::ALL[0],
			path: format!("/{id}").into(),
			origin: Origin::Own,
			missing: false,
			git: true,
			tasks: Vec::new(),
		})
	};
	let world = World {
		projects: vec![project(1), project(2)],
		..World::default()
	};
	let agents = [mine(REVIEWER, "reviewer"), mine(OTHER, "security")];
	let market = [
		listing("reviewer", None, true),
		listing("used", Some("reviewer"), true),
		listing("breaker", Some("reviewer"), false),
		listing("second", Some("reviewer"), false),
		listing("locks", Some("security"), false),
	];
	let recommended = |escapes: &[Escape], declined: &[&str]| {
		let declined: Vec<String> = declined.iter().map(|it| (*it).into()).collect();
		let it = spotlight(escapes, &agents, &market, &declined, &world)?;
		Some((it.listing, it.project, it.missed.len()))
	};
	let found =
		|listing: &str, project: &str, count| Some((listing.to_owned(), project.to_owned(), count));
	assert_eq!(recommended(&[], &[]), None);
	// One is not enough, and those of two projects are not added up.
	let apart = [escape(REVIEWER, 1, "a"), escape(REVIEWER, 2, "b")];
	assert_eq!(recommended(&apart, &[]), None);

	let some = [
		escape(OTHER, 1, "a"),
		escape(OTHER, 1, "b"),
		escape(REVIEWER, 2, "c"),
		escape(REVIEWER, 2, "d"),
		escape(REVIEWER, 2, "e"),
	];
	assert_eq!(recommended(&some, &[]), found("breaker", "project 2", 3));
	// What the person closed does not come back, and the next one can have its turn.
	assert_eq!(
		recommended(&some, &["breaker"]),
		found("second", "project 2", 3)
	);
	assert_eq!(
		recommended(&some, &["breaker", "second"]),
		found("locks", "project 1", 2)
	);
	assert_eq!(recommended(&some, &["breaker", "second", "locks"]), None);
}
