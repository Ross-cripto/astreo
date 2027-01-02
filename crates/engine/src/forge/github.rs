use std::{
	env,
	ffi::OsString,
	io,
	path::{Path, PathBuf},
	process::Command,
	time::{Duration, SystemTime},
};

use chrono::DateTime;
use serde_json::{Value, json};

use super::{
	Check, CheckState, Comment, Decision, Error, Found, Merging, NewPullRequest, PullRequest,
	Repository, Review, Slug, State, Verdict, remote,
};
use crate::computer::run;

const TIMEOUT: Duration = Duration::from_secs(30);

pub(super) const HOST: &str = "github.com";

const FIND: &str = "query($owner:String!,$name:String!,$branch:String!){\
repository(owner:$owner,name:$name){pullRequests(headRefName:$branch,first:30,\
orderBy:{field:CREATED_AT,direction:DESC}){nodes{number url state headRepositoryOwner{login}}}}}";

const STATUS: &str = "query($owner:String!,$name:String!,$number:Int!){viewer{login} \
repository(owner:$owner,name:$name){pullRequest(number:$number){\
number url title state isDraft mergedAt baseRefName headRefOid mergeCommit{oid} mergeable mergeStateStatus \
reviewDecision \
commits(last:1){nodes{commit{statusCheckRollup{contexts(first:100){pageInfo{hasNextPage} nodes{\
__typename ... on CheckRun{name status conclusion detailsUrl checkSuite{workflowRun{workflow{name}}}} \
... on StatusContext{context state targetUrl}}}}}}} \
latestReviews(first:50){nodes{author{login __typename} state body submittedAt url}} \
reviewThreads(last:100){nodes{isResolved path line \
comments(last:1){nodes{author{login __typename} body createdAt url}}}} \
comments(last:50){nodes{author{login __typename} body createdAt url isMinimized}}}}}";

/// The person's GitHub, through their own `gh`.
#[derive(Clone, Debug)]
pub struct GitHub {
	/// The program and what goes before its arguments. None when there is no `gh`.
	pub(super) gh: Option<Vec<OsString>>,
	/// Where its repositories are.
	pub(super) web: String,
}

impl Default for GitHub {
	fn default() -> Self {
		// A test never gets the one of who runs it, which has their account.
		let gh = find_program("gh").filter(|_| !cfg!(test));
		Self {
			gh: gh.map(|path| vec![path.into_os_string()]),
			web: format!("https://{HOST}"),
		}
	}
}

#[cfg(test)]
impl GitHub {
	/// With a script in the place of `gh`, and the repositories in its folder.
	pub(crate) fn fake(script: &Path) -> Self {
		Self {
			gh: Some(vec!["sh".into(), script.into()]),
			web: format!("file://{}", script.parent().unwrap().display()),
		}
	}
}

/// A window opened from the desktop does not get the `PATH` of a terminal, so the places where
/// programs are usually installed are looked in too.
fn find_program(name: &str) -> Option<PathBuf> {
	let path = env::var_os("PATH").unwrap_or_default();
	let home = env::var_os("HOME").map(PathBuf::from);
	let usual = [
		"/opt/homebrew/bin",
		"/usr/local/bin",
		"/home/linuxbrew/.linuxbrew/bin",
		"/usr/bin",
		"/snap/bin",
	];
	env::split_paths(&path)
		.chain(usual.map(PathBuf::from))
		.chain(home.map(|home| home.join(".local/bin")))
		.filter(|folder| folder.is_absolute())
		.map(|folder| folder.join(name))
		.find(|program| program.is_file())
}

impl GitHub {
	#[cfg(test)]
	pub(crate) fn running(program: &[&Path]) -> Self {
		Self {
			gh: Some(program.iter().map(|part| part.into()).collect()),
			..Self::default()
		}
	}

	/// There is a `gh` to ask. One that is installed later needs another look for it.
	pub(crate) fn is_there(&self) -> bool {
		self.gh.is_some()
	}

	/// The account that is signed in, or why there is none to use.
	pub fn account(&self) -> Result<String, Error> {
		text(&self.get("user")?, "login")
	}

