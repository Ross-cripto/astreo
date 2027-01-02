//! One Astreo for one database: a second start asks the first to show its window, and ends.

use std::{
	fs,
	hash::{DefaultHasher, Hash, Hasher},
	io::{self, BufRead, BufReader, Read, Write},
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
/// What goes after it, until the end of the line, is what the second one was started with.
const OPEN: &[u8] = b"open ";
const SHOWN: &[u8] = b"ok\n";
/// Far more than an address of Astreo.
const LONGEST: u64 = 1024;
const PATIENCE: Duration = Duration::from_secs(2);

/// What a later start wants of the one that is open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asked {
	Show,
	/// An address that the system gave to Astreo.
	Open(String),
}

/// Where the one that has `database` open listens. A socket has a short longest path, so it is in
/// the folder of the person for passing things rather than next to the database.
fn address(database: &Path) -> PathBuf {
	socket(database, "")
}

/// Where the engine of `database` lets the windows of this computer in, when it has none.
pub fn windows(database: &Path) -> PathBuf {
	socket(database, "-serve")
}

fn socket(database: &Path, which: &str) -> PathBuf {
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
	folder.join(format!("astreo-{:016x}{which}.sock", hasher.finish()))
}

/// Asks the Astreo that has `database` open to show itself. False when there is none.
pub fn tell_the_other(database: &Path, asked: &Asked) -> bool {
	ask(&address(database), asked).is_ok()
}

/// Whether an Astreo with its window has `database`, without asking it for anything.
pub fn is_open(database: &Path) -> bool {
	UnixStream::connect(address(database)).is_ok()
}

fn ask(address: &Path, asked: &Asked) -> io::Result<()> {
	let mut other = UnixStream::connect(address)?;
	other.set_read_timeout(Some(PATIENCE))?;
	other.set_write_timeout(Some(PATIENCE))?;
	match asked {
		Asked::Show => other.write_all(SHOW)?,
		Asked::Open(what) => other.write_all(&[OPEN, what.as_bytes(), b"\n"].concat())?,
	}
	let mut answer = [0; SHOWN.len()];
	other.read_exact(&mut answer)
}

/// Hears those who start later. Only for who has `database` open: it takes the place of any
/// socket left there.
pub fn listen(database: &Path) -> io::Result<Receiver<Asked>> {
	listen_at(&address(database))
}

fn listen_at(address: &Path) -> io::Result<Receiver<Asked>> {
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
				let Ok(Some(said)) = hear(&mut other) else {
					continue;
				};
				if asked.try_send(said).is_err() {
					return;
				}
				other.write_all(SHOWN).ok();
			}
		})?;
	Ok(asks)
}

fn hear(other: &mut UnixStream) -> io::Result<Option<Asked>> {
	other.set_read_timeout(Some(PATIENCE))?;
	let mut said = [0; SHOW.len()];
	other.read_exact(&mut said)?;
	if said == SHOW {
		return Ok(Some(Asked::Show));
	}
	if said != OPEN {
		return Ok(None);
	}
	let mut what = String::new();
	BufReader::new(other.take(LONGEST)).read_line(&mut what)?;
	Ok(what.strip_suffix('\n').map(|what| Asked::Open(what.into())))
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_second_start_reaches_the_first() {
		let folder = tempfile::tempdir().unwrap();
		let address = folder.path().join("a.sock");
		let show = Asked::Show;
		assert!(ask(&address, &show).is_err(), "there is nobody yet");
		// What a process that died leaves behind is not in the way.
		drop(UnixListener::bind(&address).unwrap());
		assert!(ask(&address, &show).is_err());
		let asks = listen_at(&address).unwrap();
		let open = Asked::Open("astreo://192.168.1.20:46916/482-916".into());
		for asked in [show, open] {
			ask(&address, &asked).unwrap();
			assert_eq!(asks.try_recv(), Ok(asked));
		}
	}

	#[test]
	fn each_database_has_its_own_address() {
		let one = address(Path::new("/a/astreo.db"));
		assert_ne!(one, address(Path::new("/b/astreo.db")));
		assert_eq!(one, address(Path::new("/a/astreo.db")));
	}
}
