//! Against a server of this computer, with a key made for each test and thrown away.

use std::{
	fs,
	io::{BufRead, BufReader, Cursor, Write},
	net::TcpListener,
	os::unix::fs::PermissionsExt,
	path::{Path, PathBuf},
	process::Command,
	sync::{Arc, Mutex},
	thread,
};

use minisign::{KeyAlgorithm, KeyPair};

use super::*;
use crate::engine::Update;

/// Serves the files of a folder, and remembers what was asked.
fn serve(folder: PathBuf) -> (String, Arc<Mutex<Vec<String>>>) {
	let listener = TcpListener::bind("127.0.0.1:0").unwrap();
	let from = format!("http://{}", listener.local_addr().unwrap());
	let asked = Arc::new(Mutex::new(Vec::new()));
	let heard = asked.clone();
	thread::spawn(move || {
		for mut stream in listener.incoming().flatten() {
			let mut reader = BufReader::new(stream.try_clone().unwrap());
			let mut request = String::new();
			loop {
				let mut line = String::new();
				if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
					break;
				}
				request.push_str(&line);
			}
			let path = request.split(' ').nth(1).unwrap_or("/").to_owned();
			heard.lock().unwrap().push(request);
			let (status, body) = match fs::read(folder.join(path.trim_start_matches('/'))) {
				Ok(body) => ("200 OK", body),
				Err(_) => ("404 Not Found", Vec::new()),
			};
			let head = format!(
				"HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
				body.len()
			);
			stream.write_all(head.as_bytes()).ok();
			stream.write_all(&body).ok();
		}
	});
	(from, asked)
}

struct Release {
	_root: tempfile::TempDir,
	server: PathBuf,
	releases: Releases,
	asked: Arc<Mutex<Vec<String>>>,
	program: PathBuf,
	keys: KeyPair,
}

impl Release {
	/// A Linux tarball's program, installed at version 1.0.0, and a server with nothing yet.
	fn new() -> Self {
		let root = tempfile::tempdir().unwrap();
		let server = root.path().join("server");
		let installed = root.path().join("installed");
		fs::create_dir_all(&server).unwrap();
		fs::create_dir_all(&installed).unwrap();
		let program = installed.join("astreo");
		fs::write(&program, "old").unwrap();
		let keys = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
		let (from, asked) = serve(server.clone());
		let releases = Releases {
			from,
			key: keys.pk.to_base64(),
			current: "1.0.0".into(),
			installed: Installed::Program(program.clone()),
		};
		Self {
			_root: root,
			server,
			releases,
			asked,
			program,
			keys,
		}
	}

	/// Publishes `version`, with `inside` as the files of its archive.
	fn publish(&self, version: &str, inside: &[(&str, &str)]) -> PathBuf {
		let made = tempfile::tempdir().unwrap();
		for (path, content) in inside {
			let path = made.path().join(path);
			fs::create_dir_all(path.parent().unwrap()).unwrap();
			fs::write(path, content).unwrap();
		}
		let folder = self.server.join(format!("download/v{version}"));
		fs::create_dir_all(&folder).unwrap();
		let archive = folder.join("astreo.tar.gz");
		let top = inside[0].0.split('/').next().unwrap();
		let mut tar = Command::new("tar");
		tar.arg("-czf")
			.arg(&archive)
			.arg("-C")
			.arg(made.path())
			.arg(top);
		assert!(tar.status().unwrap().success());
		let manifest = format!(
			r#"{{"version":"{version}","files":{{"{}":{{"name":"astreo.tar.gz","sha256":"{}","size":{}}}}}}}"#,
			platform(),
			fetch::sha256(&archive).unwrap(),
			fs::metadata(&archive).unwrap().len(),
		);
		self.sign(&manifest, &self.keys);
		archive
	}

	fn sign(&self, manifest: &str, keys: &KeyPair) {
		let latest = self.server.join("latest/download");
		fs::create_dir_all(&latest).unwrap();
		let signature = minisign::sign(None, &keys.sk, Cursor::new(manifest), None, None).unwrap();
		fs::write(latest.join("latest.json"), manifest).unwrap();
		fs::write(latest.join("latest.json.minisig"), signature.into_string()).unwrap();
	}

	fn now(&self) -> String {
		fs::read_to_string(&self.program).unwrap()
	}

	fn left_behind(&self) -> usize {
		fs::read_dir(self.program.parent().unwrap())
			.unwrap()
			.count()
			- 1
	}
}

