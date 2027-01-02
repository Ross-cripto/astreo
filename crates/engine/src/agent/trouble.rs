use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::link::Failure;

/// Why the agent stopped without finishing, or is not there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trouble {
	/// Nobody is signed in, or the sign-in is over.
	SignedOut,
	/// The person used all their plan gives. `resets_at` is in seconds since 1970.
	NoQuota { resets_at: Option<i64> },
	/// It could not reach its company.
	Offline,
	/// Its company is answering too many people. Later it can work.
	Busy,
	/// The conversation does not fit in what the model can keep in mind.
	Full,
	/// The answer was cut because it was too long, or it took too many steps.
	CutShort,
	/// The model refused to go on.
	Refused,
	/// The session it had is not there any more: it goes on without remembering what was said.
	Forgot,
	/// It is asked to use something this agent does not have, such as a model of another plan.
	NotAvailable { said: String },
	/// The program did not start. `said` is its last line, in its own words.
	NotStarted { said: String },
	/// The program ended in the middle.
	Died { said: String },
	/// Something else, in the agent's own words.
	Other { said: String },
}

const SIGNED_OUT: i64 = -32000;
const NO_QUOTA: i64 = -32003;
pub(super) const NOT_FOUND: i64 = -32002;

impl Trouble {
	/// `told` is what it said before it failed, when the failure itself says nothing.
	pub(super) fn from_failure(failure: &Failure, told: Option<&str>) -> Self {
		let said = told.map_or_else(|| said(failure), short);
		match failure.code {
			SIGNED_OUT => return Self::SignedOut,
			NO_QUOTA => {
				return Self::NoQuota {
					resets_at: resets_at(&failure.data),
				};
			}
			_ => {}
		}
		match claude_kind(&failure.data)
			.or_else(|| codex_kind(&failure.data))
			.unwrap_or_default()
		{
			"authentication_failed" | "oauth_org_not_allowed" | "unauthorized" => Self::SignedOut,
			"billing_error"
			| "usageLimitExceeded"
			| "gatewaySpendLimitExceeded"
			| "sessionBudgetExceeded" => Self::NoQuota {
				resets_at: resets_at(&failure.data),
			},
			// Its company answered, with too many requests or with an error of its own.
			_ if matches!(codex_status(&failure.data), Some(429 | 500..)) => Self::Busy,
			// Before the next, because for Claude not to get there is an error of the server.
			_ if sounds_offline(&said) => Self::Offline,
			"rate_limit"
			| "overloaded"
			| "server_error"
			| "serverOverloaded"
			| "rateLimitExceeded"
			| "flexUnavailable"
			| "internalServerError" => Self::Busy,
			"httpConnectionFailed"
			| "responseStreamConnectionFailed"
			| "responseStreamDisconnected"
			| "responseTooManyFailedAttempts" => Self::Offline,
			"contextWindowExceeded" => Self::Full,
			"max_output_tokens" => Self::CutShort,
			"model_not_found" | "modelNotFound" => Self::NotAvailable { said },
			"cyberPolicy" | "bioPolicy" | "misalignmentPolicyViolation" => Self::Refused,
			"transport_lost" | "worker_shutdown" => Self::Died { said },
			_ if said.to_lowercase().contains("prompt is too long") => Self::Full,
			_ => Self::Other { said },
		}
	}
}

/// The reason is in the details when the message only says that it failed.
fn said(failure: &Failure) -> String {
	let details = ["details", "message"]
		.iter()
		.find_map(|key| failure.data[*key].as_str());
	let said = match details {
		Some(details) if failure.message.is_empty() || failure.message == "Internal error" => {
			details
		}
		_ => &failure.message,
	};
	short(said.trim_start_matches("Internal error: "))
}

fn short(said: &str) -> String {
	said.trim().chars().take(500).collect()
}

fn claude_kind(data: &Value) -> Option<&str> {
	data["errorKind"].as_str()
}

/// Codex writes some kinds as a word and others as an object with the word and what goes with it.
fn codex_kind(data: &Value) -> Option<&str> {
	match &data["codexErrorInfo"] {
		Value::String(kind) => Some(kind),
		Value::Object(kind) => kind.keys().next().map(String::as_str),
		_ => None,
	}
}

fn codex_status(data: &Value) -> Option<u64> {
	let kind = data["codexErrorInfo"].as_object()?;
	kind.values().next()?["httpStatusCode"].as_u64()
}

/// Neither agent says with a code that there is no network.
fn sounds_offline(said: &str) -> bool {
	let said = said.to_lowercase();
	[
		"unable to connect",
		"connection error",
		"error sending request",
		"connection refused",
		"connectionrefused",
		"enotfound",
		"econnrefused",
		"econnreset",
		"enetunreach",
		"etimedout",
		"fetch failed",
		"failedtoopensocket",
		"getaddrinfo",
		"internet connection",
	]
	.iter()
	.any(|sign| said.contains(sign))
}

