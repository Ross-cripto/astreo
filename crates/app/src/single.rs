//! One Astreo for one database: a second start asks the first to show its window, and ends.

use std::{
	fs,
	hash::{DefaultHasher, Hash, Hasher},
	io::{self, Read, Write},
	os::unix::{
		fs::PermissionsExt,
		net::{UnixListener, UnixStream},
	},
	path::{Path, PathBuf},
	thread,
	time::Duration,
};

use async_channel::Receiver;

const SHOW: &[u8] = b"show\n";
const SHOWN: &[u8] = b"ok\n";
const PATIENCE: Duration = Duration::from_secs(2);

/// Where the one that has `database` open listens. A socket has a short longest path, so it is in
/// the folder of the person for passing things rather than next to the database.
fn address(database: &Path) -> PathBuf {
	let passing = if cfg!(target_os = "macos") {
		"TMPDIR"
	} else {
		"XDG_RUNTIME_DIR"
	};
	let folder = std::env::var_os(passing)
		.map(PathBuf::from)
		.filter(|folder| folder.is_absolute())
		.or_else(|| database.parent().map(Path::to_owned))
		.unwrap_or_default();
	let mut hasher = DefaultHasher::new();
	database.hash(&mut hasher);
	folder.join(format!("astreo-{:016x}.sock", hasher.finish()))
}

/// Asks the Astreo that has `database` open to show itself. False when there is none.
pub fn show_the_other(database: &Path) -> bool {
	ask(&address(database)).is_ok()
}

fn ask(address: &Path) -> io::Result<()> {
	let mut other = UnixStream::connect(address)?;
	other.set_read_timeout(Some(PATIENCE))?;
	other.set_write_timeout(Some(PATIENCE))?;
	other.write_all(SHOW)?;
	let mut answer = [0; SHOWN.len()];
	other.read_exact(&mut answer)
}

/// Hears those who start later. Only for who has `database` open: it takes the place of any
/// socket left there.
pub fn listen(database: &Path) -> io::Result<Receiver<()>> {
	listen_at(&address(database))
}

fn listen_at(address: &Path) -> io::Result<Receiver<()>> {
	match fs::remove_file(address) {
		Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
		_ => {}
	}
	let listener = UnixListener::bind(address)?;
	fs::set_permissions(address, fs::Permissions::from_mode(0o600))?;
	let (asked, asks) = async_channel::unbounded();
	thread::Builder::new()
		.name("second-start".into())
		.spawn(move || {
			for mut other in listener.incoming().flatten() {
				let mut said = [0; SHOW.len()];
				let heard = other
					.set_read_timeout(Some(PATIENCE))
					.and_then(|()| other.read_exact(&mut said));
				if heard.is_ok() && said == SHOW {
					if asked.try_send(()).is_err() {
						return;
					}
					other.write_all(SHOWN).ok();
				}
			}
		})?;
	Ok(asks)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_second_start_reaches_the_first() {
		let folder = tempfile::tempdir().unwrap();
		let address = folder.path().join("a.sock");
		assert!(ask(&address).is_err(), "there is nobody yet");
		// What a process that died leaves behind is not in the way.
		drop(UnixListener::bind(&address).unwrap());
		assert!(ask(&address).is_err());
		let asks = listen_at(&address).unwrap();
		ask(&address).unwrap();
		assert_eq!(asks.try_recv(), Ok(()));
	}

	#[test]
	fn each_database_has_its_own_address() {
		let one = address(Path::new("/a/astreo.db"));
		assert_ne!(one, address(Path::new("/b/astreo.db")));
		assert_eq!(one, address(Path::new("/a/astreo.db")));
	}
}
