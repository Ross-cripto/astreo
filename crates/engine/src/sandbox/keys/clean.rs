//! Takes the values out of what a host answers, in any of the ways that it could write them.

use std::sync::Arc;

use base64::{
	Engine as _,
	prelude::{BASE64_STANDARD, BASE64_URL_SAFE},
};
use memchr::{memmem, memrchr};
use zeroize::Zeroizing;

use crate::Secret;

/// Everything that is looked for, and covered with as many of these as letters it has.
const COVER: u8 = b'*';

/// The values of a host's keys as they can come back: as they are, or written for an address, for
/// JSON, for a page, in base64 or in hexadecimal.
pub(super) struct Forms {
	all: Vec<Zeroizing<Vec<u8>>>,
	longest: usize,
}

impl Forms {
	pub(super) fn of<'a>(values: impl IntoIterator<Item = &'a Secret>) -> Self {
		let mut all = Vec::new();
		for value in values {
			add_forms(value.reveal().as_bytes(), &mut all);
		}
		all.sort_by(|one, other| one.as_slice().cmp(other));
		all.dedup();
		let longest = all.iter().map(|form| form.len()).max().unwrap_or_default();
		Self { all, longest }
	}

	/// Covers what there is of them in something whole. Says whether there was any.
	pub(super) fn cover(&self, text: &mut [u8]) -> bool {
		let found = self.find(text);
		for &(start, end) in &found {
			text[start..end].fill(COVER);
		}
		!found.is_empty()
	}

	/// Where they are. Two can be one over the other, and both are there.
	fn find(&self, text: &[u8]) -> Vec<(usize, usize)> {
		let mut found = Vec::new();
		for form in &self.all {
			let finder = memmem::Finder::new(&***form);
			let mut from = 0;
			while let Some(at) = finder.find(&text[from..]) {
				found.push((from + at, from + at + form.len()));
				from += at + 1;
			}
		}
		found
	}
}

fn add_forms(value: &[u8], out: &mut Vec<Zeroizing<Vec<u8>>>) {
	let mut add = |form: Vec<u8>| out.push(Zeroizing::new(form));
	add(value.to_vec());

	// What each way of writing addresses leaves as it is, besides letters and digits.
	for kept in [
		&b"-._~"[..],
		b"-._~/",
		b"-._~!'()*",
		b"-._~!#$&'()*+,/:;=?@",
		b"*-._",
	] {
		for (digits, plus) in [
			(b"0123456789ABCDEF", false),
			(b"0123456789abcdef", false),
			(b"0123456789ABCDEF", true),
			(b"0123456789abcdef", true),
		] {
			add(escape(value, |byte, out| {
				if byte.is_ascii_alphanumeric() || kept.contains(&byte) {
					out.push(byte);
				} else if byte == b' ' && plus {
					out.push(b'+');
				} else {
					out.extend([
						b'%',
						digits[usize::from(byte >> 4)],
						digits[usize::from(byte & 15)],
					]);
				}
			}));
		}
	}

	// JSON: what has to be escaped, and what some also do because it may go in a page.
	for also in [&b""[..], b"/", b"<>&", b"<>&'", b"<>&'\"", b"<>&'\"/+=`"] {
		for digits in [b"0123456789abcdef", b"0123456789ABCDEF"] {
			add(escape(value, |byte, out| match byte {
				b'/' if also == b"/" => out.extend(b"\\/"),
				_ if also != b"/" && also.contains(&byte) => {
					out.extend(b"\\u00");
					out.extend([
						digits[usize::from(byte >> 4)],
						digits[usize::from(byte & 15)],
					]);
				}
				b'"' | b'\\' => out.extend([b'\\', byte]),
				_ => out.push(byte),
			}));
		}
	}

	for (quote, apostrophe) in [
		("&quot;", "&#39;"),
		("&#34;", "&#39;"),
		("&quot;", "&#x27;"),
		("\"", "'"),
	] {
		add(escape(value, |byte, out| match byte {
			b'&' => out.extend(b"&amp;"),
			b'<' => out.extend(b"&lt;"),
			b'>' => out.extend(b"&gt;"),
			b'"' => out.extend(quote.as_bytes()),
			b'\'' => out.extend(apostrophe.as_bytes()),
			_ => out.push(byte),
		}));
	}

	// In base64 it is written in three ways, by what there is before it. The first and the last letters
	// also have something of what is beside, and are left out.
	for before in 0..3 {
		let mut text = Zeroizing::new(vec![0; before]);
		text.extend_from_slice(value);
		for engine in [&BASE64_STANDARD, &BASE64_URL_SAFE] {
			let whole = Zeroizing::new(engine.encode(&*text));
			let from = (before * 8).div_ceil(6);
			let to = text.len() * 8 / 6;
			add(whole.as_bytes()[from..to].to_vec());
		}
	}

	for digits in [b"0123456789abcdef", b"0123456789ABCDEF"] {
		add(escape(value, |byte, out| {
			out.extend([
				digits[usize::from(byte >> 4)],
				digits[usize::from(byte & 15)],
			]);
		}));
	}
}

fn escape(value: &[u8], write: impl Fn(u8, &mut Vec<u8>)) -> Vec<u8> {
	// Enough not to grow, which would leave copies behind.
	let mut out = Vec::with_capacity(value.len() * 6);
	for byte in value {
		write(*byte, &mut out);
	}
	out
}

