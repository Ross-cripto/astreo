//! The projects of others on GitHub: which there are, how alive they are, what they have open, and the
//! copy of one in the account of the person. All but the copy only reads what anybody can read.
//!
//! What comes from there was written by strangers. Here it only gets its shape: names are checked, and
//! texts go without what can't be seen.

use std::time::SystemTime;

use base64::{Engine as _, prelude::BASE64_STANDARD};
use serde_json::{Value, json};

use super::{
	Error, GitHub, Slug,
	github::{HOST, Refusal, encoded, full_name, text, time, unexpected},
};
use crate::others::words;

/// What a person reads in a line.
const NAME: usize = 200;
/// What is read of a text, which can be as long as its author wants.
const TEXT: usize = 20_000;

/// A project of others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
	pub slug: Slug,
	pub about: String,
	pub stars: u64,
	pub language: Option<String>,
	pub pushed_at: Option<SystemTime>,
	/// Anybody can see it. What is not is not a project of others to send things to.
	pub public: bool,
	/// Its people left it as it is, or GitHub closed it.
	pub archived: bool,
	/// Anybody can open a pull request in it.
	pub takes_pulls: bool,
	pub has_issues: bool,
	pub license: Option<String>,
	pub default_branch: String,
	/// How much there is to bring, in bytes.
	pub size: u64,
	/// What it is a copy of.
	pub parent: Option<Slug>,
	/// The person can write in it, so it is not of others.
	pub can_push: bool,
}

/// A pull request that was closed lately.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ended {
	pub merged: Option<SystemTime>,
	/// By a person who is not of the project.
	pub from_outside: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
	pub number: u64,
	pub title: String,
	pub body: String,
	pub url: String,
	pub labels: Vec<String>,
	pub comments: u64,
	pub updated_at: Option<SystemTime>,
	pub open: bool,
	pub locked: bool,
	pub assigned: bool,
	/// GitHub gives pull requests the numbers of issues.
	pub is_pull: bool,
}

/// Something that happened to an issue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
	/// A pull request speaks of it.
	Pull { open: bool, merged: bool },
	Comment {
		at: Option<SystemTime>,
		body: String,
	},
}

/// The account with which things are sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
	pub login: String,
	pub name: Option<String>,
	/// The address that they let everybody see.
	pub email: Option<String>,
	/// The one that GitHub gives to who shows none.
	pub noreply: String,
}

impl GitHub {
	/// The public projects that go with some words.
	pub fn search(&self, words: &str) -> Result<Vec<Listing>, Error> {
		let words = words::line(words, NAME);
		let query = encoded(&format!("{words} is:public archived:false"));
		let found = self.get(&format!("search/repositories?q={query}&per_page=8"))?;
		let found = found["items"].as_array().ok_or_else(unexpected)?;
		// One that is odd is not a reason to show none.
		Ok(found.iter().filter_map(|it| listing(it).ok()).collect())
	}

	pub fn listing(&self, slug: &Slug) -> Result<Listing, Error> {
		listing(&self.get(&format!("repos/{slug}"))?)
	}

	/// The last pull requests that ended.
	pub fn ended(&self, slug: &Slug) -> Result<Vec<Ended>, Error> {
		let found = self.get(&format!(
			"repos/{slug}/pulls?state=closed&sort=updated&direction=desc&per_page=50"
		))?;
		let ended = |pull: &Value| Ended {
			merged: time(&pull["merged_at"]),
			from_outside: pull["user"]["type"] != "Bot"
				&& !matches!(
					pull["author_association"].as_str(),
					Some("OWNER" | "MEMBER" | "COLLABORATOR")
				),
		};
		Ok(all(&found)?.iter().map(ended).collect())
	}

	/// The open issues that nobody has, the last ones that moved.
	pub fn free_issues(&self, slug: &Slug) -> Result<Vec<Issue>, Error> {
		let found = self.get(&format!(
			"repos/{slug}/issues?state=open&assignee=none&sort=updated&per_page=60"
		))?;
		Ok(all(&found)?.iter().filter_map(issue).collect())
	}

