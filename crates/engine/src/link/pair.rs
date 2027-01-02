//! How two computers get to know each other with a code of six digits.
//!
//! The digits alone could be guessed, so they are never sent, not even behind the encryption: with
//! SPAKE2 each side proves to the other that it has them, and who is in the middle learns nothing to
//! try codes with. The proof is also of the connection itself and of the two keys, so the one that
//! answers is the one whose key is remembered.

use std::{fmt, io, net::SocketAddr, str::FromStr, time::Duration};

use ring::{hkdf, hmac};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use spake2::{Ed25519Group, Identity as Side, Password, Spake2};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use zeroize::Zeroizing;

use super::identity::Print;

/// How long a code works, and how many times it can be tried in all: with these, who tries codes has
/// one chance in two hundred thousand.
pub(crate) const LASTS: Duration = Duration::from_secs(10 * 60);
pub(super) const TRIES: u8 = 5;

const MESSAGE: usize = 33;
const PROOF: usize = 32;
/// What each tells of itself is no longer than this.
const LONGEST: u32 = 64 * 1024;

/// What the person takes from one computer to the other.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Code(u32);

impl Code {
	pub(crate) fn new() -> Self {
		// Of the numbers of 32 bits, the last ones would make some codes more likely.
		const FAIR: u32 = u32::MAX - u32::MAX % 1_000_000;
		loop {
			let number = getrandom::u32().expect("the system gives random numbers");
			if number < FAIR {
				return Self(number % 1_000_000);
			}
		}
	}
}

impl fmt::Display for Code {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		write!(f, "{:03}-{:03}", self.0 / 1000, self.0 % 1000)
	}
}

/// It is a secret while it works.
impl fmt::Debug for Code {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.write_str("Code")
	}
}

impl FromStr for Code {
	type Err = ();

	/// As it is shown, or with the digits in any other way that a person writes them.
	fn from_str(text: &str) -> Result<Self, ()> {
		let digits: String = text
			.chars()
			.filter(|letter| !letter.is_whitespace() && *letter != '-')
			.collect();
		if digits.len() != 6 || !digits.bytes().all(|digit| digit.is_ascii_digit()) {
			return Err(());
		}
		digits.parse().map(Self).map_err(drop)
	}
}

/// What goes with the code where it is copied, and is never shown or said out of the encryption: who
/// has it took it from this computer, and nobody has to be asked whose it is.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pass(u128);

impl Pass {
	pub(super) fn new() -> Self {
		let mut bytes = [0; 16];
		getrandom::fill(&mut bytes).expect("the system gives random numbers");
		Self(u128::from_le_bytes(bytes))
	}
}

impl fmt::Display for Pass {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		write!(f, "{:032x}", self.0)
	}
}

/// It is a secret while it works.
impl fmt::Debug for Pass {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.write_str("Pass")
	}
}

impl FromStr for Pass {
	type Err = ();

	fn from_str(text: &str) -> Result<Self, ()> {
		u128::from_str_radix(text, 16).map(Self).map_err(drop)
	}
}

/// What makes this conversation different from any other: the connection, and who is at each end.
#[derive(Clone, Copy)]
pub(super) struct Between {
	pub connection: [u8; 32],
	pub computer: Print,
	pub device: Print,
}

