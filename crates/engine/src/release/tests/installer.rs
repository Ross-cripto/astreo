//! The one-line install, run as it is published, against a release of this computer and a home
//! that is thrown away. What it asks of the system (systemd, bubblewrap) is stood in for.

use std::process::{Command, Output, Stdio};

use super::*;

const SCRIPT: &str = include_str!("../../../../../packaging/install.sh");
const MANIFEST: &str = include_str!("../../../../../packaging/manifest.py");
const OF_THE_TARBALL: &str = include_str!("../../../../../packaging/linux/install.sh");

fn program_of(version: &str) -> String {
	format!(
		"#!/bin/sh\n[ \"$1\" = --version ] && {{ echo {version}; exit 0; }}\necho \"$*\" >>\"$HOME/ran\"\n"
	)
}

fn write(path: &Path, content: &str, mode: u32) {
	fs::create_dir_all(path.parent().unwrap()).unwrap();
	fs::write(path, content).unwrap();
	fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

struct Computer {
	root: tempfile::TempDir,
	server: PathBuf,
	from: String,
	asked: Arc<Mutex<Vec<String>>>,
	keys: KeyPair,
}

impl Computer {
	fn new() -> Self {
		let root = tempfile::tempdir().unwrap();
		let server = root.path().join("server");
		fs::create_dir_all(&server).unwrap();
		fs::create_dir_all(root.path().join("home")).unwrap();
		// What `systemctl` is told is noted down, and there is a bubblewrap that works.
		for (name, content) in [
			("systemctl", "echo \"$*\" >>\"$HOME/systemctl\""),
			("loginctl", "echo Linger=yes"),
			("bwrap", "true"),
		] {
			let script = format!("#!/bin/sh\n{content}\n");
			write(&root.path().join("bin").join(name), &script, 0o755);
		}
		let (from, asked) = serve(server.clone());
		let keys = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
		Self {
			root,
			server,
			from,
			asked,
			keys,
		}
	}

	/// Publishes `version` as the release workflow does: a tarball for each platform, what
	/// `manifest.py` says of them and its signature.
	fn publish(&self, version: &str) {
		let made = tempfile::tempdir().unwrap();
		let top = made.path().join("astreo");
		write(&top.join("astreo"), &program_of(version), 0o755);
		write(&top.join("install.sh"), OF_THE_TARBALL, 0o755);
		for file in [
			"LICENSE",
			"notices.txt",
			"bwrap.apparmor",
			"share/applications/astreo.desktop",
			"share/metainfo/astreo.metainfo.xml",
			"share/icons/hicolor/16x16/apps/astreo.png",
		] {
			write(&top.join(file), "Exec=astreo %u\n", 0o644);
		}
		let folder = self.server.join(format!("download/v{version}"));
		fs::create_dir_all(&folder).unwrap();
		let first = folder.join(format!("astreo-{version}-linux-x86_64.tar.gz"));
		let mut tar = Command::new("tar");
		tar.arg("-czf").arg(&first).arg("-C").arg(made.path());
		assert!(tar.arg("astreo").status().unwrap().success());
		for other in [
			format!("astreo-{version}-linux-aarch64.tar.gz"),
			format!("Astreo-{version}-macos-aarch64.app.tar.gz"),
			format!("Astreo-{version}-macos-x86_64.app.tar.gz"),
		] {
			fs::copy(&first, folder.join(other)).unwrap();
		}
		let script = self.root.path().join("manifest.py");
		fs::write(&script, MANIFEST).unwrap();
		let mut manifest = Command::new("python3");
		manifest.arg("-I").arg(script).arg(version).arg(&folder);
		assert!(manifest.status().unwrap().success());
		let manifest = fs::read_to_string(folder.join("latest.json")).unwrap();
		let latest = self.server.join("latest/download");
		fs::create_dir_all(&latest).unwrap();
		let signature =
			minisign::sign(None, &self.keys.sk, Cursor::new(&manifest), None, None).unwrap();
		fs::write(latest.join("latest.json"), manifest).unwrap();
		fs::write(latest.join("latest.json.minisig"), signature.into_string()).unwrap();
	}

	/// The script as the release writes it, with the key in it.
	fn published(&self) -> String {
		let filled = SCRIPT.replace(
			"KEY='@KEY@'",
			&format!("KEY='{}'", self.keys.pk.to_base64()),
		);
		assert_ne!(filled, SCRIPT);
		filled
	}

	/// As `curl … | sh`: the script comes by the standard input.
	fn run(&self, script: &str, arguments: &[&str]) -> Output {
		let path = format!(
			"{}:{}",
			self.root.path().join("bin").display(),
			std::env::var("PATH").unwrap()
		);
		let mut sh = Command::new("sh")
			.arg("-s")
			.arg("--")
			.args(arguments)
			.env_clear()
			.env("PATH", path)
			.env("HOME", self.home())
			.env("ASTREO_RELEASES", &self.from)
			.stdin(Stdio::piped())
			.stdout(Stdio::piped())
			.stderr(Stdio::piped())
			.spawn()
			.unwrap();
		sh.stdin.take().unwrap().write_all(script.as_bytes()).ok();
		sh.wait_with_output().unwrap()
	}

	fn home(&self) -> PathBuf {
		self.root.path().join("home")
	}

	fn installed(&self) -> Option<String> {
		fs::read_to_string(self.home().join(".local/lib/astreo/astreo")).ok()
	}

	fn noted(&self, name: &str) -> String {
		fs::read_to_string(self.home().join(name)).unwrap_or_default()
	}

	fn downloads(&self) -> usize {
		let asked = self.asked.lock().unwrap();
		asked.iter().filter(|it| it.contains(".tar.gz")).count()
	}

	/// Nothing is left beside where it goes.
	fn leftovers(&self) -> usize {
		let lib = fs::read_dir(self.home().join(".local/lib"));
		lib.map_or(0, |lib| {
			lib.flatten()
				.filter(|entry| entry.file_name() != "astreo")
				.count()
		})
	}
}

fn said(output: &Output) -> String {
	String::from_utf8([&output.stdout[..], &output.stderr].concat()).unwrap()
}

#[test]
fn it_installs_serves_updates_and_is_taken_away() {
	let computer = Computer::new();
	computer.publish("1.2.0");
	let done = computer.run(&computer.published(), &[]);
	assert!(done.status.success(), "{}", said(&done));
	assert_eq!(computer.installed(), Some(program_of("1.2.0")));
	assert_eq!(computer.noted("ran"), "--serve --set-up\n--serve --add\n");
	let told = computer.noted("systemctl");
	assert!(told.ends_with("--user daemon-reload\n--user start astreo.service\n"));
	assert_eq!(computer.leftovers(), 0);

	// The same version is not brought again; a newer one is, and an older one never.
	assert!(computer.run(&computer.published(), &[]).status.success());
	assert_eq!(computer.downloads(), 1);
	computer.publish("1.10.0");
	assert!(computer.run(&computer.published(), &[]).status.success());
	assert_eq!(computer.installed(), Some(program_of("1.10.0")));
	computer.publish("1.9.0");
	assert!(computer.run(&computer.published(), &[]).status.success());
	assert_eq!(computer.installed(), Some(program_of("1.10.0")));

	// The unit that the program writes names it between quotes.
	let program = computer.home().join(".local/lib/astreo/astreo");
	let unit = computer.home().join(".config/systemd/user/astreo.service");
	let content = format!("ExecStart=\"{}\" --serve\n", program.display());
	write(&unit, &content, 0o644);
	let removed = computer.run(&computer.published(), &["--remove"]);
	assert!(removed.status.success(), "{}", said(&removed));
	assert!(computer.installed().is_none() && !unit.exists());
	assert!(
		computer
			.noted("systemctl")
			.contains("--user stop astreo.service")
	);
}

#[test]
fn it_waits_for_an_update_that_is_at_it() {
	let computer = Computer::new();
	computer.publish("1.2.0");
	assert!(computer.run(&computer.published(), &[]).status.success());
	computer.publish("1.3.0");
	let program = computer.home().join(".local/lib/astreo/astreo");
	let releases = Releases {
		from: computer.from.clone(),
		key: computer.keys.pk.to_base64(),
		current: "1.2.0".into(),
		installed: Installed::Program(program.clone()),
	};
	let at_it = alone(&releases).unwrap();
	thread::scope(|scope| {
		let script = scope.spawn(|| computer.run(&computer.published(), &[]));
		// Time for it to get there; it has nothing else to wait for.
		thread::sleep(Duration::from_secs(2));
		assert!(!script.is_finished());
		write(&program, &program_of("1.4.0"), 0o755);
		drop(at_it);
		assert!(script.join().unwrap().status.success());
	});
	assert_eq!(computer.installed(), Some(program_of("1.4.0")));
}

#[test]
fn nothing_that_was_not_signed_is_installed() {
	let computer = Computer::new();
	computer.publish("1.2.0");
	let latest = computer.server.join("latest/download/latest.json");
	let manifest = fs::read_to_string(&latest).unwrap();
	fs::write(&latest, manifest.replace("1.2.0", "9.2.0")).unwrap();
	let refused = computer.run(&computer.published(), &[]);
	assert!(!refused.status.success(), "{}", said(&refused));
	assert!(said(&refused).contains("not signed"), "{}", said(&refused));

	// Signed by another key.
	fs::write(&latest, manifest).unwrap();
	let other = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
	let stranger = SCRIPT.replace("KEY='@KEY@'", &format!("KEY='{}'", other.pk.to_base64()));
	let refused = computer.run(&stranger, &[]);
	assert!(said(&refused).contains("not signed"), "{}", said(&refused));

	// The tarball is not the one that the signed file speaks of.
	let tarball = computer
		.server
		.join("download/v1.2.0/astreo-1.2.0-linux-x86_64.tar.gz");
	let mut bytes = fs::read(&tarball).unwrap();
	*bytes.last_mut().unwrap() ^= 1;
	fs::write(&tarball, bytes).unwrap();
	let refused = computer.run(&computer.published(), &[]);
	assert!(
		said(&refused).contains("not the file"),
		"{}",
		said(&refused)
	);

	assert!(computer.installed().is_none());
	assert_eq!(computer.noted("ran"), "");
	assert_eq!(computer.leftovers(), 0);
}

#[test]
fn without_its_key_or_cut_short_it_does_nothing() {
	let computer = Computer::new();
	computer.publish("1.2.0");
	let refused = computer.run(SCRIPT, &[]);
	assert!(!refused.status.success());
	assert!(said(&refused).contains("no key"), "{}", said(&refused));
	let script = computer.published();
	let last = script.rfind("\nmain \"$@\"").unwrap();
	for end in [last / 3, last / 2, last] {
		computer.run(&script[..end], &[]);
	}
	assert!(computer.asked.lock().unwrap().is_empty());
	assert!(computer.installed().is_none());
}
