//! Against a `gh` that answers with what GitHub answered once, recorded in `recorded/`.

use std::{fs, sync::mpsc, time::SystemTime};

use super::*;
use crate::project::testing::Folder;

const DRAFT: &str = include_str!("recorded/draft.json");
const MERGED: &str = include_str!("recorded/merged.json");
const REPOSITORY: &str = include_str!("recorded/repository.json");

/// A `gh` that says `output` and `errors` and ends with `code`, and keeps what it was asked.
fn gh(output: &str, errors: &str, code: i32) -> (GitHub, Folder) {
	let folder = Folder::new();
	folder.write("output", output);
	folder.write("errors", errors);
	folder.write(
		"gh",
		format!(
			"here=$(dirname \"$0\")\nprintf '%s\\n' \"$@\" >>\"$here/asked\"\n\
			cat \"$here/output\"\ncat \"$here/errors\" >&2\nexit {code}\n"
		),
	);
	let github = GitHub {
		gh: Some(vec!["sh".into(), folder.path().join("gh").into()]),
		..GitHub::default()
	};
	(github, folder)
}

fn cli() -> Slug {
	Slug {
		owner: "cli".into(),
		name: "cli".into(),
	}
}

fn repository() -> Repository {
	Repository {
		remote: "origin".into(),
		head: cli(),
		base: cli(),
		default_branch: "trunk".into(),
		head_default_branch: "trunk".into(),
		can_push: true,
	}
}

fn read(recorded: &str) -> PullRequest {
	let (github, _folder) = gh(recorded, "", 0);
	github.pull_request(&cli(), 1).unwrap()
}

#[test]
fn a_recorded_draft_is_read_whole() {
	let pr = read(DRAFT);
	assert_eq!(pr.state, State::Draft);
	assert_eq!(pr.merging, Merging::Blocked);
	assert_eq!(pr.decision, Some(Decision::ReviewRequired));
	assert_eq!(pr.checks[0].state, CheckState::Passed);
	assert_eq!(pr.checks[0].group.as_deref(), Some("PR Triaging"));
	assert_eq!(pr.checks[1].state, CheckState::Skipped);
	assert_eq!(pr.reviews[0].verdict, Verdict::Commented);
	assert_eq!(pr.to_answer.len(), 1);
	assert_eq!(pr.to_answer[0].line, Some(143));
	assert!(pr.to_answer[0].bot);
}

#[test]
fn a_recorded_merge_says_when_and_closes_days_later() {
	let pr = read(MERGED);
	let State::Merged { at } = pr.state else {
		panic!("{:?}", pr.state);
	};
	let days = std::time::Duration::from_secs(3 * 24 * 60 * 60);
	assert!(!is_due(
		at,
		3,
		at + days - std::time::Duration::from_secs(1)
	));
	assert!(is_due(at, 3, at + days));
	assert!(at < SystemTime::now());
	// A thread on a line that changed, and two comments of people.
	assert_eq!(pr.to_answer.len(), 3);
	assert_eq!(pr.to_answer[0].line, None);
	assert_eq!(next_wait(Ok(&pr), 0), None);
}

#[test]
fn what_the_person_already_answered_is_not_asked_again() {
	let mine = MERGED.replace("\"login\": \"person-2\"", "\"login\": \"me\"");
	assert_eq!(read(&mine).to_answer.len(), 1);
}

#[test]
fn each_refusal_has_its_name() {
	let cases = [
		(
			"To get started with GitHub CLI, please run:  gh auth login",
			4,
			Error::SignedOut,
		),
		("gh: Bad credentials (HTTP 401)", 1, Error::SignedOut),
		("gh: Not Found (HTTP 404)", 1, Error::NoPermission),
		(
			"gh: API rate limit exceeded for user. (HTTP 403)",
			1,
			Error::RateLimited,
		),
		(
			"error connecting to api.github.com\ncheck your internet connection",
			1,
			Error::Offline,
		),
		(
			"Get \"https://api.github.com/user\": dial tcp: lookup api.github.com: no such host",
			1,
			Error::Offline,
		),
	];
	for (said, code, expected) in cases {
		let (github, _folder) = gh("", said, code);
		assert_eq!(github.account(), Err(expected), "{said}");
	}
	let missing = GitHub {
		gh: None,
		..GitHub::default()
	};
	assert_eq!(missing.account(), Err(Error::NotInstalled));
}