/// What both have when it goes well. The one that comes back shows that it has it before the other
/// says a word.
pub(super) struct Shared {
	pub knock: [u8; 32],
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum PairError {
	/// The other does not have the same code, or is not who the connection was made with.
	NotTheCode,
	Lost,
}

impl From<io::Error> for PairError {
	fn from(_: io::Error) -> Self {
		Self::Lost
	}
}

struct Proofs {
	device: hmac::Key,
	computer: hmac::Key,
	knock: [u8; 32],
}

impl Proofs {
	fn of(secret: Vec<u8>, between: &Between) -> Self {
		let secret = Zeroizing::new(secret);
		let mut salt = Vec::with_capacity(96);
		salt.extend(between.connection);
		salt.extend(between.computer.bytes());
		salt.extend(between.device.bytes());
		let root = hkdf::Salt::new(hkdf::HKDF_SHA256, &salt).extract(&secret);
		let take = |what: &[u8]| {
			let mut bytes = [0; 32];
			root.expand(&[what], hkdf::HKDF_SHA256)
				.and_then(|found| found.fill(&mut bytes))
				.expect("32 bytes are not too many");
			bytes
		};
		Self {
			device: hmac::Key::new(hmac::HMAC_SHA256, &take(b"astreo device")),
			computer: hmac::Key::new(hmac::HMAC_SHA256, &take(b"astreo computer")),
			knock: take(b"astreo knock"),
		}
	}
}

const DEVICE: &[u8] = b"astreo device";
const COMPUTER: &[u8] = b"astreo computer";

/// The side of the computer that shows the code. `take` is called once the other proved that it has
/// it, and says whether it still worked.
pub(super) async fn answer(
	stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
	between: &Between,
	code: Code,
	take: impl FnOnce() -> bool,
) -> Result<Shared, PairError> {
	let (ours, mine) = Spake2::<Ed25519Group>::start_b(
		&Password::new(code.to_string()),
		&Side::new(DEVICE),
		&Side::new(COMPUTER),
	);
	let mut theirs = [0; MESSAGE];
	stream.read_exact(&mut theirs).await?;
	stream.write_all(&mine).await?;
	stream.flush().await?;
	let secret = ours.finish(&theirs).map_err(|_| PairError::NotTheCode)?;
	let proofs = Proofs::of(secret, between);
	let mut proof = [0; PROOF];
	stream.read_exact(&mut proof).await?;
	hmac::verify(&proofs.device, DEVICE, &proof).map_err(|_| PairError::NotTheCode)?;
	if !take() {
		return Err(PairError::NotTheCode);
	}
	stream
		.write_all(hmac::sign(&proofs.computer, COMPUTER).as_ref())
		.await?;
	stream.flush().await?;
	Ok(Shared {
		knock: proofs.knock,
	})
}

/// The side of the computer that comes with the code.
pub(super) async fn ask(
	stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
	between: &Between,
	code: Code,
) -> Result<Shared, PairError> {
	let (ours, mine) = Spake2::<Ed25519Group>::start_a(
		&Password::new(code.to_string()),
		&Side::new(DEVICE),
		&Side::new(COMPUTER),
	);
	stream.write_all(&mine).await?;
	stream.flush().await?;
	let mut theirs = [0; MESSAGE];
	stream.read_exact(&mut theirs).await?;
	let secret = ours.finish(&theirs).map_err(|_| PairError::NotTheCode)?;
	let proofs = Proofs::of(secret, between);
	stream
		.write_all(hmac::sign(&proofs.device, DEVICE).as_ref())
		.await?;
	stream.flush().await?;
	let mut proof = [0; PROOF];
	// Who finds that the code is another hangs up.
	if stream.read_exact(&mut proof).await.is_err() {
		return Err(PairError::NotTheCode);
	}
	hmac::verify(&proofs.computer, COMPUTER, &proof).map_err(|_| PairError::NotTheCode)?;
	Ok(Shared {
		knock: proofs.knock,
	})
}

/// What the computer that comes says of itself, once it knows who it talks to.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Guest {
	pub name: String,
	pub pass: Option<Pass>,
}

/// What the computer that has the projects says of itself.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Host {
	pub name: String,
	/// Where else it can be found.
	pub addresses: Vec<SocketAddr>,
}

pub(super) async fn tell(
	stream: &mut (impl AsyncWrite + Unpin),
	what: &impl Serialize,
) -> io::Result<()> {
	let text = serde_json::to_vec(what)?;
	stream.write_u32(text.len() as u32).await?;
	stream.write_all(&text).await?;
	stream.flush().await
}