	pub fn issue(&self, slug: &Slug, number: u64) -> Result<Issue, Error> {
		issue(&self.get(&format!("repos/{slug}/issues/{number}"))?).ok_or_else(unexpected)
	}

	/// What happened to an issue, the first hundred things.
	pub fn events(&self, slug: &Slug, number: u64) -> Result<Vec<Event>, Error> {
		let found = self.get(&format!(
			"repos/{slug}/issues/{number}/timeline?per_page=100"
		))?;
		let event = |it: &Value| match it["event"].as_str()? {
			"commented" => Some(Event::Comment {
				at: time(&it["created_at"]),
				body: long(&it["body"]),
			}),
			"cross-referenced" => {
				let source = &it["source"]["issue"];
				source.get("pull_request").map(|pull| Event::Pull {
					open: source["state"] == "open",
					merged: !pull["merged_at"].is_null(),
				})
			}
			_ => None,
		};
		Ok(all(&found)?.iter().filter_map(event).collect())
	}

	/// The names of the files of a folder, which is the first one when it is empty.
	pub fn files(&self, slug: &Slug, folder: &str) -> Result<Vec<String>, Error> {
		let found = self.get(&format!("repos/{slug}/contents/{}", encoded(folder)));
		let found = match found {
			// GitHub says the same of what is not there and of what can't be seen.
			Err(Error::NoPermission) => return Ok(Vec::new()),
			found => found?,
		};
		let name =
			|it: &Value| (it["type"] == "file").then(|| it["name"].as_str().map(str::to_owned))?;
		Ok(all(&found)?.iter().filter_map(name).collect())
	}

	/// The text of a file, whose path has parts that [`Self::files`] gave.
	pub fn file(&self, slug: &Slug, path: &str) -> Result<String, Error> {
		let path: Vec<_> = path.split('/').map(encoded).collect();
		let found = self.get(&format!("repos/{slug}/contents/{}", path.join("/")))?;
		let content: String = text(&found, "content")?.split_whitespace().collect();
		let bytes = BASE64_STANDARD.decode(content).map_err(|_| unexpected())?;
		Ok(cut(&String::from_utf8_lossy(&bytes)))
	}

	pub fn person(&self) -> Result<Person, Error> {
		let found = self.get("user")?;
		let login = text(&found, "login")?;
		let id = found["id"].as_u64().ok_or_else(unexpected)?;
		let fine = |letter: char| letter.is_ascii_alphanumeric() || "-_".contains(letter);
		if login.is_empty() || !login.chars().all(fine) {
			return Err(unexpected());
		}
		Ok(Person {
			noreply: format!("{id}+{login}@users.noreply.github.com"),
			name: said(&found["name"]),
			email: said(&found["email"]),
			login,
		})
	}

	/// The copy that an account already has of a project.
	pub fn fork_of(&self, slug: &Slug, login: &str) -> Result<Option<Slug>, Error> {
		let same_name = Slug {
			owner: login.to_owned(),
			name: slug.name.clone(),
		};
		self.as_copy_of(slug, &same_name)
	}

	/// `copy` by the name that it has now, if it still is a copy of a project.
	pub(crate) fn as_copy_of(&self, slug: &Slug, copy: &Slug) -> Result<Option<Slug>, Error> {
		match self.listing(copy) {
			Ok(found) => Ok((found.parent.as_ref())
				.is_some_and(|parent| parent.is(slug))
				.then_some(found.slug)),
			Err(Error::NoPermission) => Ok(None),
			Err(error) => Err(error),
		}
	}

	/// The commit that a branch is at. None when there is no such branch.
	pub(crate) fn head_of(&self, slug: &Slug, branch: &str) -> Result<Option<String>, Error> {
		let endpoint = format!("repos/{slug}/branches/{}", encoded(branch));
		match self.request(&["api", "--hostname", HOST, &endpoint], None) {
			Ok(found) => {
				let commit = text(&found["commit"], "sha")?;
				let is_one = commit.len() >= 40 && commit.bytes().all(|it| it.is_ascii_hexdigit());
				is_one.then_some(Some(commit)).ok_or_else(unexpected)
			}
			Err(Refusal { status: 404, .. }) => Ok(None),
			Err(refusal) => Err(refusal.error),
		}
	}