#[test]
fn opening_says_why_it_could_not() {
	let (github, _folder) = gh(
		r#"{"message":"Validation Failed","errors":[{"message":"No commits between trunk and x"}]}"#,
		"gh: Validation Failed (HTTP 422)",
		1,
	);
	let new = NewPullRequest {
		branch: "x".into(),
		title: "t".into(),
		body: "@/etc/hosts".into(),
		draft: false,
		base: None,
	};
	assert_eq!(github.open(&repository(), &new), Err(Error::NothingToOpen));
}

#[test]
fn a_pull_request_of_a_fork_with_the_same_branch_is_not_ours() {
	let answer = r#"{"data":{"repository":{"pullRequests":{"nodes":[
		{"number":9,"url":"u9","state":"OPEN","headRepositoryOwner":{"login":"other"}},
		{"number":8,"url":"u8","state":"CLOSED","headRepositoryOwner":{"login":"cli"}},
		{"number":7,"url":"u7","state":"OPEN","headRepositoryOwner":{"login":"CLI"}}]}}}}"#;
	let (github, folder) = gh(answer, "", 0);
	let found = github.find(&repository(), "@file").unwrap().unwrap();
	assert_eq!(found.number, 7);
	let asked = fs::read_to_string(folder.path().join("asked")).unwrap();
	assert!(asked.contains("-f\nbranch=@file\n"), "{asked}");
}

/// A repository with a branch `task`, whose remote is the recorded one.
fn project() -> Folder {
	let project = Folder::repository();
	project.write("a", "x");
	project.commit("one");
	project.git(&["branch", "task"]);
	project.git(&["branch", "stable"]);
	project.git(&["remote", "add", "origin", "https://github.com/cli/cli.git"]);
	project
}

#[test]
fn the_repository_of_a_project_comes_from_its_remote() {
	let project = project();
	let (github, _folder) = gh(REPOSITORY, "", 0);
	let found = github.repository(project.path(), Some("task")).unwrap();
	assert_eq!(
		found,
		Repository {
			can_push: false,
			..repository()
		}
	);
	project.git(&["remote", "set-url", "origin", "https://gitlab.com/a/b.git"]);
	assert_eq!(
		github.repository(project.path(), None),
		Err(Error::NotGitHub {
			host: "gitlab.com".into()
		})
	);
	project.git(&["remote", "remove", "origin"]);
	assert_eq!(
		github.repository(project.path(), None),
		Err(Error::NoRemote)
	);
}

#[test]
fn only_the_branch_of_a_task_is_ever_pushed() {
	let project = project();
	// GitHub says every branch is protected, so nothing leaves this computer.
	let (github, _folder) = gh(r#"{"protected":true}"#, "", 0);
	let push = |branch| github.push(project.path(), &repository(), branch, &["stable"]);
	for branch in ["main", "Master", "trunk", "stable", "task"] {
		assert_eq!(
			push(branch),
			Err(Error::Protected {
				branch: branch.into()
			})
		);
	}
	for branch in [
		"+task",
		"task:main",
		"--force",
		"refs/heads/main",
		"HEAD",
		"gone",
	] {
		assert_eq!(push(branch), Err(Error::NotABranch), "{branch}");
	}
}

#[test]
fn following_tells_what_is_new_and_stops_when_it_is_merged() {
	let mut looks = [
		Err(Error::Offline),
		Ok(read(DRAFT)),
		Ok(read(DRAFT)),
		Ok(read(MERGED)),
	]
	.into_iter();
	let (poke, poked) = mpsc::channel();
	for _ in 0..3 {
		poke.send(()).unwrap();
	}
	let mut told = Vec::new();
	follow(
		|| looks.next().expect("it stops at the merge"),
		&poked,
		|news| {
			told.push(news.map(|pr| pr.state));
			true
		},
	);
	assert_eq!(told.len(), 3);
	assert_eq!(told[0], Err(Error::Offline));
	assert_eq!(told[1], Ok(State::Draft));
}

#[test]
fn looks_get_further_apart_when_nothing_moves() {
	let mut pr = read(DRAFT);
	let quiet = |still| next_wait(Ok(&pr), still).unwrap().as_secs();
	assert_eq!([quiet(0), quiet(1), quiet(20)], [60, 120, 900]);
	pr.checks[0].state = CheckState::Running;
	assert_eq!(next_wait(Ok(&pr), 0).unwrap().as_secs(), 20);
	assert_eq!(next_wait(Err(&Error::SignedOut), 0), None);
}