/// What the watch does once it is to bring the newest.
fn update(releases: &Releases) -> Result<Option<String>, ReleaseError> {
	newest(releases)?
		.map(|found| install_found(releases, found))
		.transpose()
}

#[test]
fn a_newer_signed_release_takes_the_place_of_the_program() {
	let release = Release::new();
	release.publish("1.2.0", &[("astreo/astreo", "new")]);
	assert_eq!(update(&release.releases), Ok(Some("1.2.0".into())));
	assert_eq!(release.now(), "new");
	assert_eq!(release.left_behind(), 0);
	// Nothing about who asks goes with the requests.
	for request in release.asked.lock().unwrap().iter() {
		assert!(request.starts_with("GET /"), "{request}");
		assert!(!request.contains('?'), "{request}");
		assert!(request.contains("User-Agent: Astreo\r\n"), "{request}");
		assert!(!request.to_lowercase().contains("cookie"), "{request}");
	}
}

#[test]
fn nothing_older_or_the_same_is_taken() {
	let release = Release::new();
	for version in ["1.0.0", "0.9.9"] {
		release.publish(version, &[("astreo/astreo", "new")]);
		assert_eq!(update(&release.releases), Ok(None));
		assert_eq!(release.now(), "old");
	}
}

#[test]
fn what_another_put_there_is_not_changed_for_an_older_one() {
	let release = Release::new();
	// The install script, or a window beside, brought it while 1.0.0 went on running.
	let newer = "#!/bin/sh\necho 1.10.0\n";
	fs::write(&release.program, newer).unwrap();
	fs::set_permissions(&release.program, fs::Permissions::from_mode(0o755)).unwrap();
	for version in ["1.9.0", "1.10.0"] {
		release.publish(version, &[("astreo/astreo", "new")]);
		assert_eq!(update(&release.releases), Ok(Some("1.10.0".into())));
		assert_eq!(release.now(), newer);
	}
	release.publish("1.11.0", &[("astreo/astreo", "new")]);
	assert_eq!(update(&release.releases), Ok(Some("1.11.0".into())));
	assert_eq!(release.now(), "new");
}

#[test]
fn what_goes_with_the_program_changes_with_it() {
	let release = Release::new();
	let script = release.program.with_file_name("install.sh");
	fs::write(&script, "old").unwrap();
	let inside = [("astreo/astreo", "new"), ("astreo/install.sh", "new")];
	release.publish("2.0.0", &inside);
	assert_eq!(update(&release.releases), Ok(Some("2.0.0".into())));
	assert_eq!(fs::read_to_string(script).unwrap(), "new");
}

#[test]
fn what_our_key_did_not_sign_is_not_run() {
	let release = Release::new();
	release.publish("2.0.0", &[("astreo/astreo", "new")]);
	let manifest = fs::read_to_string(release.server.join("latest/download/latest.json")).unwrap();

	let other = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
	release.sign(&manifest, &other);
	assert_eq!(update(&release.releases), Err(ReleaseError::NotSigned));

	// Signed, and then changed.
	release.sign(&manifest, &release.keys);
	let altered = manifest.replace("2.0.0", "3.0.0");
	fs::write(release.server.join("latest/download/latest.json"), altered).unwrap();
	assert_eq!(update(&release.releases), Err(ReleaseError::NotSigned));

	fs::remove_file(release.server.join("latest/download/latest.json.minisig")).unwrap();
	assert_eq!(update(&release.releases), Err(ReleaseError::Unreachable));
	assert_eq!(release.now(), "old");
}

#[test]
fn a_file_that_is_not_the_signed_one_is_thrown_away() {
	let release = Release::new();
	let archive = release.publish("2.0.0", &[("astreo/astreo", "new")]);
	let mut bytes = fs::read(&archive).unwrap();
	let last = bytes.len() - 1;
	bytes[last] ^= 1;
	fs::write(&archive, bytes).unwrap();
	assert_eq!(update(&release.releases), Err(ReleaseError::Altered));
	assert_eq!(release.now(), "old");
	assert_eq!(release.left_behind(), 0);
}

#[test]
fn an_archive_without_the_program_changes_nothing() {
	let release = Release::new();
	release.publish("2.0.0", &[("astreo/readme", "new")]);
	assert_eq!(update(&release.releases), Err(ReleaseError::Unexpected));
	assert_eq!(release.now(), "old");
	assert_eq!(release.left_behind(), 0);
}

