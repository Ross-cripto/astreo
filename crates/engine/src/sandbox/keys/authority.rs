//! The one that says to the programs of a task that we are the hosts of its keys.
//!
//! Its private key is only in the memory of Astreo, and only the programs of its task trust it: with the
//! wall, both are gone.

use std::{
	collections::HashMap,
	io,
	sync::{Arc, Mutex, PoisonError},
	time::{Duration, SystemTime},
};

use rcgen::{
	BasicConstraints, CertificateParams, CertifiedIssuer, DnType, ExtendedKeyUsagePurpose, IsCa,
	KeyPair, KeyUsagePurpose,
};
use tokio_rustls::rustls::{
	ServerConfig,
	pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer},
};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

pub(super) struct Authority {
	issuer: CertifiedIssuer<'static, KeyPair>,
	/// Making one takes a moment, and a host is asked many times.
	made: Mutex<HashMap<String, Arc<ServerConfig>>>,
}

fn failed(_: impl std::error::Error) -> io::Error {
	io::ErrorKind::InvalidData.into()
}

fn parameters(names: Vec<String>, name: &str) -> io::Result<CertificateParams> {
	let mut out = CertificateParams::new(names).map_err(failed)?;
	out.distinguished_name = rcgen::DistinguishedName::new();
	out.distinguished_name.push(DnType::CommonName, name);
	let now = SystemTime::now();
	// A clock that was put back a little doesn't make it not valid yet.
	out.not_before = (now - DAY).into();
	out.not_after = (now + 365 * DAY).into();
	Ok(out)
}

impl Authority {
	pub(super) fn new() -> io::Result<Self> {
		let mut own = parameters(Vec::new(), "Astreo, for one task")?;
		own.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
		own.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
		let key = KeyPair::generate().map_err(failed)?;
		Ok(Self {
			issuer: CertifiedIssuer::self_signed(own, key).map_err(failed)?,
			made: Mutex::default(),
		})
	}

	pub(super) fn certificate(&self) -> &CertificateDer<'static> {
		self.issuer.der()
	}

	/// How to answer as `host`, in the protocol that the host itself chose.
	pub(super) fn answers_as(
		&self,
		host: &str,
		protocol: Option<&[u8]>,
	) -> io::Result<Arc<ServerConfig>> {
		let mut made = self.made.lock().unwrap_or_else(PoisonError::into_inner);
		let config = match made.get(host) {
			Some(config) => config.clone(),
			None => {
				let config = Arc::new(self.make(host)?);
				made.insert(host.to_owned(), config.clone());
				config
			}
		};
		let mut config = ServerConfig::clone(&config);
		config.alpn_protocols = protocol.map(<[u8]>::to_vec).into_iter().collect();
		Ok(Arc::new(config))
	}

	fn make(&self, host: &str) -> io::Result<ServerConfig> {
		let mut leaf = parameters(vec![host.to_owned()], "Astreo")?;
		leaf.use_authority_key_identifier_extension = true;
		leaf.key_usages = vec![KeyUsagePurpose::DigitalSignature];
		leaf.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
		let key = KeyPair::generate().map_err(failed)?;
		let certificate = leaf.signed_by(&key, &self.issuer).map_err(failed)?;
		let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der()));
		ServerConfig::builder_with_provider(super::provider())
			.with_safe_default_protocol_versions()
			.map_err(failed)?
			.with_no_client_auth()
			.with_single_cert(vec![certificate.der().clone()], key)
			.map_err(failed)
	}
}