	/// Makes a copy of a project in the account of the person, where everybody sees it. If there was one
	/// it is that. Only for who has the person's yes.
	pub(crate) fn fork(&self, slug: &Slug) -> Result<Slug, Error> {
		let made = self.post(
			&format!("repos/{slug}/forks"),
			&json!({ "default_branch_only": true }),
		)?;
		full_name(&made)
	}

	/// Writes in a pull request with the account of the person. Only for who has their yes.
	pub(crate) fn comment(&self, slug: &Slug, number: u64, body: &str) -> Result<String, Error> {
		let made = self.post(
			&format!("repos/{slug}/issues/{number}/comments"),
			&json!({ "body": body }),
		)?;
		text(&made, "html_url")
	}

	fn post(&self, endpoint: &str, input: &Value) -> Result<Value, Error> {
		let arguments = [
			"api",
			"--hostname",
			HOST,
			"-X",
			"POST",
			endpoint,
			"--input",
			"-",
		];
		self.request(&arguments, Some(input.to_string().into_bytes()))
			.map_err(|Refusal { error, .. }| error)
	}
}

impl Slug {
	/// GitHub does not tell capitals apart.
	pub fn is(&self, other: &Self) -> bool {
		self.owner.eq_ignore_ascii_case(&other.owner) && self.name.eq_ignore_ascii_case(&other.name)
	}
}

#[cfg(test)]
impl Listing {
	pub(crate) fn of_test(slug: Slug) -> Self {
		let about = json!({
			"full_name": slug.to_string(), "default_branch": "main", "private": false, "size": 1,
		});
		listing(&about).unwrap()
	}
}

fn all(value: &Value) -> Result<&Vec<Value>, Error> {
	value.as_array().ok_or_else(unexpected)
}

fn said(value: &Value) -> Option<String> {
	let text = words::line(value.as_str()?, NAME);
	(!text.is_empty()).then_some(text)
}

fn long(value: &Value) -> String {
	cut(value.as_str().unwrap_or_default())
}

fn cut(text: &str) -> String {
	let end = text
		.char_indices()
		.nth(TEXT)
		.map_or(text.len(), |(at, _)| at);
	words::clean(&text[..end])
}

pub(super) fn listing(found: &Value) -> Result<Listing, Error> {
	let is = |key: &str| found[key].as_bool();
	let parent = found.get("parent").filter(|parent| !parent.is_null());
	Ok(Listing {
		slug: full_name(found)?,
		about: said(&found["description"]).unwrap_or_default(),
		stars: found["stargazers_count"].as_u64().unwrap_or_default(),
		language: said(&found["language"]),
		pushed_at: time(&found["pushed_at"]),
		public: is("private") == Some(false),
		archived: is("archived") == Some(true) || is("disabled") == Some(true),
		takes_pulls: is("has_pull_requests") != Some(false)
			&& found["pull_request_creation_policy"] != "collaborators_only",
		has_issues: is("has_issues") != Some(false),
		license: said(&found["license"]["spdx_id"]).filter(|id| id != "NOASSERTION"),
		default_branch: text(found, "default_branch")?,
		size: found["size"].as_u64().unwrap_or_default() * 1024,
		parent: parent.map(full_name).transpose()?,
		can_push: found["permissions"]["push"] == true,
	})
}

fn issue(found: &Value) -> Option<Issue> {
	let labels = found["labels"].as_array().into_iter().flatten();
	let url = found["html_url"].as_str()?;
	Some(Issue {
		number: found["number"].as_u64()?,
		title: said(&found["title"]).unwrap_or_default(),
		body: long(&found["body"]),
		url: url.starts_with("https://").then(|| url.to_owned())?,
		labels: labels.filter_map(|label| said(&label["name"])).collect(),
		comments: found["comments"].as_u64().unwrap_or_default(),
		updated_at: time(&found["updated_at"]),
		open: found["state"] == "open",
		locked: found["locked"] == true,
		assigned: !found["assignee"].is_null(),
		is_pull: found.get("pull_request").is_some(),
	})
}