fn resets_at(data: &Value) -> Option<i64> {
	data["resetsAt"]
		.as_str()
		.and_then(seconds)
		.or_else(|| data["rateLimit"]["resetsAt"].as_i64())
}

/// An RFC 3339 date to seconds since 1970.
pub(super) fn seconds(date: &str) -> Option<i64> {
	let number = |from: usize, to: usize| date.get(from..to)?.parse::<i64>().ok();
	let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
	let (hour, minute, second) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);
	let zone = date
		.get(19..)?
		.trim_start_matches(|it: char| it == '.' || it.is_ascii_digit());
	let offset = match zone.chars().next()? {
		'Z' | 'z' => 0,
		sign @ ('+' | '-') => {
			let hours: i64 = zone.get(1..3)?.parse().ok()?;
			let minutes: i64 = zone.get(4..6)?.parse().ok()?;
			(hours * 3600 + minutes * 60) * if sign == '+' { 1 } else { -1 }
		}
		_ => return None,
	};
	// Days since 1970, with the year starting in March so that the leap day is the last.
	let (year, month) = if month > 2 {
		(year, month - 3)
	} else {
		(year - 1, month + 9)
	};
	let days = year * 365 + year.div_euclid(4) - year.div_euclid(100)
		+ year.div_euclid(400)
		+ (month * 153 + 2) / 5
		+ day
		- 719_469;
	Some(days * 86_400 + hour * 3600 + minute * 60 + second - offset)
}

#[cfg(test)]
mod tests {
	use serde_json::json;

	use super::*;

	fn trouble(code: i64, message: &str, data: Value) -> Trouble {
		let failure = Failure {
			code,
			message: message.into(),
			data,
		};
		Trouble::from_failure(&failure, None)
	}

	#[test]
	fn says_why_it_stopped() {
		assert_eq!(
			trouble(-32000, "Authentication required", json!({})),
			Trouble::SignedOut
		);
		assert_eq!(
			trouble(
				-32003,
				"Quota exceeded",
				json!({ "resetsAt": "2027-01-01T10:00:00Z" })
			),
			Trouble::NoQuota {
				resets_at: Some(1_798_797_600)
			},
		);
		assert_eq!(
			trouble(
				-32603,
				"Internal error: API Error",
				json!({ "errorKind": "overloaded" })
			),
			Trouble::Busy,
		);
		assert_eq!(
			trouble(
				-32603,
				"API Error: Unable to connect to API (ENOTFOUND)",
				json!({ "errorKind": "unknown" })
			),
			Trouble::Offline,
		);
		assert_eq!(
			trouble(
				-32603,
				"Internal error",
				json!({
					"message": "Codex turn failed.",
					"codexErrorInfo": { "httpConnectionFailed": { "httpStatusCode": null } },
				})
			),
			Trouble::Offline,
		);
		assert_eq!(
			trouble(
				-32603,
				"Internal error",
				json!({ "details": "Something odd" })
			),
			Trouble::Other {
				said: "Something odd".into()
			},
		);
	}

	#[test]
	fn a_connection_that_was_refused_is_not_a_busy_server() {
		let failure = Failure {
			code: -32603,
			message: "Internal error: API Error: Connection refused (ECONNREFUSED)".into(),
			data: json!({ "errorKind": "server_error" }),
		};
		assert_eq!(Trouble::from_failure(&failure, None), Trouble::Offline);
	}

	#[test]
	fn codex_says_why_before_it_fails() {
		let trouble = |info: Value, told: &str| {
			let data = json!({ "message": "Codex turn failed.", "codexErrorInfo": info });
			let failure = Failure {
				code: -32603,
				message: "Internal error".into(),
				data,
			};
			Trouble::from_failure(&failure, Some(told))
		};
		let status =
			|status: u64| json!({ "responseTooManyFailedAttempts": { "httpStatusCode": status } });
		assert_eq!(trouble(status(429), "429 Too Many Requests"), Trouble::Busy);
		assert_eq!(trouble(status(503), "503"), Trouble::Busy);
		assert_eq!(
			trouble("other".into(), "stream disconnected: error sending request"),
			Trouble::Offline
		);
		assert_eq!(
			trouble("modelNotFound".into(), "The model does not exist."),
			Trouble::NotAvailable {
				said: "The model does not exist.".into()
			}
		);
		assert_eq!(
			trouble("other".into(), "Something odd.\n\n"),
			Trouble::Other {
				said: "Something odd.".into()
			}
		);
	}

	#[test]
	fn reads_dates_of_any_zone() {
		assert_eq!(seconds("1970-01-01T00:00:00Z"), Some(0));
		assert_eq!(seconds("2024-02-29T12:30:15.250Z"), Some(1_709_209_815));
		assert_eq!(seconds("2024-02-29T14:30:15+02:00"), Some(1_709_209_815));
		assert_eq!(seconds("tomorrow"), None);
	}
}