	/// The repository the remote of `folder` that `branch` goes to is.
	pub fn repository(&self, folder: &Path, branch: Option<&str>) -> Result<Repository, Error> {
		let (name, slug) = super::push::remote_of(folder, branch)?;
		let found = self.get(&format!("repos/{slug}"))?;
		// A repository that was renamed answers with its new name.
		let head = full_name(&found)?;
		let head_default_branch = text(&found, "default_branch")?;
		let (base, default_branch) = match found.get("parent").filter(|parent| !parent.is_null()) {
			Some(parent) => (full_name(parent)?, text(parent, "default_branch")?),
			None => (head.clone(), head_default_branch.clone()),
		};
		Ok(Repository {
			remote: name,
			head,
			base,
			default_branch,
			head_default_branch,
			can_push: found["permissions"]["push"].as_bool().unwrap_or(false),
		})
	}

	/// Whether GitHub has a rule that protects `branch`. A branch that is not there has none.
	pub(super) fn is_protected(&self, repository: &Slug, branch: &str) -> Result<bool, Error> {
		let endpoint = format!("repos/{repository}/branches/{}", encoded(branch));
		match self.request(&["api", "--hostname", HOST, &endpoint], None) {
			Ok(found) => Ok(found["protected"].as_bool() != Some(false)),
			Err(Refusal { status: 404, .. }) => Ok(false),
			Err(refusal) => Err(refusal.error),
		}
	}

	/// The pull request of a branch: the open one, or else the last there was.
	pub fn find(&self, repository: &Repository, branch: &str) -> Result<Option<Found>, Error> {
		let data = self.query(FIND, &repository.base, &["-f", &format!("branch={branch}")])?;
		let mut found = data["repository"]["pullRequests"]["nodes"]
			.as_array()
			.ok_or_else(unexpected)?
			.iter()
			// Forks can have branches of the same name.
			.filter(|node| {
				node["headRepositoryOwner"]["login"]
					.as_str()
					.is_some_and(|owner| owner.eq_ignore_ascii_case(&repository.head.owner))
			})
			.map(|node| {
				Ok(Found {
					number: node["number"].as_u64().ok_or_else(unexpected)?,
					url: text(node, "url")?,
					open: node["state"] == "OPEN",
				})
			})
			.collect::<Result<Vec<_>, Error>>()?;
		let open = found.iter().position(|found| found.open).unwrap_or(0);
		Ok((!found.is_empty()).then(|| found.swap_remove(open)))
	}

	/// Opens the pull request of a branch that is already pushed. If it has one open, that is it.
	pub fn open(&self, repository: &Repository, new: &NewPullRequest) -> Result<Found, Error> {
		let head = format!("{}:{}", repository.head.owner, new.branch);
		let input = json!({
			"title": new.title,
			"body": new.body,
			"draft": new.draft,
			"head": head,
			"base": new.base.as_ref().unwrap_or(&repository.default_branch),
		});
		let endpoint = format!("repos/{}/pulls", repository.base);
		let args = [
			"api",
			"--hostname",
			HOST,
			"-X",
			"POST",
			&endpoint,
			"--input",
			"-",
		];
		match self.request(&args, Some(input.to_string().into_bytes())) {
			Ok(created) => Ok(Found {
				number: created["number"].as_u64().ok_or_else(unexpected)?,
				url: text(&created, "html_url")?,
				open: true,
			}),
			Err(Refusal {
				status: 422,
				body,
				error,
			}) => {
				let said = body.to_string();
				if said.contains("A pull request already exists") {
					self.find(repository, &new.branch)?.ok_or(error)
				} else if said.contains("No commits between") {
					Err(Error::NothingToOpen)
				} else if said.contains(r#""field":"head""#) {
					Err(Error::NotPushed)
				} else {
					Err(Error::Failed(said))
				}
			}
			Err(refusal) => Err(refusal.error),
		}
	}

