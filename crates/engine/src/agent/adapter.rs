use std::{
	fs,
	io::{self, Read},
	path::{Path, PathBuf},
	process::Command,
	sync::{Mutex, PoisonError},
	time::Duration,
};

use base64::{Engine as _, prelude::BASE64_STANDARD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256, Sha512};

use super::find::{Installed, numbers, path_with, places, version};
use crate::{
	Agent,
	computer::{Apart, run},
};

/// The program between Astreo and an agent: it makes the agent speak the Agent Client Protocol.
///
/// It is a script of Node, downloaded once into the app's own folder. It starts the agent the
/// person has, with the person's own sign-in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Adapter {
	agent: Installed,
	node: PathBuf,
	folder: PathBuf,
	script: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdapterError {
	/// Nothing could be brought: there is no network, or no `curl`.
	NotDownloaded,
	/// What came is not what was expected, and it was thrown away.
	Altered,
	/// This computer has no Node, and there is none to download for it.
	NoNode,
	Disk(#[serde(with = "crate::link::kind")] io::ErrorKind),
}

impl Adapter {
	/// What to run. Inside a box, this is what the box runs.
	pub fn program(&self) -> &Path {
		&self.node
	}

	/// Puts the arguments and the environment in a command that runs [`Self::program`].
	pub fn fill(&self, command: &mut Command) {
		command.arg(&self.script);
		command.env(
			"PATH",
			path_with(
				[self.node.parent(), self.agent.program.parent()]
					.into_iter()
					.flatten(),
			),
		);
		match self.agent.agent {
			Agent::Codex => command.env("CODEX_PATH", &self.agent.program),
			_ => command
				.env("CLAUDE_CODE_EXECUTABLE", &self.agent.program)
				// Without it the thoughts come empty, and there is nothing to say while it thinks.
				.env("CLAUDE_CODE_THINKING_DISPLAY", "summarized")
				// Otherwise a `cd` holds for the next commands, and who judges them would look for
				// their files in another folder.
				.env("CLAUDE_BASH_MAINTAIN_PROJECT_WORKING_DIR", "1"),
		};
		// Astreo can be opened from a terminal of Claude Code, which refuses to start inside itself.
		for inherited in [
			"CLAUDECODE",
			"CLAUDE_CODE_ENTRYPOINT",
			"CLAUDE_CODE_SSE_PORT",
		] {
			command.env_remove(inherited);
		}
	}

	/// The command without a box.
	pub fn command(&self) -> Command {
		let mut command = Command::new(&self.node);
		self.fill(&mut command);
		command
	}

	/// What a box has to let it read, besides the agent's own folders. It never writes there.
	pub fn reads(&self) -> [&Path; 3] {
		[&self.node, &self.folder, &self.agent.program]
	}
}

struct Package {
	url: &'static str,
	/// As npm publishes it.
	sha512: &'static str,
	folder: &'static str,
}

struct Kit {
	name: &'static str,
	packages: &'static [Package],
	script: &'static str,
}

/// Only what the script loads when the agent is already installed: the whole tree of npm brings
/// another copy of Claude Code, ten times larger.
const CLAUDE: Kit = Kit {
	name: "claude-0.120.1",
	script: "node_modules/@agentclientprotocol/claude-agent-acp/dist/index.js",
	packages: &[
		Package {
			url: "https://registry.npmjs.org/@agentclientprotocol/claude-agent-acp/-/claude-agent-acp-0.120.1.tgz",
			sha512: "nGiRJyubVQaToGCUtegc8QZHwOr/Nobkkq1VEa9PqYwYQehn9IyrxY5VWtyIBOrXTjvDl2mwFoNlAW27Lf9ALA==",
			folder: "node_modules/@agentclientprotocol/claude-agent-acp",
		},
		Package {
			url: "https://registry.npmjs.org/@agentclientprotocol/sdk/-/sdk-2.16.0.tgz",
			sha512: "5OZ8Q5YBQDMjaPyn1K6L1VjnJpPMG8x3szl1a66mKMY3a70mKdyOGoyrwZO3pguxkuM6rvIhRuX+Qr91/lF+gA==",
			folder: "node_modules/@agentclientprotocol/sdk",
		},
		Package {
			url: "https://registry.npmjs.org/@anthropic-ai/claude-agent-sdk/-/claude-agent-sdk-0.3.355.tgz",
			sha512: "17eq37sz6AMnrKjmIcFA840LZX6lUFTYk2NGNtoKPH9zwTeKXs7GkROWNV7lpC8ipIfGERQ/ZhNA8YwKsyfyxQ==",
			folder: "node_modules/@anthropic-ai/claude-agent-sdk",
		},
		Package {
			url: "https://registry.npmjs.org/diff/-/diff-9.0.0.tgz",
			sha512: "svtcdpS8CgJyqAjEQIXdb3OjhFVVYjzGAPO8WGCmRbrml64SPw/jJD4GoE98aR7r25A0XcgrK3F02yw9R/vhQw==",
			folder: "node_modules/diff",
		},
		Package {
			url: "https://registry.npmjs.org/zod/-/zod-4.6.7.tgz",
			sha512: "g8W2D2kU6a8untc053fX1uVBKzM7yqAxW/3zwk83+6RyF2+SKOuV+c0wBDhUwzV1PaGapmZH+rmcUzPf+3CGwg==",
			folder: "node_modules/zod",
		},
	],
};

const CODEX: Kit = Kit {
	name: "codex-2.18.0",
	script: "dist/index.js",
	packages: &[Package {
		url: "https://registry.npmjs.org/@agentclientprotocol/codex-acp/-/codex-acp-2.18.0.tgz",
		sha512: "OXeyd7mG8ZOIGGiW+ZwoW6G6Exm1VC/+UH9gVGKa/PwH50fY4e3zTCccPgpFhYVDs1CbfC7cJIQTdE+M0FyPNg==",
		folder: "",
	}],
};

/// The oldest Node the adapters work with.
const OLDEST_NODE: &str = "22.0.0";

/// The Node for who has none, as it is published in nodejs.org.
const NODE: Option<(&str, &str, &str)> = {
	if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
		Some((
			"node-24.24.0",
			"https://nodejs.org/dist/v24.24.0/node-v24.24.0-darwin-arm64.tar.gz",
			"a729e07b7a04780eaf657544ab0a6d6c25a64a06f835cbc4caf50d9fe4126e14",
		))
	} else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
		Some((
			"node-24.24.0",
			"https://nodejs.org/dist/v24.24.0/node-v24.24.0-darwin-x64.tar.gz",
			"584e8ea7a28ae61bd74d550c23883026b6febf7c0def35588a0ff62128875272",
		))
	} else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
		Some((
			"node-24.24.0",
			"https://nodejs.org/dist/v24.24.0/node-v24.24.0-linux-arm64.tar.gz",
			"b6f6681e3560e4d61ffbcd6686e25640624276f4b6b28015647bbeee0fb9a5a8",
		))
	} else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
		Some((
			"node-24.24.0",
			"https://nodejs.org/dist/v24.24.0/node-v24.24.0-linux-x64.tar.gz",
			"dde10a3a9dc4b3a942ecd0aef322dd9ed3ad869eebe7988cfba8101efd6ea937",
		))
	} else {
		None
	}
};