#[cfg(target_os = "macos")]
#[test]
fn a_bundle_is_swapped_whole() {
	let release = Release::new();
	let bundle = release.program.with_file_name("Astreo.app");
	for (path, content) in [
		("Contents/MacOS/astreo", "old"),
		("Contents/Resources/gone", "old"),
	] {
		let path = bundle.join(path);
		fs::create_dir_all(path.parent().unwrap()).unwrap();
		fs::write(path, content).unwrap();
	}
	release.publish("2.0.0", &[("Astreo.app/Contents/MacOS/astreo", "new")]);
	let mut releases = release.releases.clone();
	releases.installed = Installed::App(bundle.clone());
	assert_eq!(update(&releases), Ok(Some("2.0.0".into())));
	let program = bundle.join("Contents/MacOS/astreo");
	assert_eq!(fs::read_to_string(program).unwrap(), "new");
	assert!(!bundle.join("Contents/Resources/gone").exists());
	assert!(!releases.installed.staging().exists());
}

#[test]
fn only_a_copy_the_person_installed_updates_itself() {
	let root = tempfile::tempdir().unwrap();
	let at = |path: &str| {
		let path = root.path().join(path);
		fs::create_dir_all(path.parent().unwrap()).unwrap();
		fs::write(&path, "").unwrap();
		path
	};
	if cfg!(target_os = "macos") {
		let program = at("Astreo.app/Contents/MacOS/astreo");
		assert_eq!(installed_at(&program), None, "not a bundle yet");
		at("Astreo.app/Contents/Info.plist");
		let bundle = root.path().join("Astreo.app");
		assert_eq!(installed_at(&program), Some(Installed::App(bundle)));
		assert_eq!(installed_at(&at("target/release/astreo")), None);
		let image = Path::new("/Volumes/Astreo/Astreo.app/Contents/MacOS/astreo");
		assert_eq!(installed_at(image), None);
	} else {
		let packaged = at("usr/bin/astreo");
		assert_eq!(installed_at(&packaged), None);
		let own = at("lib/astreo/astreo");
		at("lib/astreo/self-update");
		assert_eq!(installed_at(&own), Some(Installed::Program(own.clone())));
	}
}

#[test]
fn versions_are_three_numbers() {
	assert!(numbers("1.10.0") > numbers("1.9.9"));
	for not in ["1.2", "1.2.3.4", "1.2.x", "v1.2.3", ""] {
		assert_eq!(numbers(not), None, "{not}");
	}
}

#[test]
fn with_updating_alone_off_a_newer_one_is_only_said_until_asked() {
	let release = Release::new();
	release.publish("2.0.0", &[("astreo/astreo", "new")]);
	let (tell, told) = std::sync::mpsc::channel();
	let orders = release
		.releases
		.clone()
		.watch(Some(false), move |update| tell.send(update).is_ok());
	let next = || told.recv_timeout(Duration::from_secs(30)).unwrap();
	let newer = |update: Option<Update>| match update {
		Some(Update::Newer(newer)) => (newer.version.to_string(), newer.fetch),
		update => panic!("{update:?}"),
	};
	assert_eq!(newer(next()), ("2.0.0".into(), Fetch::Waits));
	assert_eq!(release.now(), "old");
	let asked = release.asked.lock().unwrap().clone();
	assert!(!asked.iter().any(|it| it.contains(".tar.gz")), "{asked:?}");

	orders.send(Order::Alone(false)).unwrap();
	orders.send(Order::Now).unwrap();
	assert_eq!(newer(next()), ("2.0.0".into(), Fetch::Comes));
	assert!(matches!(next(), Some(Update::Release(version)) if &*version == "2.0.0"));
	assert_eq!(release.now(), "new");
}

#[test]
fn turning_updating_alone_on_brings_what_waited() {
	let release = Release::new();
	release.publish("2.0.0", &[("astreo/astreo", "new")]);
	let (tell, told) = std::sync::mpsc::channel();
	let orders = release
		.releases
		.clone()
		.watch(Some(false), move |update| tell.send(update).is_ok());
	let next = || told.recv_timeout(Duration::from_secs(30)).unwrap();
	assert!(matches!(next(), Some(Update::Newer(_))));
	orders.send(Order::Alone(true)).unwrap();
	assert!(matches!(next(), Some(Update::Newer(newer)) if newer.fetch == Fetch::Comes));
	assert!(matches!(next(), Some(Update::Release(_))));
	assert_eq!(release.now(), "new");
}

// Only where the script installs, and with its tools.
#[cfg(target_os = "linux")]
mod installer;
