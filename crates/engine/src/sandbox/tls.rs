//! The name that a TLS connection asks for, read from its first message.
//!
//! Many sites live behind the same addresses, and what they look at is this name and not where the
//! connection was asked to go. Without comparing both, a tunnel to an allowed host is a tunnel to all
//! the sites of its provider.

/// What the first bytes of a connection say.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Hello {
	/// More bytes are needed.
	Unfinished,
	/// In lower case.
	For(String),
	/// It isn't TLS, it doesn't say the name or it hides it.
	Unknown,
}

const HANDSHAKE: u8 = 22;
const CLIENT_HELLO: u8 = 1;
const SERVER_NAME: u16 = 0;
/// Encrypted Client Hello: the name that is seen is not the one that is asked for.
const HIDDEN_NAMES: [u16; 2] = [0xfe0d, 0xffce];
/// Longer than any real one, keys that resist quantum computers included.
const LONGEST: usize = 32 * 1024;

pub(super) fn read_hello(bytes: &[u8]) -> Hello {
	let mut message = Vec::new();
	let mut rest = Bytes(bytes);
	loop {
		// The message can come cut in several records.
		if let Some(body) = whole_message(&message) {
			return body.and_then(name_in).map_or(Hello::Unknown, Hello::For);
		}
		if message.len() > LONGEST || rest.0.first().is_some_and(|kind| *kind != HANDSHAKE) {
			return Hello::Unknown;
		}
		let record = (|| {
			rest.take(3)?;
			let length = rest.number(2)?;
			rest.take(length)
		})();
		match record {
			Some([]) => return Hello::Unknown,
			Some(piece) => message.extend_from_slice(piece),
			None if bytes.len() > LONGEST => return Hello::Unknown,
			None => return Hello::Unfinished,
		}
	}
}

/// The body of the message when it is complete; inside, `None` if it isn't the message of a client.
fn whole_message(message: &[u8]) -> Option<Option<&[u8]>> {
	let mut bytes = Bytes(message);
	let kind = bytes.number(1)?;
	if kind != usize::from(CLIENT_HELLO) {
		return Some(None);
	}
	let length = bytes.number(3)?;
	bytes.take(length).map(Some)
}

fn name_in(hello: &[u8]) -> Option<String> {
	let mut hello = Bytes(hello);
	let (version, random) = (2, 32);
	hello.take(version + random)?;
	let _session = hello.list(1)?;
	let _ciphers = hello.list(2)?;
	let _compression = hello.list(1)?;
	let mut extensions = Bytes(hello.list(2)?);

	let mut name = None;
	while !extensions.0.is_empty() {
		let kind = extensions.number(2)? as u16;
		let content = extensions.list(2)?;
		if HIDDEN_NAMES.contains(&kind) {
			return None;
		}
		if kind == SERVER_NAME {
			let mut names = Bytes(Bytes(content).list(2)?);
			let host_name = names.number(1)? == 0;
			let text = std::str::from_utf8(names.list(2)?).ok()?;
			if !host_name || !names.0.is_empty() || name.is_some() {
				return None;
			}
			name = Some(text.to_ascii_lowercase());
		}
	}
	name
}

struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
	fn take(&mut self, count: usize) -> Option<&'a [u8]> {
		let (taken, rest) = self.0.split_at_checked(count)?;
		self.0 = rest;
		Some(taken)
	}

	fn number(&mut self, bytes: usize) -> Option<usize> {
		Some(
			self.take(bytes)?
				.iter()
				.fold(0, |number, byte| number << 8 | usize::from(*byte)),
		)
	}

	/// What comes after its own length, which takes `bytes`.
	fn list(&mut self, bytes: usize) -> Option<&'a [u8]> {
		let length = self.number(bytes)?;
		self.take(length)
	}
}

#[cfg(test)]
pub(super) mod tests {
	use super::*;

	fn sized(bytes: usize, content: &[u8]) -> Vec<u8> {
		let mut out = content.len().to_be_bytes()[8 - bytes..].to_vec();
		out.extend_from_slice(content);
		out
	}

	fn extension(kind: u16, content: &[u8]) -> Vec<u8> {
		[&kind.to_be_bytes()[..], &sized(2, content)].concat()
	}

	fn server_name(name: &str) -> Vec<u8> {
		extension(
			SERVER_NAME,
			&sized(2, &[&[0][..], &sized(2, name.as_bytes())].concat()),
		)
	}

	fn message(extensions: &[u8]) -> Vec<u8> {
		let body = [
			&[3, 3][..],
			&[7; 32],
			&sized(1, &[1; 32]),
			&sized(2, &[0x13, 0x01]),
			&sized(1, &[0]),
			&sized(2, extensions),
		]
		.concat();
		[&[CLIENT_HELLO][..], &sized(3, &body)].concat()
	}

	fn records(message: &[u8], longest: usize) -> Vec<u8> {
		message
			.chunks(longest)
			.flat_map(|piece| [&[HANDSHAKE, 3, 1][..], &sized(2, piece)].concat())
			.collect()
	}

	/// The first message of a connection to that host.
	pub(in crate::sandbox) fn hello(name: &str) -> Vec<u8> {
		records(
			&message(&[extension(10, &[0, 2, 0, 29]), server_name(name)].concat()),
			16_000,
		)
	}

	#[test]
	fn the_name_is_read_whole_or_in_pieces() {
		let whole = hello("Registry.npmjs.org");
		assert_eq!(read_hello(&whole), Hello::For("registry.npmjs.org".into()));
		for cut in 0..whole.len() {
			assert_eq!(read_hello(&whole[..cut]), Hello::Unfinished, "{cut}");
		}
		let pieces = records(&message(&server_name("a.com")), 9);
		assert_eq!(read_hello(&pieces), Hello::For("a.com".into()));
	}

	#[test]
	fn what_does_not_say_its_name_is_unknown() {
		let without = records(&message(&extension(10, &[0, 2, 0, 29])), 16_000);
		let hidden = records(
			&message(&[server_name("a.com"), extension(0xfe0d, &[0; 8])].concat()),
			16_000,
		);
		let twice = records(
			&message(&[server_name("a.com"), server_name("b.com")].concat()),
			16_000,
		);
		let broken = records(&message(&[0, 0, 0, 200, 1]), 16_000);
		let endless = [&[HANDSHAKE, 3, 1, 0, 0][..]; 3].concat();
		for bytes in [
			&without,
			&hidden,
			&twice,
			&broken,
			&endless,
			&b"GET / HTTP/1.1\r\n".to_vec(),
			&b"SSH-2.0-x".to_vec(),
		] {
			assert_eq!(read_hello(bytes), Hello::Unknown);
		}
	}
}