/// Cleans something that comes in pieces, cut anywhere.
///
/// It always keeps the last letters, whatever they are, until it has more or nothing else comes: if it
/// waited only when they look like the beginning of a value, how long it takes would say what that is.
/// No value has a line break, so what ends in one can go at once.
pub(super) struct Cleaner {
	forms: Arc<Forms>,
	held: Zeroizing<Vec<u8>>,
	/// How many of the first ones held are of a value that began before them.
	covered: usize,
}

impl Cleaner {
	pub(super) fn new(forms: Arc<Forms>) -> Self {
		Self {
			forms,
			held: Zeroizing::default(),
			covered: 0,
		}
	}

	/// How many letters wait.
	pub(super) fn held(&self) -> usize {
		self.held.len()
	}

	/// What can go out of what there was and this piece.
	pub(super) fn feed(&mut self, piece: &[u8]) -> Vec<u8> {
		self.held = {
			let mut joined = Zeroizing::new(Vec::with_capacity(self.held.len() + piece.len()));
			joined.extend_from_slice(&self.held);
			joined.extend_from_slice(piece);
			joined
		};
		let kept = self.forms.longest.saturating_sub(1);
		let line = memrchr(b'\n', &self.held).map_or(0, |at| at + 1);
		self.release(self.held.len().saturating_sub(kept).max(line))
	}

	/// The rest: what comes next is another thing.
	pub(super) fn finish(&mut self) -> Vec<u8> {
		self.release(self.held.len())
	}

	fn release(&mut self, count: usize) -> Vec<u8> {
		if count == 0 {
			return Vec::new();
		}
		let mut out = self.held[..count].to_vec();
		let mut covered = self.covered;
		out[..covered.min(count)].fill(COVER);
		for (start, end) in self.forms.find(&self.held) {
			if start < count {
				out[start..end.min(count)].fill(COVER);
				covered = covered.max(end);
			}
		}
		self.covered = covered.saturating_sub(count);
		self.held = Zeroizing::new(self.held[count..].to_vec());
		out
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn forms(values: &[&str]) -> Arc<Forms> {
		let values: Vec<_> = values
			.iter()
			.map(|it| Secret::new((*it).to_owned()))
			.collect();
		Arc::new(Forms::of(&values))
	}

	fn in_pieces(forms: &Arc<Forms>, text: &[u8], size: usize) -> Vec<u8> {
		let mut cleaner = Cleaner::new(forms.clone());
		let mut out: Vec<u8> = text
			.chunks(size)
			.flat_map(|piece| cleaner.feed(piece))
			.collect();
		out.extend(cleaner.finish());
		out
	}

	#[test]
	fn a_value_is_covered_however_it_is_cut() {
		let forms = forms(&["sk_live_abcdefgh", "abcdefgh12345678"]);
		// The two share letters, so covering one first would hide the other.
		let text = b"x sk_live_abcdefgh12345678 y\nsk_live_abcdefg sk_live_abcdefgh";
		let clean = b"x ************************ y\nsk_live_abcdefg ****************";
		for size in 1..=text.len() {
			assert_eq!(in_pieces(&forms, text, size), clean, "in pieces of {size}");
		}
	}

	#[test]
	fn a_value_is_covered_however_it_is_written() {
		let value = "aB3/+=\"<&' \\z%@";
		let forms = forms(&[value]);
		let encoded = |text: &str| BASE64_STANDARD.encode(text);
		let hex = |text: &str| -> String { text.bytes().map(|it| format!("{it:02x}")).collect() };
		for written in [
			value.to_owned(),
			"aB3%2F%2B%3D%22%3C%26%27%20%5Cz%25%40".into(),
			"aB3%2f%2b%3d%22%3c%26%27%20%5cz%25%40".into(),
			"aB3%2F%2B%3D%22%3C%26%27+%5Cz%25%40".into(),
			"aB3/%2B%3D%22%3C%26%27%20%5Cz%25%40".into(),
			serde_json::to_string(value).unwrap()[1..]
				.trim_end_matches('"')
				.into(),
			r#"aB3\/+=\"<&' \\z%@"#.into(),
			r#"aB3/+=\"\u003c\u0026' \\z%@"#.into(),
			"aB3/+=&quot;&lt;&amp;&#39; \\z%@".into(),
			"aB3/+=&#34;&lt;&amp;&#39; \\z%@".into(),
			hex(value),
			hex(value).to_uppercase(),
		] {
			let mut text = format!("before {written} after").into_bytes();
			assert!(forms.cover(&mut text), "{written}");
			let text = String::from_utf8(text).unwrap();
			assert_eq!(text, format!("before {} after", "*".repeat(written.len())));
		}
		for around in ["", "u:", "me:", "user:"] {
			let whole = encoded(&format!("{around}{value}{around}"));
			let mut text = whole.clone().into_bytes();
			assert!(forms.cover(&mut text), "{whole}");
			// At most a letter of each side is left, which also is of what is beside.
			let left = text.iter().filter(|it| **it != b'*').count();
			assert!(
				left <= (2 * around.len() * 4).div_ceil(3) + 4,
				"{left} {whole}"
			);
		}
	}

	#[test]
	fn how_long_it_waits_says_nothing() {
		let forms = forms(&["sk_live_abcdefgh"]);
		let waits = |text: &[u8]| Cleaner::new(forms.clone()).feed(text).len();
		assert_eq!(
			waits(b"---------------sk_live_a"),
			waits(b"---------------sk_live_b")
		);
		assert_eq!(waits(b"data: hello\n\n"), 13);
	}
}
