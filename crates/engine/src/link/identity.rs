//! Who this computer is for the others: a key of its own, that never leaves it.

use std::{
	fmt, fs,
	io::{self, Write},
	os::unix::fs::{OpenOptionsExt, PermissionsExt},
	path::Path,
	str::FromStr,
	sync::Arc,
};

use base64::{Engine as _, prelude::BASE64_STANDARD, prelude::BASE64_URL_SAFE_NO_PAD};
use rcgen::{CertificateParams, DistinguishedName, KeyPair};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio_rustls::rustls::{
	pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer},
	server::ParsedCertificate,
};

const FILE: &str = "link.key";

/// The SHA-256 of a public key: what one computer remembers of another to know it again.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Print([u8; 32]);

impl Print {
	pub(crate) fn of(certificate: &CertificateDer<'_>) -> Option<Self> {
		let parsed = ParsedCertificate::try_from(certificate).ok()?;
		let key = parsed.subject_public_key_info();
		Some(Self(Sha256::digest(&key).into()))
	}

	/// As `curl --pinnedpubkey` takes it.
	pub(crate) fn pin(&self) -> String {
		format!("sha256//{}", BASE64_STANDARD.encode(self.0))
	}

	pub(crate) fn bytes(&self) -> &[u8; 32] {
		&self.0
	}

	pub(crate) fn from_bytes(bytes: &[u8]) -> Option<Self> {
		bytes.try_into().ok().map(Self)
	}
}

/// It can go in an address.
impl fmt::Display for Print {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.write_str(&BASE64_URL_SAFE_NO_PAD.encode(self.0))
	}
}

impl fmt::Debug for Print {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		write!(f, "Print({self})")
	}
}

impl FromStr for Print {
	type Err = ();

	fn from_str(text: &str) -> Result<Self, ()> {
		let bytes = BASE64_URL_SAFE_NO_PAD.decode(text).map_err(drop)?;
		Self::from_bytes(&bytes).ok_or(())
	}
}

/// The key of this computer and the certificate that carries its public half. Nobody vouches for it:
/// whoever it is shown to compares it with the one they paired with.
pub(crate) struct Identity {
	key: PrivatePkcs8KeyDer<'static>,
	certificate: CertificateDer<'static>,
	print: Print,
}

impl Identity {
	/// The one kept in `folder`, made if there is none. One that can't be read is not replaced: the
	/// others would take this computer for an impostor.
	pub(crate) fn open(folder: &Path) -> io::Result<Arc<Self>> {
		let file = folder.join(FILE);
		let pem = match fs::read_to_string(&file) {
			Ok(pem) => {
				fs::set_permissions(&file, fs::Permissions::from_mode(0o600))?;
				pem
			}
			Err(error) if error.kind() == io::ErrorKind::NotFound => {
				let pem = KeyPair::generate()
					.map_err(io::Error::other)?
					.serialize_pem();
				write_private(&file, pem.as_bytes())?;
				pem
			}
			Err(error) => return Err(error),
		};
		let key = KeyPair::from_pem(&pem)
			.map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
		Self::with(&key).map(Arc::new)
	}

	#[cfg(test)]
	pub(crate) fn new() -> Arc<Self> {
		Arc::new(Self::with(&KeyPair::generate().unwrap()).unwrap())
	}

	fn with(key: &KeyPair) -> io::Result<Self> {
		let mut about = CertificateParams::default();
		// It is shown to whoever pairs, and the key is all that they need.
		about.distinguished_name = DistinguishedName::new();
		let certificate = about.self_signed(key).map_err(io::Error::other)?;
		let certificate = certificate.der().clone();
		let print = Print::of(&certificate).expect("it was just made");
		Ok(Self {
			key: PrivatePkcs8KeyDer::from(key.serialize_der()),
			certificate,
			print,
		})
	}

	pub(crate) fn print(&self) -> Print {
		self.print
	}

	pub(super) fn chain(&self) -> Vec<CertificateDer<'static>> {
		vec![self.certificate.clone()]
	}

	pub(super) fn key(&self) -> PrivateKeyDer<'static> {
		PrivateKeyDer::Pkcs8(self.key.clone_key())
	}
}

/// Writes a file that only this person reads, whole or not at all.
pub(crate) fn write_private(file: &Path, content: &[u8]) -> io::Result<()> {
	let fresh = file.with_extension("new");
	match fs::remove_file(&fresh) {
		Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
		_ => {}
	}
	let mut writing = fs::OpenOptions::new()
		.write(true)
		.create_new(true)
		.mode(0o600)
		.open(&fresh)?;
	writing.write_all(content)?;
	writing.sync_all()?;
	fs::rename(fresh, file)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_computer_is_the_same_each_time_and_only_its_person_reads_the_key() {
		let folder = tempfile::tempdir().unwrap();
		let first = Identity::open(folder.path()).unwrap().print();
		let file = folder.path().join(FILE);
		let mode = || fs::metadata(&file).unwrap().permissions().mode() & 0o777;
		assert_eq!(mode(), 0o600);
		fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
		assert_eq!(Identity::open(folder.path()).unwrap().print(), first);
		assert_eq!(mode(), 0o600);
		assert_eq!(first.to_string().parse(), Ok(first));

		fs::write(&file, "broken").unwrap();
		assert!(Identity::open(folder.path()).is_err());
		assert_eq!(fs::read(&file).unwrap(), b"broken");
	}
}