	/// How the pull request `number` of `repository` is doing.
	pub fn pull_request(&self, repository: &Slug, number: u64) -> Result<PullRequest, Error> {
		let data = self.query(STATUS, repository, &["-F", &format!("number={number}")])?;
		read_pull_request(&data).ok_or_else(unexpected)
	}

	fn query(&self, query: &str, repository: &Slug, more: &[&str]) -> Result<Value, Error> {
		let query = format!("query={query}");
		let owner = format!("owner={}", repository.owner);
		let name = format!("name={}", repository.name);
		// `-f` gives a text as it is; `-F` would read a file when it starts with `@`.
		let mut args = vec![
			"api",
			"graphql",
			"--hostname",
			HOST,
			"-f",
			&query,
			"-f",
			&owner,
			"-f",
			&name,
		];
		args.extend(more);
		let mut answer = self.request(&args, None).map_err(|refusal| refusal.error)?;
		match answer.get_mut("data") {
			Some(data) => Ok(data.take()),
			None => Err(unexpected()),
		}
	}

	pub(super) fn get(&self, endpoint: &str) -> Result<Value, Error> {
		self.request(&["api", "--hostname", HOST, endpoint], None)
			.map_err(|refusal| refusal.error)
	}

	/// How a shell starts it.
	pub(super) fn in_shell(&self) -> Result<String, Error> {
		let gh = self.gh.as_deref().ok_or(Error::NotInstalled)?;
		let quoted = |part: &OsString| {
			let part = part.to_string_lossy().replace('\'', r"'\''");
			format!("'{part}'")
		};
		Ok(gh.iter().map(quoted).collect::<Vec<_>>().join(" "))
	}

	/// The address that git keeps for a repository, as the person told `gh` that they want it.
	pub(crate) fn address_to_keep(&self, repository: &Slug) -> String {
		let asked = self.command(&["config", "get", "git_protocol", "--host", HOST]);
		let said = asked.map(|mut command| run(&mut command, None, TIMEOUT));
		match said {
			Ok(Ok(output)) if output.stdout.trim_ascii() == b"ssh" => {
				format!("git@{HOST}:{repository}.git")
			}
			_ => format!("https://{HOST}/{repository}.git"),
		}
	}

	/// Every call to `gh` goes through here.
	fn command(&self, args: &[&str]) -> Result<Command, Error> {
		let gh = self.gh.as_deref().and_then(<[OsString]>::split_first);
		let (program, first) = gh.ok_or(Error::NotInstalled)?;
		let mut command = Command::new(program);
		command
			.args(first)
			.args(args)
			.env("GH_PROMPT_DISABLED", "1")
			.env("GH_NO_UPDATE_NOTIFIER", "1")
			.env("GH_PAGER", "cat")
			.env("NO_COLOR", "1")
			.env_remove("GH_REPO")
			.env_remove("GH_DEBUG");
		Ok(command)
	}

	pub(super) fn request(&self, args: &[&str], input: Option<Vec<u8>>) -> Result<Value, Refusal> {
		let bare = |error| Refusal {
			status: 0,
			body: Value::Null,
			error,
		};
		let mut command = self.command(args).map_err(bare)?;
		let output = run(&mut command, input, TIMEOUT).map_err(|error| {
			bare(match error.kind() {
				io::ErrorKind::NotFound => Error::NotInstalled,
				io::ErrorKind::TimedOut => Error::TimedOut,
				_ => Error::Failed(error.to_string()),
			})
		})?;
		let body: Option<Value> = serde_json::from_slice(&output.stdout).ok();
		let said = String::from_utf8_lossy(&output.stderr);
		match (output.status.code(), body) {
			(Some(0), Some(body)) => Ok(body),
			(Some(0), None) => Err(bare(unexpected())),
			(code, body) => {
				let body = body.unwrap_or(Value::Null);
				let status = status_of(&said);
				Err(Refusal {
					status,
					error: classify(code, status, &said, &body),
					body,
				})
			}
		}
	}
}

/// What GitHub or `gh` answered when it did not do it.
pub(super) struct Refusal {
	/// The HTTP status, or 0 if there was none.
	pub status: u16,
	pub body: Value,
	pub error: Error,
}