/// Leaves the adapter of an agent ready in the folder `adapters` of the app's data, which has all
/// that it runs but the agent: the wall of a task opens it before knowing what it needs. The first time it downloads
/// it; afterwards it only looks. It can take minutes: never on the engine's thread.
pub fn prepare(agent: &Installed, data: &Path) -> Result<Adapter, AdapterError> {
	let kit = match agent.agent {
		Agent::Codex => &CODEX,
		_ => &CLAUDE,
	};
	let adapters = data.join("adapters");
	let folder = adapters.join(kit.name);
	if !folder.join(kit.script).is_file() {
		install(&folder, kit.script, |fresh| fill_kit(kit, fresh, &download))?;
		forget_older(&adapters, kit.name);
	}
	let node = match node_here() {
		Some(node) => node,
		None => own_node(&adapters, &download)?,
	};
	Ok(Adapter {
		agent: agent.clone(),
		node,
		script: folder.join(kit.script),
		folder,
	})
}

fn node_here() -> Option<PathBuf> {
	places("node")
		.into_iter()
		.find(|node| version(node).is_some_and(|it| numbers(&it) >= numbers(OLDEST_NODE)))
}

type Download<'a> = &'a dyn Fn(&str, &Path) -> Result<(), AdapterError>;

fn own_node(adapters: &Path, download: Download) -> Result<PathBuf, AdapterError> {
	let (name, url, sha256) = NODE.ok_or(AdapterError::NoNode)?;
	let folder = adapters.join(name);
	let node = folder.join("bin/node");
	if !node.is_file() {
		install(&folder, "bin/node", |fresh| {
			let archive = fresh.join("node.tar.gz");
			download(url, &archive)?;
			let sum = digest::<Sha256>(&archive)?;
			if sum
				.iter()
				.map(|byte| format!("{byte:02x}"))
				.collect::<String>()
				!= sha256
			{
				return Err(AdapterError::Altered);
			}
			unpack(&archive, fresh)?;
			// The rest is npm and the headers, which nobody uses here.
			for extra in ["include", "lib", "share"] {
				_ = fs::remove_dir_all(fresh.join(extra));
			}
			Ok(())
		})?;
	}
	// Made for another C library, for instance.
	version(&node).map(|_| node).ok_or(AdapterError::NoNode)
}