pub(super) async fn hear<T: DeserializeOwned>(
	stream: &mut (impl AsyncRead + Unpin),
) -> io::Result<T> {
	let length = stream.read_u32().await?;
	if length > LONGEST {
		return Err(io::ErrorKind::InvalidData.into());
	}
	let mut text = vec![0; length as usize];
	stream.read_exact(&mut text).await?;
	Ok(serde_json::from_slice(&text)?)
}

/// What a device needs to come for the first time: where and the code. When it was copied, and not
/// read, it has also who has to be there and what shows that it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Invitation {
	pub address: SocketAddr,
	pub code: Code,
	pub(super) copied: Option<(Print, Pass)>,
}

impl Invitation {
	/// Whether the person still has to say in the other computer that this one can come in.
	pub fn is_asked_there(&self) -> bool {
		self.copied.is_none()
	}
}

const SCHEME: &str = "astreo://";

/// As an address that opens Astreo.
impl fmt::Display for Invitation {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		write!(f, "{SCHEME}{}/{}", self.address, self.code)?;
		match &self.copied {
			Some((print, pass)) => write!(f, "/{print}/{pass}"),
			None => Ok(()),
		}
	}
}

impl FromStr for Invitation {
	type Err = ();

	/// The same address, or what the person reads in the other computer: `192.168.1.4:46916 482-916`.
	fn from_str(text: &str) -> Result<Self, ()> {
		let text = text.trim();
		let text = text
			.strip_prefix(SCHEME)
			.or_else(|| text.strip_prefix("http://"))
			.unwrap_or(text);
		let between = |letter: char| letter == '/' || letter.is_whitespace();
		let (address, rest) = text.split_once(between).ok_or(())?;
		let mut parts = rest.trim_matches(between).split('/');
		let code = parts.next().ok_or(())?.parse()?;
		let copied = match (parts.next(), parts.next(), parts.next()) {
			(None, ..) => None,
			(Some(print), Some(pass), None) => Some((print.parse()?, pass.parse()?)),
			_ => return Err(()),
		};
		Ok(Self {
			address: address.parse().map_err(drop)?,
			code,
			copied,
		})
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_code_is_read_as_people_write_it() {
		let code = Code(4_016);
		assert_eq!(code.to_string(), "004-016");
		for written in ["004-016", "004016", " 004 016 "] {
			assert_eq!(written.parse(), Ok(code));
		}
		for wrong in ["", "04-016", "0040166", "00a-016", "+04-016", "٠٠٤-٠١٦"] {
			assert_eq!(wrong.parse::<Code>(), Err(()), "{wrong}");
		}
		assert_eq!(format!("{code:?}"), "Code");
	}

	#[test]
	fn an_invitation_is_read_as_it_is_copied_and_as_it_is_typed() {
		let print = Print::from_bytes(&[7; 32]).unwrap();
		let mut invitation = Invitation {
			address: "[fd7a::1]:46916".parse().unwrap(),
			code: Code(482_916),
			copied: Some((print, Pass(7))),
		};
		assert_eq!(invitation.to_string().parse(), Ok(invitation));
		invitation.copied = None;
		for typed in [
			"[fd7a::1]:46916 482-916",
			"http://[fd7a::1]:46916/ 482 916",
			"[fd7a::1]:46916/482916",
		] {
			assert_eq!(typed.parse(), Ok(invitation), "{typed}");
		}
		for wrong in [
			"astreo://example.com/482-916",
			"astreo://10.0.0.1:1/482-916/x",
			"10.0.0.1:1",
			"astreo://10.0.0.1:1/482-916/a/b",
			&format!("astreo://10.0.0.1:1/482-916/{print}"),
		] {
			assert_eq!(wrong.parse::<Invitation>(), Err(()), "{wrong}");
		}
	}
}