/// `gh` ends what it says of a refused request with `(HTTP 404)`.
fn status_of(said: &str) -> u16 {
	said.split("(HTTP ")
		.nth(1)
		.and_then(|rest| rest.split(')').next())
		.and_then(|status| status.parse().ok())
		.unwrap_or(0)
}

fn classify(code: Option<i32>, status: u16, said: &str, body: &Value) -> Error {
	let lower = said.to_lowercase();
	let has = |words: &[&str]| words.iter().any(|word| lower.contains(word));
	let of_type = |kind: &str| {
		body["errors"]
			.as_array()
			.is_some_and(|errors| errors.iter().any(|error| error["type"] == kind))
	};
	if has(&["rate limit"]) || status == 429 || of_type("RATE_LIMITED") {
		Error::RateLimited
	// 4 is what `gh` ends with when it needs someone to sign in.
	} else if code == Some(4) || status == 401 || has(&["gh auth login"]) {
		Error::SignedOut
	} else if matches!(status, 403 | 404)
		|| of_type("FORBIDDEN")
		|| of_type("NOT_FOUND")
		|| has(&["could not resolve to a repository"])
	{
		Error::NoPermission
	} else if has(&[
		"error connecting to",
		"dial tcp",
		"no such host",
		"network is unreachable",
		"connection refused",
		"connection reset",
		"tls handshake",
		"i/o timeout",
		"check your internet connection",
	]) || matches!(status, 502..=504)
	{
		Error::Offline
	} else {
		Error::Failed(said.trim().to_owned())
	}
}

pub(super) fn unexpected() -> Error {
	Error::Failed("an answer that was not expected".into())
}

pub(super) fn text(value: &Value, key: &str) -> Result<String, Error> {
	value[key]
		.as_str()
		.map(str::to_owned)
		.ok_or_else(unexpected)
}

pub(super) fn full_name(repository: &Value) -> Result<Slug, Error> {
	remote::slug(&text(repository, "full_name")?).ok_or_else(unexpected)
}

/// For a branch's name inside an address of the API.
pub(super) fn encoded(text: &str) -> String {
	text.bytes()
		.map(|byte| {
			if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
				char::from(byte).to_string()
			} else {
				format!("%{byte:02X}")
			}
		})
		.collect()
}

pub(super) fn time(value: &Value) -> Option<SystemTime> {
	let parsed = DateTime::parse_from_rfc3339(value.as_str()?).ok()?;
	Some(parsed.into())
}

fn nodes(value: &Value) -> &[Value] {
	value["nodes"].as_array().map_or(&[], Vec::as_slice)
}

/// Who wrote something, and whether it is a program.
fn author(value: &Value) -> (String, bool) {
	let author = &value["author"];
	// An account that was deleted has no author.
	let login = author["login"].as_str().unwrap_or("ghost");
	(login.to_owned(), author["__typename"] == "Bot")
}

fn words(value: &Value) -> String {
	value.as_str().unwrap_or_default().to_owned()
}

