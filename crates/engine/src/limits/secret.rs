//! Finds keys and passwords in a text by their shape, with few false alarms: what only looks like a
//! secret by the name it is given (`password = …`) is left alone.

use super::{SecretKind, Service};

/// How the keys of a service start, and how many letters come after that at least.
const SHAPES: &[(&str, usize, Service)] = &[
	("sk-ant-", 32, Service::Anthropic),
	("sk-proj-", 32, Service::OpenAi),
	("sk-svcacct-", 32, Service::OpenAi),
	("AKIA", 16, Service::Aws),
	("ASIA", 16, Service::Aws),
	("ghp_", 30, Service::GitHub),
	("gho_", 30, Service::GitHub),
	("ghu_", 30, Service::GitHub),
	("ghs_", 30, Service::GitHub),
	("ghr_", 30, Service::GitHub),
	("github_pat_", 40, Service::GitHub),
	("glpat-", 20, Service::GitLab),
	("AIza", 35, Service::Google),
	("hf_", 30, Service::HuggingFace),
	("npm_", 36, Service::Npm),
	("pypi-", 60, Service::PyPi),
	("SG.", 40, Service::SendGrid),
	("xoxa-", 20, Service::Slack),
	("xoxb-", 20, Service::Slack),
	("xoxp-", 20, Service::Slack),
	("xapp-", 20, Service::Slack),
	("sk_live_", 20, Service::Stripe),
	("rk_live_", 20, Service::Stripe),
	("whsec_", 24, Service::Stripe),
];

/// Passwords that people write in examples and in databases that only run in their computer.
const EXAMPLES: &[&str] = &[
	"", "pass", "password", "passwd", "pwd", "secret", "postgres", "root", "admin", "user", "test",
	"example", "changeme", "xxx", "***",
];

pub(crate) fn find(text: &str) -> Vec<SecretKind> {
	let mut found = Vec::new();
	let mut add = |kind| {
		if !found.contains(&kind) {
			found.push(kind);
		}
	};
	if text.lines().any(is_private_key) {
		add(SecretKind::PrivateKey);
	}
	for (start, least, service) in SHAPES {
		for (at, _) in text.match_indices(start) {
			let alone = !text[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_');
			let rest = &text[at + start.len()..];
			let long = rest
				.find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')))
				.unwrap_or(rest.len());
			if alone && long >= *least && varied(&rest[..long]) {
				add(SecretKind::Token(*service));
			}
		}
	}
	if text.split_whitespace().any(is_telegram) {
		add(SecretKind::Token(Service::Telegram));
	}
	if text
		.match_indices("://")
		.any(|(at, _)| has_password(&text[at + 3..]))
	{
		add(SecretKind::Address);
	}
	found
}

fn is_private_key(line: &str) -> bool {
	line.split_once("-----BEGIN ")
		.and_then(|(_, rest)| rest.split_once("-----"))
		.is_some_and(|(name, _)| name.contains("PRIVATE KEY"))
}

/// `ghp_xxxxxxxx…` and `AKIA…EXAMPLE` are how people write that a key goes there.
fn varied(text: &str) -> bool {
	if text.contains("EXAMPLE") {
		return false;
	}
	let mut letters: Vec<char> = text.chars().collect();
	letters.sort_unstable();
	letters.dedup();
	letters.len() >= 8
}

fn is_telegram(word: &str) -> bool {
	let word = word.trim_matches(|c: char| !c.is_alphanumeric());
	word.split_once(':').is_some_and(|(bot, key)| {
		(8..=10).contains(&bot.len())
			&& bot.bytes().all(|c| c.is_ascii_digit())
			&& key.len() == 35
			&& key.starts_with("AA")
	})
}

fn has_password(address: &str) -> bool {
	let end = address
		.find(|c: char| c.is_whitespace() || matches!(c, '/' | '"' | '\'' | '`' | '<' | '>'))
		.unwrap_or(address.len());
	let Some((who, host)) = address[..end].rsplit_once('@') else {
		return false;
	};
	let Some((_, password)) = who.split_once(':') else {
		return false;
	};
	let invented = EXAMPLES.contains(&password.to_lowercase().as_str())
		|| password.starts_with(['$', '{', '<', '%', '['])
		|| password.chars().all(|c| c == 'x' || c == '*');
	!invented && !super::host::is_here(host)
}
