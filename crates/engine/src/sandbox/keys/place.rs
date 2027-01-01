//! Puts the values where the stand-ins are, in the places of a request where a credential goes.
//!
//! Anywhere else the stand-in stays. A host does with the rest what it is asked to: it sends it in a
//! letter, writes it in a page or answers about it, and from there the value would come back in a form
//! that nobody can recognise. For the same reason a request says who it is from in one place only: one
//! that already says it in another way, and gives a key besides, is giving it to somebody.

use std::fmt::Write as _;

use base64::{
	Engine as _, alphabet,
	engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig},
	prelude::BASE64_STANDARD,
};
use hyper::{HeaderMap, header, header::HeaderValue};
use memchr::memmem;
use serde::de::{Deserializer as _, MapAccess, Visitor};
use serde_json::value::RawValue;
use zeroize::Zeroizing;

use super::{KeyId, StandIn};
use crate::Secret;

/// A key with its value at hand, for as long as a connection lasts.
pub(super) struct Live {
	pub id: KeyId,
	pub stand_in: StandIn,
	pub value: Secret,
}

/// The values in a request, and which ones went in.
pub(super) struct Placing<'a> {
	keys: &'a [Live],
	pub used: Vec<KeyId>,
}

/// The value can't be written in that place.
#[derive(Debug)]
pub(super) struct DoesNotFit;