fn fill_kit(kit: &Kit, fresh: &Path, download: Download) -> Result<(), AdapterError> {
	for package in kit.packages {
		let archive = fresh.join("package.tgz");
		download(package.url, &archive)?;
		if BASE64_STANDARD.encode(digest::<Sha512>(&archive)?) != package.sha512 {
			return Err(AdapterError::Altered);
		}
		let folder = fresh.join(package.folder);
		fs::create_dir_all(&folder)?;
		unpack(&archive, &folder)?;
	}
	Ok(())
}

/// Fills a folder apart and puts it in its place only when it is whole, so that what is there can
/// be trusted once it has `file`.
fn install(
	folder: &Path,
	file: &str,
	fill: impl FnOnce(&Path) -> Result<(), AdapterError>,
) -> Result<(), AdapterError> {
	static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
	let _alone = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
	// Another task that started at the same time has brought it, and may be running it.
	if folder.join(file).is_file() {
		return Ok(());
	}
	let name = folder.file_name().unwrap_or_default().to_string_lossy();
	let fresh = folder.with_file_name(format!("{name}.{}.part", std::process::id()));
	_ = fs::remove_dir_all(&fresh);
	fs::create_dir_all(&fresh)?;
	let filled = fill(&fresh).and_then(|()| {
		// What is left of one that somebody broke.
		_ = fs::remove_dir_all(folder);
		Ok(fs::rename(&fresh, folder)?)
	});
	if filled.is_err() {
		_ = fs::remove_dir_all(&fresh);
	}
	filled
}

/// The adapters of older versions of Astreo, of the same agent.
fn forget_older(adapters: &Path, name: &str) {
	let Some((agent, _)) = name.split_once('-') else {
		return;
	};
	for entry in fs::read_dir(adapters).into_iter().flatten().flatten() {
		let other = entry.file_name();
		let other = other.to_string_lossy();
		if other != name && other.split_once('-').is_some_and(|(of, _)| of == agent) {
			_ = fs::remove_dir_all(entry.path());
		}
	}
}

/// `curl` comes with macOS and with nearly every Linux, and knows the proxies and the certificates
/// of the computer.
fn download(url: &str, to: &Path) -> Result<(), AdapterError> {
	let mut curl = Command::new("curl");
	curl.apart();
	// `-q` first: the person's own settings for curl are for other things.
	curl.args([
		"-q",
		"--fail",
		"--silent",
		"--location",
		"--proto",
		"=https",
		"--retry",
		"2",
	])
	.args([
		"--connect-timeout",
		"20",
		"--speed-limit",
		"1000",
		"--speed-time",
		"30",
	])
	.arg("--output")
	.arg(to)
	.arg(url);
	match run(&mut curl, None, Duration::from_secs(15 * 60)) {
		Ok(output) if output.status.success() => Ok(()),
		_ => Err(AdapterError::NotDownloaded),
	}
}

/// Without the first folder of the archive, and without the archive afterwards.
fn unpack(archive: &Path, into: &Path) -> Result<(), AdapterError> {
	let mut tar = Command::new("tar");
	tar.arg("-xzf")
		.arg(archive)
		.arg("-C")
		.arg(into)
		.arg("--strip-components=1");
	let unpacked = run(&mut tar, None, Duration::from_secs(120))?;
	fs::remove_file(archive)?;
	if unpacked.status.success() {
		Ok(())
	} else {
		Err(AdapterError::Disk(io::ErrorKind::Other))
	}
}

