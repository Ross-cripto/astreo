//! TLS between two computers that know each other by their keys, with nobody in between to vouch.

use std::sync::{Arc, LazyLock};

use tokio_rustls::rustls::{
	self, ClientConfig, DigitallySignedStruct, DistinguishedName, Error, ServerConfig,
	SignatureScheme,
	client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
	crypto::{CryptoProvider, verify_tls13_signature},
	pki_types::{CertificateDer, ServerName, UnixTime},
	server::danger::{ClientCertVerified, ClientCertVerifier},
	version::{TLS12, TLS13},
};

use super::identity::{Identity, Print};

/// What is spoken inside when a computer comes to pair.
pub(super) const PAIR: &[u8] = b"astreo-pair";
/// What is spoken inside by two that are paired.
pub(super) const LINK: &[u8] = b"astreo";

static PROVIDER: LazyLock<Arc<CryptoProvider>> = LazyLock::new(|| {
	#[expect(
		deprecated,
		reason = "what it lacks, keys against quantum computers, would be a second library for this"
	)]
	Arc::new(rustls::crypto::ring::default_provider())
});

/// Takes the computer with that key and no other. Without one, any that proves it has the key it
/// shows: who it is has to be found out inside.
#[derive(Debug)]
struct Known(Option<Print>);

impl Known {
	fn check(&self, certificate: &CertificateDer<'_>) -> Result<(), Error> {
		let print = Print::of(certificate);
		if print.is_some() && (self.0.is_none() || self.0 == print) {
			Ok(())
		} else {
			Err(Error::General("not the computer it was paired with".into()))
		}
	}
}

fn signed(
	message: &[u8],
	certificate: &CertificateDer<'_>,
	signature: &DigitallySignedStruct,
) -> Result<HandshakeSignatureValid, Error> {
	let known = &PROVIDER.signature_verification_algorithms;
	verify_tls13_signature(message, certificate, signature, known)
}

fn old() -> Error {
	Error::General("only TLS 1.3".into())
}

impl ServerCertVerifier for Known {
	fn verify_server_cert(
		&self,
		certificate: &CertificateDer<'_>,
		_: &[CertificateDer<'_>],
		_: &ServerName<'_>,
		_: &[u8],
		_: UnixTime,
	) -> Result<ServerCertVerified, Error> {
		self.check(certificate)
			.map(|()| ServerCertVerified::assertion())
	}

	fn verify_tls12_signature(
		&self,
		_: &[u8],
		_: &CertificateDer<'_>,
		_: &DigitallySignedStruct,
	) -> Result<HandshakeSignatureValid, Error> {
		Err(old())
	}

	fn verify_tls13_signature(
		&self,
		message: &[u8],
		certificate: &CertificateDer<'_>,
		signature: &DigitallySignedStruct,
	) -> Result<HandshakeSignatureValid, Error> {
		signed(message, certificate, signature)
	}

	fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
		PROVIDER
			.signature_verification_algorithms
			.supported_schemes()
	}
}

impl ClientCertVerifier for Known {
	fn root_hint_subjects(&self) -> &[DistinguishedName] {
		&[]
	}

	fn verify_client_cert(
		&self,
		certificate: &CertificateDer<'_>,
		_: &[CertificateDer<'_>],
		_: UnixTime,
	) -> Result<ClientCertVerified, Error> {
		self.check(certificate)
			.map(|()| ClientCertVerified::assertion())
	}

	fn verify_tls12_signature(
		&self,
		_: &[u8],
		_: &CertificateDer<'_>,
		_: &DigitallySignedStruct,
	) -> Result<HandshakeSignatureValid, Error> {
		Err(old())
	}

	fn verify_tls13_signature(
		&self,
		message: &[u8],
		certificate: &CertificateDer<'_>,
		signature: &DigitallySignedStruct,
	) -> Result<HandshakeSignatureValid, Error> {
		signed(message, certificate, signature)
	}

	fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
		PROVIDER
			.signature_verification_algorithms
			.supported_schemes()
	}
}

/// For a computer that comes: the one of that key, or any that comes to pair.
pub(super) fn to_computer(me: &Identity, who: Option<Print>) -> Arc<ServerConfig> {
	let mut config = ServerConfig::builder_with_provider(PROVIDER.clone())
		.with_protocol_versions(&[&TLS13])
		.expect("the provider has TLS 1.3")
		.with_client_cert_verifier(Arc::new(Known(who)))
		.with_single_cert(me.chain(), me.key())
		.expect("the certificate is of that key");
	config.alpn_protocols = vec![if who.is_some() { LINK } else { PAIR }.to_vec()];
	// Each connection proves again who it is.
	config.send_tls13_tickets = 0;
	Arc::new(config)
}

/// For the `curl` of the command, which knows this computer by its key. The one of an old system may
/// not have TLS 1.3.
pub(super) fn to_curl(me: &Identity) -> Arc<ServerConfig> {
	let config = ServerConfig::builder_with_provider(PROVIDER.clone())
		.with_protocol_versions(&[&TLS13, &TLS12])
		.expect("the provider has both")
		.with_no_client_auth()
		.with_single_cert(me.chain(), me.key())
		.expect("the certificate is of that key");
	Arc::new(config)
}

/// To go to the computer with that key. Only who comes to pair can do without it.
pub(super) fn to_go(me: &Identity, who: Option<Print>, inside: &[u8]) -> Arc<ClientConfig> {
	let mut config = ClientConfig::builder_with_provider(PROVIDER.clone())
		.with_protocol_versions(&[&TLS13])
		.expect("the provider has TLS 1.3")
		.dangerous()
		.with_custom_certificate_verifier(Arc::new(Known(who)))
		.with_client_auth_cert(me.chain(), me.key())
		.expect("the certificate is of that key");
	config.alpn_protocols = vec![inside.to_vec()];
	config.enable_sni = false;
	config.resumption = rustls::client::Resumption::disabled();
	Arc::new(config)
}
