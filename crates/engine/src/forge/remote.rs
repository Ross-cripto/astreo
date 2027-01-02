//! Which repository of GitHub a remote of git is.

use super::Slug;

/// The host and the path of a remote's address. A folder of this computer has no host.
pub(super) fn split_url(url: &str) -> (String, String, bool) {
	let url = url.trim();
	let (ssh, rest) = match url.split_once("://") {
		Some((scheme, rest)) => (scheme.contains("ssh"), rest),
		None => match url.split_once(':') {
			// `git@host:path`; a colon after a slash is part of a folder's name.
			Some((host, path)) if !host.contains('/') && host.len() > 1 => {
				return (without_user(host), path.to_owned(), true);
			}
			_ => return (String::new(), url.to_owned(), false),
		},
	};
	let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
	let host = without_user(authority);
	let host = host.split(':').next().unwrap_or_default().to_owned();
	(host, path.to_owned(), ssh)
}

fn without_user(authority: &str) -> String {
	let host = authority.rsplit('@').next().unwrap_or(authority);
	host.to_ascii_lowercase()
}

pub(super) fn is_github(host: &str) -> bool {
	matches!(host, "github.com" | "www.github.com" | "ssh.github.com")
}

/// The owner and name in the path of an address, if they can be part of one of the API's.
pub(crate) fn slug(path: &str) -> Option<Slug> {
	let path = path.trim_matches('/');
	let path = path.strip_suffix(".git").unwrap_or(path);
	let (owner, name) = path.split_once('/')?;
	let fine = |part: &str| {
		!part.is_empty()
			&& part != "."
			&& part != ".."
			&& !part.starts_with('-')
			&& part
				.chars()
				.all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
	};
	(fine(owner) && fine(name)).then(|| Slug {
		owner: owner.to_owned(),
		name: name.to_owned(),
	})
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn every_way_of_writing_a_github_address_is_understood() {
		for url in [
			"https://github.com/cli/cli.git",
			"https://someone@github.com/cli/cli/",
			"git@github.com:cli/cli.git",
			"ssh://git@github.com/cli/cli",
			"ssh://git@ssh.github.com:443/cli/cli.git",
		] {
			let (host, path, _) = split_url(url);
			assert!(is_github(&host), "{url}");
			assert_eq!(slug(&path).unwrap().to_string(), "cli/cli", "{url}");
		}
	}

	#[test]
	fn other_places_are_not_github() {
		assert_eq!(split_url("git@gitlab.com:a/b").0, "gitlab.com");
		assert_eq!(
			split_url("https://github.com.evil.test/a/b").0,
			"github.com.evil.test"
		);
		assert_eq!(split_url("/srv/repo.git").0, "");
		assert_eq!(split_url("../repo").0, "");
		assert_eq!(slug("a/b/c"), None);
		assert_eq!(slug("a/.."), None);
		assert_eq!(slug("a/{branch}"), None);
		assert_eq!(slug("--exec/b"), None);
	}
}
