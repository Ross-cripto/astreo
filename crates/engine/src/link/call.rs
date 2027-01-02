//! How a device gets to the computer that has the projects.

use std::{fs, io, net::SocketAddr, path::Path, time::Duration};

use serde::{Deserialize, Serialize};
use tokio::{io::AsyncWriteExt, net::TcpStream, task::JoinSet, time::timeout};
use tokio_rustls::{TlsConnector, client::TlsStream, rustls::pki_types::ServerName};

use super::{
	door::knock,
	identity::{Identity, Print},
	pair::{self, Between, Guest, Host, Invitation, PairError},
	tls,
};
use crate::{Readers, replace};

const SOON: Duration = Duration::from_secs(8);
const FILE: &str = "home.json";

/// The computer that has the projects this one works with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Home {
	pub name: String,
	pub(super) print: Print,
	/// Where it has been found, the last one first.
	pub(crate) addresses: Vec<SocketAddr>,
	knock: Knock,
}

/// What shows that this device is a paired one. It is a secret.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Knock([u8; 32]);

impl std::fmt::Debug for Knock {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str("Knock")
	}
}

impl Home {
	/// The one kept in `folder`, if this computer works with another.
	pub fn read(folder: &Path) -> io::Result<Option<Self>> {
		match fs::read(folder.join(FILE)) {
			Ok(text) => Ok(Some(serde_json::from_slice(&text)?)),
			Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
			Err(error) => Err(error),
		}
	}

	/// That address is the first one that is tried the next time.
	pub(super) fn found_at(&mut self, address: SocketAddr) {
		self.addresses.retain(|known| *known != address);
		self.addresses.insert(0, address);
	}

	pub(crate) fn write(&self, folder: &Path) -> io::Result<()> {
		let bytes = serde_json::to_vec(self)?;
		replace(&folder.join(FILE), &bytes, Readers::Private)
	}

	/// This computer works with its own projects again.
	pub fn forget(folder: &Path) -> io::Result<()> {
		match fs::remove_file(folder.join(FILE)) {
			Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
			_ => Ok(()),
		}
	}
}

/// Why a device did not get in with a code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairFailure {
	/// Nobody answers at that address.
	Away,
	/// It isn't waiting for a device, or it isn't the computer of the command.
	NotWaiting,
	NotTheCode,
	/// It was said there that this one doesn't come in, or nobody said that it does.
	NotLetIn,
	/// This computer can't keep what it needs to come back.
	Disk,
}

/// Why there is no connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Missing {
	Away,
	/// Who is there hung up, which is all it says to who is not one of its devices.
	HungUp,
}

/// Makes this computer a device of the one of the invitation, and remembers it in `folder`, which is
/// the one of Astreo. It waits for the other, and for its person, until nobody holds the other end of
/// `wanted`.
pub fn join(
	folder: &Path,
	invitation: &Invitation,
	wanted: &async_channel::Receiver<()>,
) -> Result<Home, PairFailure> {
	let opened = fs::create_dir_all(folder).and_then(|()| Identity::open(folder));
	let me = opened.map_err(|_| PairFailure::Disk)?;
	let runtime = tokio::runtime::Builder::new_current_thread()
		.enable_all()
		.build()
		.map_err(|_| PairFailure::Disk)?;
	let name = crate::computer::name();
	let home = runtime.block_on(async {
		tokio::select! {
			home = pair(&me, &name, invitation) => home,
			// Nobody hears this.
			_ = wanted.recv() => Err(PairFailure::NotLetIn),
		}
	})?;
	home.write(folder).map_err(|_| PairFailure::Disk)?;
	Ok(home)
}

pub(super) async fn pair(
	me: &Identity,
	name: &str,
	invitation: &Invitation,
) -> Result<Home, PairFailure> {
	let connecting = TcpStream::connect(invitation.address);
	let stream = match timeout(SOON, connecting).await {
		Ok(Ok(stream)) => stream,
		_ => return Err(PairFailure::Away),
	};
	stream.set_nodelay(true).ok();
	let meeting = async {
		let computer = invitation.copied.map(|(computer, _)| computer);
		let mut stream = secure(me, computer, tls::PAIR, stream)
			.await
			.map_err(|_| PairFailure::NotWaiting)?;
		let between = between(&stream, me.print()).ok_or(PairFailure::NotWaiting)?;
		let shared = pair::ask(&mut stream, &between, invitation.code)
			.await
			.map_err(|error| match error {
				PairError::NotTheCode => PairFailure::NotTheCode,
				PairError::Lost => PairFailure::NotWaiting,
			})?;
		let guest = Guest {
			name: name.into(),
			pass: invitation.copied.map(|(_, pass)| pass),
		};
		let told = pair::tell(&mut stream, &guest).await;
		told.map_err(|_| PairFailure::Away)?;
		Ok((stream, between.computer, shared.knock))
	};
	let met = timeout(SOON, meeting).await;
	let (mut stream, print, knock) = met.unwrap_or(Err(PairFailure::Away))?;
	// The person may have to go there to say yes.
	let host = timeout(pair::LASTS + SOON, pair::hear::<Host>(&mut stream)).await;
	let Ok(Ok(host)) = host else {
		return Err(PairFailure::NotLetIn);
	};
	let others = host.addresses.into_iter();
	let others = others.filter(|at| *at != invitation.address);
	Ok(Home {
		name: host.name,
		print,
		addresses: [invitation.address].into_iter().chain(others).collect(),
		knock: Knock(knock),
	})
}

/// Gets to the computer by whichever of its addresses answers first, and says which.
pub(super) async fn reach(
	me: &std::sync::Arc<Identity>,
	home: &Home,
) -> Result<(TlsStream<TcpStream>, SocketAddr), Missing> {
	let mut ways = JoinSet::new();
	for address in home.addresses.clone() {
		let (me, print, key) = (me.clone(), home.print, home.knock.0);
		ways.spawn(async move {
			let connecting = TcpStream::connect(address);
			let Ok(Ok(mut stream)) = timeout(SOON, connecting).await else {
				return Err(Missing::Away);
			};
			stream.set_nodelay(true).ok();
			let entering = async {
				stream.write_all(&knock(&key)).await?;
				secure(&me, Some(print), tls::LINK, stream).await
			};
			match timeout(SOON, entering).await {
				Ok(Ok(stream)) => Ok((stream, address)),
				Ok(Err(_)) => Err(Missing::HungUp),
				Err(_) => Err(Missing::Away),
			}
		});
	}
	let mut why = Missing::Away;
	while let Some(way) = ways.join_next().await {
		match way {
			Ok(Ok(found)) => return Ok(found),
			Ok(Err(Missing::HungUp)) => why = Missing::HungUp,
			_ => {}
		}
	}
	Err(why)
}

async fn secure(
	me: &Identity,
	who: Option<Print>,
	inside: &[u8],
	stream: TcpStream,
) -> io::Result<TlsStream<TcpStream>> {
	let address = stream.peer_addr()?.ip();
	let config = tls::to_go(me, who, inside);
	TlsConnector::from(config)
		.connect(ServerName::IpAddress(address.into()), stream)
		.await
}

fn between(stream: &TlsStream<TcpStream>, device: Print) -> Option<Between> {
	let (_, connection) = stream.get_ref();
	Some(Between {
		connection: connection
			.export_keying_material([0; 32], b"EXPORTER-astreo-pair", None)
			.ok()?,
		computer: Print::of(connection.peer_certificates()?.first()?)?,
		device,
	})
}