fn read_pull_request(data: &Value) -> Option<PullRequest> {
	let me = data["viewer"]["login"].as_str()?;
	let pr = &data["repository"]["pullRequest"];
	let state = match pr["state"].as_str()? {
		"MERGED" => State::Merged {
			at: time(&pr["mergedAt"])?,
		},
		"CLOSED" => State::Closed,
		_ if pr["isDraft"] == true => State::Draft,
		_ => State::Open,
	};
	let merging = match (pr["mergeable"].as_str(), pr["mergeStateStatus"].as_str()) {
		(Some("CONFLICTING"), _) | (_, Some("DIRTY")) => Merging::Conflicts,
		(_, Some("BEHIND")) => Merging::Behind,
		(_, Some("BLOCKED")) => Merging::Blocked,
		(Some("MERGEABLE"), _) => Merging::Clean,
		_ => Merging::Unknown,
	};
	let contexts = &pr["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["contexts"];
	let reviews = nodes(&pr["latestReviews"])
		.iter()
		.filter_map(|review| {
			let (author, bot) = author(review);
			Some(Review {
				author,
				bot,
				verdict: match review["state"].as_str()? {
					"APPROVED" => Verdict::Approved,
					"CHANGES_REQUESTED" => Verdict::ChangesRequested,
					"COMMENTED" => Verdict::Commented,
					"DISMISSED" => Verdict::Dismissed,
					// One still being written.
					_ => return None,
				},
				body: words(&review["body"]),
				at: time(&review["submittedAt"]),
				url: words(&review["url"]),
			})
		})
		.collect();
	Some(PullRequest {
		number: pr["number"].as_u64()?,
		url: words(&pr["url"]),
		title: words(&pr["title"]),
		state,
		base: words(&pr["baseRefName"]),
		head: words(&pr["headRefOid"]),
		merge_commit: pr["mergeCommit"]["oid"].as_str().map(str::to_owned),
		merging,
		checks: nodes(contexts).iter().map(check).collect(),
		more_checks: contexts["pageInfo"]["hasNextPage"] == true,
		reviews,
		decision: match pr["reviewDecision"].as_str() {
			Some("APPROVED") => Some(Decision::Approved),
			Some("CHANGES_REQUESTED") => Some(Decision::ChangesRequested),
			Some("REVIEW_REQUIRED") => Some(Decision::ReviewRequired),
			_ => None,
		},
		to_answer: to_answer(pr, me),
	})
}

/// The open threads where someone else had the last word, and what people wrote in the
/// conversation since the person last did.
fn to_answer(pr: &Value, me: &str) -> Vec<Comment> {
	let comment = |value: &Value, path: &Value, line: &Value| {
		let (author, bot) = author(value);
		Comment {
			author,
			bot,
			body: words(&value["body"]),
			path: path.as_str().map(str::to_owned),
			line: line.as_u64().and_then(|line| u32::try_from(line).ok()),
			at: time(&value["createdAt"]),
			url: words(&value["url"]),
		}
	};
	let threads = nodes(&pr["reviewThreads"])
		.iter()
		.filter(|thread| thread["isResolved"] == false)
		.filter_map(|thread| {
			let last = nodes(&thread["comments"]).last()?;
			Some(comment(last, &thread["path"], &thread["line"]))
		})
		.filter(|comment| comment.author != me);
	let conversation = nodes(&pr["comments"]);
	let mine = conversation
		.iter()
		.rposition(|value| value["author"]["login"] == me);
	let since = conversation[mine.map_or(0, |at| at + 1)..]
		.iter()
		.filter(|value| value["isMinimized"] != true)
		.map(|value| comment(value, &Value::Null, &Value::Null))
		// Programs post reports there that ask for nothing.
		.filter(|comment| !comment.bot);
	let mut all: Vec<Comment> = threads.chain(since).collect();
	all.sort_by_key(|comment| comment.at);
	all
}

fn check(node: &Value) -> Check {
	if node["__typename"] == "StatusContext" {
		return Check {
			name: words(&node["context"]),
			group: None,
			state: match node["state"].as_str() {
				Some("SUCCESS") => CheckState::Passed,
				Some("FAILURE" | "ERROR") => CheckState::Failed,
				_ => CheckState::Pending,
			},
			url: node["targetUrl"].as_str().map(str::to_owned),
		};
	}
	let state = match (node["status"].as_str(), node["conclusion"].as_str()) {
		(Some("IN_PROGRESS"), _) => CheckState::Running,
		(Some("COMPLETED"), Some("SUCCESS")) => CheckState::Passed,
		(Some("COMPLETED"), Some("SKIPPED" | "NEUTRAL")) => CheckState::Skipped,
		(Some("COMPLETED"), Some("CANCELLED")) => CheckState::Cancelled,
		(Some("COMPLETED"), _) => CheckState::Failed,
		_ => CheckState::Pending,
	};
	Check {
		name: words(&node["name"]),
		group: node["checkSuite"]["workflowRun"]["workflow"]["name"]
			.as_str()
			.map(str::to_owned),
		state,
		url: node["detailsUrl"].as_str().map(str::to_owned),
	}
}
