//! Who the programs of a task trust: whoever this computer does, and the one that opens the
//! connections of its keys.

use std::{
	path::Path,
	sync::{Arc, OnceLock},
};

use base64::{Engine as _, prelude::BASE64_STANDARD};
use tokio_rustls::rustls::{RootCertStore, pki_types::CertificateDer};

/// Each one is of a program or of a library that doesn't read the others.
pub(super) const VARIABLES: &[&str] = &[
	"AWS_CA_BUNDLE",
	"BUNDLE_SSL_CA_CERT",
	"CARGO_HTTP_CAINFO",
	"CODEX_CA_CERTIFICATE",
	"COMPOSER_CAFILE",
	"CURL_CA_BUNDLE",
	"DENO_CERT",
	"GIT_SSL_CAINFO",
	"GRPC_DEFAULT_SSL_ROOTS_FILE_PATH",
	"NIX_SSL_CERT_FILE",
	"NODE_EXTRA_CA_CERTS",
	"PIP_CERT",
	"REQUESTS_CA_BUNDLE",
	"SSL_CERT_FILE",
	"YARN_HTTPS_CA_FILE_PATH",
];

/// Certificates that are trusted without asking anybody.
#[derive(Clone)]
pub(in crate::sandbox) struct Trust {
	certificates: Arc<[CertificateDer<'static>]>,
	/// The same, ready to check a host.
	pub(super) roots: Arc<RootCertStore>,
}

impl Trust {
	/// Those of the system, and the ones that the person or their company added to it.
	pub(in crate::sandbox) fn of_this_computer() -> Self {
		static FOUND: OnceLock<Trust> = OnceLock::new();
		let find = || {
			let bundle = Path::new("/etc/ssl/cert.pem");
			let in_file = || rustls_native_certs::load_certs_from_paths(Some(bundle), None).certs;
			// On macOS it asks the keychain, where no test goes.
			if cfg!(all(test, target_os = "macos")) {
				return Self::new(in_file());
			}
			let found = rustls_native_certs::load_native_certs().certs;
			Self::new(if found.is_empty() { in_file() } else { found })
		};
		FOUND.get_or_init(find).clone()
	}

	pub(super) fn new(certificates: Vec<CertificateDer<'static>>) -> Self {
		let mut roots = RootCertStore::empty();
		// An old one that can't be read is trusted by nobody.
		roots.add_parsable_certificates(certificates.iter().cloned());
		Self {
			certificates: certificates.into(),
			roots: Arc::new(roots),
		}
	}

	/// The file for the programs, with one more.
	pub(super) fn with(&self, own: &CertificateDer) -> Vec<u8> {
		let mut out = Vec::new();
		for certificate in std::iter::once(own).chain(&*self.certificates) {
			out.extend_from_slice(b"-----BEGIN CERTIFICATE-----\n");
			for line in BASE64_STANDARD.encode(certificate).as_bytes().chunks(64) {
				out.extend_from_slice(line);
				out.push(b'\n');
			}
			out.extend_from_slice(b"-----END CERTIFICATE-----\n");
		}
		out
	}

	/// The same for Java, which only reads a store of its own. Without a password, as here, it doesn't
	/// look at the sum that goes at the end.
	pub(super) fn for_java(&self, own: &CertificateDer) -> Vec<u8> {
		let number = |number: usize| (number as u32).to_be_bytes();
		let mut out = b"\xfe\xed\xfe\xed\0\0\0\x02".to_vec();
		out.extend_from_slice(&number(self.certificates.len() + 1));
		for (index, certificate) in std::iter::once(own).chain(&*self.certificates).enumerate() {
			let name = format!("root{index}");
			out.extend_from_slice(&number(2));
			out.extend_from_slice(&(name.len() as u16).to_be_bytes());
			out.extend_from_slice(name.as_bytes());
			out.extend_from_slice(&0u64.to_be_bytes());
			out.extend_from_slice(b"\0\x05X.509");
			out.extend_from_slice(&number(certificate.len()));
			out.extend_from_slice(certificate);
		}
		out.extend_from_slice(&[0; 20]);
		out
	}
}