fn digest<D: Digest>(file: &Path) -> io::Result<Vec<u8>> {
	let mut file = fs::File::open(file)?;
	let mut sum = D::new();
	let mut piece = vec![0; 64 * 1024];
	loop {
		match file.read(&mut piece)? {
			0 => return Ok(sum.finalize().to_vec()),
			read => sum.update(&piece[..read]),
		}
	}
}

impl From<io::Error> for AdapterError {
	fn from(error: io::Error) -> Self {
		Self::Disk(error.kind())
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// A package as npm makes them, and what its hash is.
	fn package(at: &Path) -> (PathBuf, String) {
		fs::create_dir_all(at.join("package/dist")).unwrap();
		fs::write(at.join("package/dist/index.js"), "console.log('hi')").unwrap();
		let archive = at.join("made.tgz");
		let mut tar = Command::new("tar");
		tar.arg("-czf")
			.arg(&archive)
			.arg("-C")
			.arg(at)
			.arg("package");
		assert!(tar.status().unwrap().success());
		let sum = BASE64_STANDARD.encode(digest::<Sha512>(&archive).unwrap());
		(archive, sum)
	}

	fn kit(sha512: String) -> Kit {
		let package = Package {
			url: "https://example.test/it",
			sha512: sha512.leak(),
			folder: "node_modules/it",
		};
		Kit {
			name: "claude-2",
			packages: Box::leak(Box::new([package])),
			script: "node_modules/it/dist/index.js",
		}
	}

	#[test]
	fn what_is_downloaded_goes_to_its_place_only_when_it_is_the_expected() {
		let folder = tempfile::tempdir().unwrap();
		let (archive, sum) = package(folder.path());
		let download = |_: &str, to: &Path| Ok(fs::copy(&archive, to).map(|_| ())?);
		let place = folder.path().join("adapters/claude-2");

		let altered = kit(BASE64_STANDARD.encode([0; 64]));
		let error = install(&place, altered.script, |fresh| {
			fill_kit(&altered, fresh, &download)
		})
		.unwrap_err();
		assert_eq!(error, AdapterError::Altered);
		assert_eq!(fs::read_dir(place.parent().unwrap()).unwrap().count(), 0);

		let good = kit(sum);
		install(&place, good.script, |fresh| {
			fill_kit(&good, fresh, &download)
		})
		.unwrap();
		assert!(place.join(good.script).is_file());
		assert!(!place.join("package.tgz").exists());
	}

	#[test]
	fn two_that_need_the_same_at_once_bring_it_once() {
		let folder = tempfile::tempdir().unwrap();
		let place = folder.path().join("claude-2");
		let times = std::sync::atomic::AtomicUsize::new(0);
		let bring = || {
			install(&place, "it", |fresh| {
				times.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
				std::thread::sleep(Duration::from_millis(50));
				Ok(fs::write(fresh.join("it"), "")?)
			})
		};
		std::thread::scope(|scope| {
			for one in [scope.spawn(bring), scope.spawn(bring)] {
				one.join().unwrap().unwrap();
			}
		});
		assert!(place.join("it").is_file());
		assert_eq!(times.into_inner(), 1);
	}

	#[test]
	fn a_new_adapter_takes_away_the_older_ones_of_its_agent_only() {
		let folder = tempfile::tempdir().unwrap();
		for name in ["claude-1", "claude-2", "codex-1"] {
			fs::create_dir(folder.path().join(name)).unwrap();
		}
		forget_older(folder.path(), "claude-2");
		let mut left: Vec<_> = fs::read_dir(folder.path())
			.unwrap()
			.map(|it| it.unwrap().file_name())
			.collect();
		left.sort();
		assert_eq!(left, ["claude-2", "codex-1"]);
	}

	#[test]
	fn without_network_nothing_is_left_behind() {
		let folder = tempfile::tempdir().unwrap();
		let place = folder.path().join("claude-2");
		let none = |_: &str, _: &Path| Err(AdapterError::NotDownloaded);
		let error = install(&place, "it", |fresh| {
			fill_kit(&kit(String::new()), fresh, &none)
		});
		assert_eq!(error, Err(AdapterError::NotDownloaded));
		assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
	}

	#[test]
	#[ignore = "downloads Node, some 50 MB"]
	fn brings_its_own_node() {
		let data = tempfile::tempdir().unwrap();
		let node = own_node(data.path(), &download).unwrap();
		assert_eq!(version(&node).as_deref(), Some("24.24.0"));
	}
}