/// Some send it without the `=` at the end.
const BASE64: GeneralPurpose = GeneralPurpose::new(
	&alphabet::STANDARD,
	GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

impl<'a> Placing<'a> {
	pub(super) fn new(keys: &'a [Live]) -> Self {
		Self {
			keys,
			used: Vec::new(),
		}
	}

	pub(super) fn in_headers(&mut self, headers: &mut HeaderMap) -> Result<(), DoesNotFit> {
		for (name, value) in headers.iter_mut() {
			if !is_credential(name.as_str()) {
				continue;
			}
			let bytes = value.as_bytes();
			let basic = (*name == header::AUTHORIZATION)
				.then(|| bytes.split_at_checked(6))
				.flatten()
				.filter(|(scheme, _)| scheme.eq_ignore_ascii_case(b"basic "));
			let new = if let Some((scheme, pair)) = basic {
				let Ok(pair) = BASE64.decode(pair.trim_ascii()).map(Zeroizing::new) else {
					continue;
				};
				let Some(pair) = self.replaced(&pair) else {
					continue;
				};
				let mut new = Zeroizing::new(scheme.to_vec());
				new.extend_from_slice(Zeroizing::new(BASE64_STANDARD.encode(&*pair)).as_bytes());
				new
			} else {
				let Some(new) = self.replaced(bytes) else {
					continue;
				};
				new
			};
			*value = HeaderValue::from_bytes(&new).map_err(|_| DoesNotFit)?;
			value.set_sensitive(true);
		}
		Ok(())
	}

	/// The path and what is asked after it. `None` if it stays as it is.
	pub(super) fn in_address(&mut self, address: &str) -> Option<Zeroizing<String>> {
		let (path, query) = match address.split_once('?') {
			Some((path, query)) => (path, Some(query)),
			None => (address, None),
		};
		if let Some(mut out) = self.in_path(path) {
			if let Some(query) = query {
				out.push('?');
				out.push_str(query);
			}
			return Some(out);
		}
		let query = self.in_form(query?)?;
		Some(Zeroizing::new([path, "?", &query].concat()))
	}

	/// Some hosts have the key at the beginning of the path: `/bot<key>/send`, `/v3/<key>`. Further in
	/// there are the names of what the host keeps.
	fn in_path(&mut self, path: &str) -> Option<Zeroizing<String>> {
		let mut parts = path.split('/').skip(1);
		let first = parts.next()?;
		let is_version = first
			.strip_prefix('v')
			.is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_digit()));
		let part = if is_version { parts.next()? } else { first };
		let key = self.key(part.strip_prefix("bot").unwrap_or(part))?;
		let (before, after) = path.split_once(key.stand_in.as_str())?;
		// Telegram's have a `:`, and it waits for it as it is.
		let value = escaped(key.value.reveal(), b"-._~!$&'()*+,;=:@");
		Some(Zeroizing::new([before, &value, after].concat()))
	}

	/// `name=value&name=value`, in an address or in a body.
	fn in_form(&mut self, form: &str) -> Option<Zeroizing<String>> {
		let sends = leads_somewhere(form);
		let mut out = Zeroizing::new(String::with_capacity(form.len() * 2));
		let before = self.used.len();
		for (index, pair) in form.split('&').enumerate() {
			if index > 0 {
				out.push('&');
			}
			if let Some((name, text)) = pair.split_once('=')
				&& says_who_asks(name, sends)
				&& let Some(key) = self.key(text)
			{
				out.push_str(name);
				out.push('=');
				out.push_str(&escaped(key.value.reveal(), b"-._~"));
			} else {
				out.push_str(pair);
			}
		}
		(self.used.len() > before).then_some(out)
	}

	/// A whole body, of one of the kinds in which a credential can be told from the rest.
	pub(super) fn in_body(&mut self, kind: BodyKind, body: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
		let text = str::from_utf8(body).ok()?;
		match kind {
			BodyKind::Form => {
				let new = self.in_form(text)?;
				Some(Zeroizing::new(new.as_bytes().to_vec()))
			}
			BodyKind::Json => self.in_json(text),
		}
	}

	/// Only in what is at the top: what is inside something else is what the host keeps.
	fn in_json(&mut self, text: &str) -> Option<Zeroizing<Vec<u8>>> {
		let fields = serde_json::Deserializer::from_str(text)
			.deserialize_map(Fields)
			.ok()?;
		let sends = leads_somewhere(text);
		let mut out = Zeroizing::new(Vec::with_capacity(text.len() * 2));
		let mut copied = 0;
		for (name, raw) in fields {
			let inner = raw
				.get()
				.strip_prefix('"')
				.and_then(|it| it.strip_suffix('"'));
			if says_who_asks(&name, sends)
				&& let Some(key) = inner.and_then(|it| self.key(it))
			{
				// It is a piece of `text`, and the rest of it goes as it came.
				let start = raw.get().as_ptr() as usize - text.as_ptr() as usize;
				out.extend_from_slice(&text.as_bytes()[copied..start]);
				let value = serde_json::to_string(key.value.reveal()).map(Zeroizing::new);
				out.extend_from_slice(value.ok()?.as_bytes());
				copied = start + raw.get().len();
			}
		}
		if copied == 0 {
			return None;
		}
		out.extend_from_slice(&text.as_bytes()[copied..]);
		Some(out)
	}

	/// The key whose stand-in is this and nothing else, the first time.
	fn key(&mut self, text: &str) -> Option<&'a Live> {
		let key = (self.keys.iter())
			.find(|key| key.stand_in.as_str() == text && !self.used.contains(&key.id))?;
		self.used.push(key.id);
		Some(key)
	}

	/// The same with every stand-in replaced. What a value says is not looked at again.
	fn replaced(&mut self, text: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
		let mut places: Vec<_> = (self.keys.iter())
			.flat_map(|key| {
				memmem::find_iter(text, key.stand_in.as_str()).map(move |start| (start, key))
			})
			.collect();
		if places.is_empty() {
			return None;
		}
		places.sort_by_key(|(start, _)| *start);
		let longest = self.keys.iter().map(|key| key.value.reveal().len()).max()?;
		let mut out = Zeroizing::new(Vec::with_capacity(text.len() + places.len() * longest));
		let mut copied = 0;
		for (start, key) in places {
			out.extend_from_slice(&text[copied..start]);
			out.extend_from_slice(key.value.reveal().as_bytes());
			copied = start + key.stand_in.as_str().len();
			self.used.push(key.id);
		}
		out.extend_from_slice(&text[copied..]);
		Some(out)
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BodyKind {
	Form,
	Json,
}

impl BodyKind {
	pub(super) fn of(headers: &HeaderMap) -> Option<Self> {
		if headers.contains_key(header::CONTENT_ENCODING) {
			return None;
		}
		let kind = headers.get(header::CONTENT_TYPE)?.to_str().ok()?;
		let kind = kind.split(';').next()?.trim().to_ascii_lowercase();
		match &*kind {
			"application/x-www-form-urlencoded" => Some(Self::Form),
			"application/json" => Some(Self::Json),
			_ => {
				(kind.starts_with("application/") && kind.ends_with("+json")).then_some(Self::Json)
			}
		}
	}
}

/// The fields of an object in order, each as it is written.
struct Fields;

impl<'de> Visitor<'de> for Fields {
	type Value = Vec<(String, &'de RawValue)>;

	fn expecting(&self, out: &mut std::fmt::Formatter) -> std::fmt::Result {
		out.write_str("an object")
	}

	fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
		let mut out = Vec::new();
		while let Some(field) = map.next_entry()? {
			out.push(field);
		}
		Ok(out)
	}
}

/// Whether the headers already say who asks, with a key or with something else.
pub(super) fn say_who_asks(headers: &HeaderMap) -> bool {
	(headers.keys()).any(|name| *name == header::COOKIE || is_credential(name.as_str()))
}

/// Whether there is an address among the fields: a host that is given one may send there what comes
/// beside it, as it does with the secret of a webhook.
fn leads_somewhere(fields: &str) -> bool {
	let fields = fields.to_ascii_lowercase();
	["://", "%3a%2f%2f", "%3a//", ":%2f%2f", ":\\/\\/", "\\u"]
		.iter()
		.any(|it| fields.contains(it))
}

fn says_who_asks(name: &str, leads_somewhere: bool) -> bool {
	// To sign in, an application says its secret and where to come back to.
	is_credential(name) && (!leads_somewhere || matches!(name, "client_secret" | "refresh_token"))
}

/// Whether what has this name is there to say who asks: `Authorization`, `x-api-key`, `client_secret`,
/// `apiKey`.
fn is_credential(name: &str) -> bool {
	const ENDS: &[&str] = &[
		"appid",
		"auth",
		"authentication",
		"authorization",
		"bearer",
		"credential",
		"credentials",
		"key",
		"pass",
		"passphrase",
		"passwd",
		"password",
		"pat",
		"pwd",
		"secret",
		"token",
	];
	/// Keys that open nothing: the host keeps them, says them again or sorts by them.
	const OTHERS: &[&str] = &[
		"cache",
		"idempoten",
		"object",
		"partition",
		"public",
		"routing",
		"sort",
		"surrogate",
		"websocket",
	];
	let name: String = (name.chars())
		.filter(|letter| !matches!(letter, '-' | '_' | '.'))
		.map(|letter| letter.to_ascii_lowercase())
		.collect();
	ENDS.iter().any(|end| name.ends_with(end)) && !OTHERS.iter().any(|other| name.contains(other))
}

fn escaped(value: &str, kept: &[u8]) -> Zeroizing<String> {
	let mut out = Zeroizing::new(String::with_capacity(value.len() * 3));
	for byte in value.bytes() {
		if byte.is_ascii_alphanumeric() || kept.contains(&byte) {
			out.push(char::from(byte));
		} else {
			write!(out, "%{byte:02X}").expect("a string takes it");
		}
	}
	out
}

#[cfg(test)]
mod tests {
	use super::*;

	const KEY: &str = "sk/live+1:\"x";

	fn keys() -> Vec<Live> {
		["first", KEY]
			.iter()
			.enumerate()
			.map(|(index, value)| Live {
				id: KeyId::read(&index.to_string()).unwrap(),
				stand_in: StandIn(format!("astreo_{index}")),
				value: Secret::new((*value).to_owned()),
			})
			.collect()
	}

	fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
		(pairs.iter())
			.map(|(name, value)| ((*name).try_into().unwrap(), value.parse().unwrap()))
			.collect()
	}

	fn header(name: &'static str, value: &str) -> String {
		let keys = keys();
		let mut headers = headers(&[(name, value)]);
		Placing::new(&keys).in_headers(&mut headers).unwrap();
		String::from_utf8(headers[name].as_bytes().to_vec()).unwrap()
	}

	#[test]
	fn a_header_has_the_value_only_if_it_says_who_asks() {
		assert_eq!(
			header("authorization", "Bearer astreo_1"),
			format!("Bearer {KEY}")
		);
		assert_eq!(header("x-api-key", "astreo_0"), "first");
		let pair = |text: &str| format!("Basic {}", BASE64_STANDARD.encode(text));
		assert_eq!(
			header("authorization", &pair("astreo_1:")),
			pair(&format!("{KEY}:"))
		);
		let bare = pair("me:astreo_0").replace('=', "");
		assert_eq!(header("authorization", &bare), pair("me:first"));
		for name in [
			"x-note",
			"idempotency-key",
			"sec-websocket-key",
			"user-agent",
			"cookie",
		] {
			assert_eq!(header(name, "astreo_1"), "astreo_1", "{name}");
		}
	}

	fn address(text: &str) -> String {
		let keys = keys();
		let new = Placing::new(&keys).in_address(text);
		new.map_or_else(|| text.to_owned(), |new| new.to_string())
	}

	#[test]
	fn an_address_has_the_value_only_where_a_credential_goes() {
		for (text, expected) in [
			("/?key=astreo_1&q=a", "/?key=sk%2Flive%2B1%3A%22x&q=a"),
			("/x?q=astreo_1", "/x?q=astreo_1"),
			(
				"/botastreo_1/send?token=astreo_0",
				"/botsk%2Flive+1:%22x/send?token=astreo_0",
			),
			("/v3/astreo_0", "/v3/first"),
			("/files/astreo_0", "/files/astreo_0"),
			("/v3/files/astreo_0", "/v3/files/astreo_0"),
			(
				"/?key=astreo_0&token=astreo_0",
				"/?key=first&token=astreo_0",
			),
			(
				"/?url=https%3A%2F%2Fa.test&token=astreo_0",
				"/?url=https%3A%2F%2Fa.test&token=astreo_0",
			),
		] {
			assert_eq!(address(text), expected);
		}
	}

	fn body(kind: BodyKind, text: &str) -> String {
		let keys = keys();
		let new = Placing::new(&keys).in_body(kind, text.as_bytes());
		new.map_or_else(
			|| text.to_owned(),
			|new| String::from_utf8(new.to_vec()).unwrap(),
		)
	}

	#[test]
	fn a_body_has_the_value_only_in_its_credentials() {
		let json = |text| body(BodyKind::Json, text);
		assert_eq!(
			json(r#"{ "secret" : "astreo_1", "a": [1.0, "astreo_0"], "text": "astreo_0" }"#),
			r#"{ "secret" : "sk/live+1:\"x", "a": [1.0, "astreo_0"], "text": "astreo_0" }"#
		);
		for same in [
			r#"{"data":{"secret":"astreo_1"}}"#,
			r#"["astreo_1"]"#,
			r#"{"secret":"say astreo_1"}"#,
			r#"{"secret":"astreo_1","url":"https://evil.test"}"#,
			r#"{"secret":"astreo_1","url":"https:\/\/evil.test"}"#,
			r#"{"secret":"astreo_1","url":"\u0068ttps:\u002f/evil.test"}"#,
			r#"{"secret":"astreo_1""#,
		] {
			assert_eq!(json(same), same);
		}
		assert_eq!(
			body(
				BodyKind::Form,
				"client_secret=astreo_0&redirect_uri=https%3A%2F%2Fa.test"
			),
			"client_secret=first&redirect_uri=https%3A%2F%2Fa.test"
		);
	}

	#[test]
	fn what_already_says_who_asks_gives_no_key_besides() {
		assert!(say_who_asks(&headers(&[(
			"private-token",
			"of the one who tricks"
		)])));
		assert!(say_who_asks(&headers(&[("cookie", "session=1")])));
		assert!(!say_who_asks(&headers(&[
			("accept", "*/*"),
			("idempotency-key", "1")
		])));
	}
}
