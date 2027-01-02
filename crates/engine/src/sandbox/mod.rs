//! The wall around a task: what runs inside writes in its copy of the project and nowhere else.
//!
//! [`Wall`] says what is inside. [`Enclosure::raise`] puts it up, and from then on
//! [`Enclosure::command`] makes each program of the task start behind it: the agent, a terminal, a
//! server. All that they start is inside too, and all of it ends with the [`Enclosure`].
//!
//! What holds it is the system, not us: Seatbelt on macOS and namespaces, through bubblewrap, on
//! Linux. If it can't be put up there is an error and nothing starts.

mod drawing;
mod environment;
mod git;
mod holds;
mod hosts;
mod keys;
mod limits;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
mod proxy;
#[cfg(test)]
mod strangers;
#[cfg(test)]
mod tests;
mod tls;
mod toolchains;

#[cfg(target_os = "linux")]
use linux as system;
#[cfg(target_os = "macos")]
use macos as system;

use std::{
	collections::BTreeMap,
	ffi::{OsStr, OsString},
	fs,
	hash::{BuildHasher, RandomState},
	io,
	net::SocketAddr,
	os::unix::{fs::DirBuilderExt, process::CommandExt},
	path::{Path, PathBuf},
	process::Command,
	sync::Arc,
	time::Instant,
};

use async_channel::Receiver;
use serde::{Deserialize, Serialize};

use git::Repository;
use keys::Keys;
use limits::Watch;
use proxy::{Proxy, Ways};
use toolchains::{Toolchains, outermost};

pub(crate) use drawing::draw_pdf;
pub use holds::{Held, holds};
pub(crate) use hosts::host_name;
pub use hosts::{HostRule, NotAHost};
pub use keys::{KeyId, Keyring, StandIn, WallKey};
pub(crate) use keys::{certificate_variables, random};
pub use limits::{Limits, TooMuch};
pub use proxy::{Refusal, Why};

/// Who is behind a wall.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Who {
	/// An agent and all that it runs, in a project of the person.
	#[default]
	Task,
	/// The agent of a project of others, with its sign-in and with nothing of the project running beside it.
	/// It follows no link of the copy: one could lead to the sign-in, and change after it was looked at.
	Reader,
	/// What runs of a project of others. It has no keys and nobody to ask for them, and it can't take more
	/// of the computer than its limits say.
	Stranger(Limits),
}

impl Who {
	/// The repository of the copy can only be read, and there are no keys.
	fn of_others(self) -> bool {
		self != Self::Task
	}

	fn limits(self) -> Option<Limits> {
		match self {
			Self::Stranger(limits) => Some(limits),
			Self::Task | Self::Reader => None,
		}
	}
}

/// What a task has inside its wall.
#[derive(Clone, Debug)]
pub struct Wall {
	pub who: Who,
	/// The task's copy of the project, where it works.
	pub copy: PathBuf,
	/// The branch of the task, such as `astreo/fix`: when the copy is a worktree, the only one of the
	/// project that it can move. It isn't read from the copy, because there the task can change it.
	pub branch: Option<String>,
	/// A folder only for this task, that stays: its home, with the caches of its package managers.
	pub private: PathBuf,
	/// What it may reach outside. Nothing else, and never this computer or its network.
	pub hosts: Vec<HostRule>,
	/// More to read, such as the folder of the agent's adapter.
	pub readable: Vec<PathBuf>,
	/// More to write, such as the folder where the agent keeps its sign-in.
	pub writable: Vec<PathBuf>,
	/// What is right inside one of those and can only be read, such as the settings of the agent.
	pub sealed: Vec<PathBuf>,
	/// The `PATH` of the person, where their tools are looked for. An app that was opened from the
	/// desktop doesn't have it: it has to come from their shell.
	pub path: OsString,
	/// What is added to the variables, which are made from nothing. None of the person's gets in by
	/// itself, not even who signs the commits: `GIT_AUTHOR_NAME` and its like come here.
	pub environment: Vec<(OsString, OsString)>,
	/// The keys that the task uses without seeing them.
	pub keys: Option<Arc<dyn Keyring>>,
}

impl Wall {
	/// Without hosts nor branch, and with the tools in the `PATH` of this process.
	pub fn new(copy: impl Into<PathBuf>, private: impl Into<PathBuf>) -> Self {
		Self {
			who: Who::Task,
			copy: copy.into(),
			branch: None,
			private: private.into(),
			hosts: Vec::new(),
			readable: Vec::new(),
			writable: Vec::new(),
			sealed: Vec::new(),
			path: std::env::var_os("PATH").unwrap_or_default(),
			environment: Vec::new(),
			keys: None,
		}
	}
}

/// Why there is no wall. Nothing has started.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WallError {
	/// The program of the system that puts it up isn't here: `bwrap` has to be installed.
	ToolMissing(String),
	/// The system doesn't let people who aren't administrators make namespaces (Linux).
	NamespacesDisabled,
	/// Astreo itself runs inside a sandbox, and another one can't be put up in it.
	AlreadyInside,
	/// The system didn't take the wall. What it said, for a report.
	Rejected(String),
	/// It went up, but something outside could be read from inside.
	Leaks,
	/// It doesn't exist, or it isn't a folder. Of what is sealed: it isn't right inside one that can be
	/// written, or it is a link.
	NoFolder(PathBuf),
	/// It has the person's home inside, and to write in it would be to write in everything.
	TooWide(PathBuf),
	/// The `.git` of the copy doesn't lead to a project that knows it, or that isn't the name of a branch.
	UnknownRepository,
	/// There is no such program among what the wall opens.
	NoProgram(PathBuf),
	Io(#[serde(with = "crate::link::kind")] io::ErrorKind),
}

impl From<io::Error> for WallError {
	fn from(error: io::Error) -> Self {
		Self::Io(error.kind())
	}
}

/// The places of a wall, as real paths: what the system compares is where things are.
struct Places {
	who: Who,
	copy: PathBuf,
	private: PathBuf,
	/// Of this wall and not of the task: it goes when the wall does. Only what is inside is opened.
	base: PathBuf,
	/// Its temporary folder, inside `base`.
	temporary: PathBuf,
	readable: Vec<PathBuf>,
	writable: Vec<PathBuf>,
	sealed: Vec<PathBuf>,
	repository: Repository,
}

/// Ends what was left inside of a wall when Astreo ended without letting it fall. It waits for that.
pub(crate) fn end_left(mark: &str) {
	system::end_left(mark);
}

/// A wall that is up. Dropping it kills everything that is inside, which can take a moment: not in a
/// thread that someone waits for.
pub struct Enclosure {
	// They end in this order: first what runs, then its way out, then its temporary folder.
	system: system::System,
	watch: Option<Watch>,
	proxy: Proxy,
	_base: Base,
	refusals: Receiver<Refusal>,
	environment: BTreeMap<OsString, OsString>,
	path: Vec<PathBuf>,
	places: Places,
	ports: Vec<u16>,
}

impl Enclosure {
	/// Puts the wall up and checks that it holds. It waits for the disk and for a process.
	pub fn raise(wall: Wall) -> Result<Self, WallError> {
		Self::raise_with(wall, Ways::real)
	}

	fn raise_with(
		wall: Wall,
		ways: impl FnOnce(Box<proxy::OwnServer>) -> Ways,
	) -> Result<Self, WallError> {
		let home = std::env::home_dir().and_then(|home| home.canonicalize().ok());
		let home = home.as_deref().unwrap_or(Path::new("/"));
		let to_write = |folder: &Path| {
			let real = real_folder(folder)?;
			if home.starts_with(&real) {
				Err(WallError::TooWide(real))
			} else {
				Ok(real)
			}
		};
		let copy = to_write(&wall.copy)?;
		let private = to_write(&wall.private)?;
		let writable = wall
			.writable
			.iter()
			.map(|folder| to_write(folder))
			.collect::<Result<Vec<_>, _>>()?;
		// Deeper, one of the folders on the way could be changed for another.
		let sealed = wall
			.sealed
			.iter()
			.map(|place| {
				let folder = place.parent().and_then(|folder| folder.canonicalize().ok());
				folder
					.filter(|folder| writable.contains(folder))
					.zip(place.file_name())
					.map(|(folder, name)| folder.join(name))
					.filter(|place| {
						place
							.symlink_metadata()
							.is_ok_and(|found| !found.is_symlink())
					})
					.ok_or_else(|| WallError::NoFolder(place.clone()))
			})
			.collect::<Result<Vec<_>, _>>()?;
		let of_others = wall.who.of_others();
		let branch = wall.branch.as_deref().filter(|_| !of_others);
		let repository =
			git::of(&copy, branch).map_err(|git::Unknown| WallError::UnknownRepository)?;
		// Astreo makes their copies as worktrees, and that is the only kind that can be shut whole in both
		// systems.
		if of_others && !matches!(repository, Repository::Worktree(_)) {
			return Err(WallError::UnknownRepository);
		}

		let person = |name: &str| std::env::var_os(name);
		let Toolchains {
			mut readable,
			mut path,
			environment: of_tools,
		} = toolchains::find(&wall.path, home, person, wall.who);
		for place in &wall.readable {
			readable.push(
				place
					.canonicalize()
					.map_err(|_| WallError::NoFolder(place.clone()))?,
			);
		}

		let base = Base::new()?;
		let of_keys = base.0.join("keys");
		fs::DirBuilder::new().mode(0o700).create(&of_keys)?;
		if !of_others {
			readable.push(of_keys.clone());
		}
		let places = Places {
			who: wall.who,
			temporary: base.0.join("t"),
			base: base.0.clone(),
			copy,
			private,
			readable: outermost(readable),
			writable: outermost(writable),
			sealed,
			repository,
		};
		fs::DirBuilder::new()
			.mode(0o700)
			.create(&places.temporary)?;
		let task_home = places.private.join("home");
		fs::create_dir_all(&task_home)?;

		let beginning = system::Beginning::new(&places)?;
		let ways = ways(beginning.own_server());
		let keys = wall.keys.filter(|_| !of_others);
		let keys = Keys::new(of_keys, &ways.trust, keys)?;
		let (proxy, refusals) = Proxy::open(beginning.door()?, wall.hosts, ways, keys)?;
		let system = beginning.finish(&places)?;
		system.check()?;

		path.splice(0..0, system.own_tools());
		path.extend(["/usr/bin", "/bin", "/usr/sbin", "/sbin"].map(PathBuf::from));
		let inside = environment::Inside {
			home: &task_home,
			temporary: &places.temporary,
			path: &path,
			shell: system::SHELL,
			proxy: system.proxy_port(),
			direct: system::DIRECT,
			ports: system.ports(),
			plain_git: wall.who == Who::Reader,
		};
		let mut environment = environment::build(&inside, person);
		environment.extend(
			of_tools
				.into_iter()
				.map(|(name, value)| (name.into(), value)),
		);
		environment.extend(system.environment(&places));
		if !of_others {
			proxy.keys().trust_in(&mut environment);
		}
		environment.extend(wall.environment);

		let ports = system.ports().to_vec();
		let watch = (wall.who.limits())
			.map(|limits| Watch::start(system.crowd(), limits, places.private.clone()))
			.transpose()?;
		Ok(Self {
			system,
			watch,
			proxy,
			_base: base,
			refusals,
			environment,
			path,
			places,
			ports,
		})
	}

	/// The program, ready to start behind the wall in the copy. Where it reads and writes is for who
	/// starts it: pipes, or a terminal, whose session is also for them to begin.
	///
	/// The rest of the command has to stay as it is: with other variables or another program, what
	/// starts is still behind the wall, but may not work.
	pub fn command<S: AsRef<OsStr>>(
		&self,
		program: impl AsRef<Path>,
		arguments: impl IntoIterator<Item = S>,
	) -> Result<Command, WallError> {
		let program = self.find(program.as_ref())?;
		let command = self.system.command(&program, &self.places);
		Ok(self.prepare(command, arguments))
	}

	/// The same as [`Self::command`], for something that has to end whole: what it leaves running ends
	/// with the [`Errand`], however it tried to detach itself.
	pub fn errand<S: AsRef<OsStr>>(
		&self,
		program: impl AsRef<Path>,
		arguments: impl IntoIterator<Item = S>,
	) -> Result<(Command, Errand), WallError> {
		let program = self.find(program.as_ref())?;
		let (command, errand) = self.system.errand(&program, &self.places);
		Ok((self.prepare(command, arguments), Errand { _it: errand }))
	}

	fn prepare<S: AsRef<OsStr>>(
		&self,
		mut command: Command,
		arguments: impl IntoIterator<Item = S>,
	) -> Command {
		if let Some(watch) = &self.watch {
			watch.limit(&mut command);
		}
		command
			.args(arguments)
			// In the group of Astreo it could end it: the system hangs up a whole group where one is stopped
			// and nobody is left to wake it.
			.process_group(0)
			.env_clear()
			.envs(self.proxy.keys().variables())
			.envs(&self.environment)
			.current_dir(&self.places.copy);
		command
	}

	/// What it took too much of, if all that was inside had to be ended for that since then.
	pub fn took_too_much(&self, since: Instant) -> Option<TooMuch> {
		self.watch.as_ref()?.ended(since)
	}

	/// Where a program is, as [`Self::command`] looks for it.
	pub fn find(&self, program: &Path) -> Result<PathBuf, WallError> {
		let missing = || WallError::NoProgram(program.to_owned());
		if program.is_absolute() {
			return program
				.is_file()
				.then(|| program.to_owned())
				.ok_or_else(missing);
		}
		if program.components().count() > 1 {
			let program = self.places.copy.join(program);
			return program.is_file().then_some(program).ok_or_else(missing);
		}
		self.path
			.iter()
			.map(|folder| folder.join(program))
			.find(|program| program.is_file())
			.ok_or_else(missing)
	}

	pub fn hosts(&self) -> Vec<HostRule> {
		self.proxy.rules()
	}

	/// Changes what the task may reach, from now on and for what it already has open.
	pub fn set_hosts(&self, hosts: Vec<HostRule>) {
		self.proxy.set_rules(hosts);
	}

	/// Takes what [`Wall::keys`] says now. What starts from here on finds the keys in its variables, and
	/// what already runs in the file that `ASTREO_KEYS_ENV` says. What is open to a host that has others
	/// closes. It waits for the disk.
	pub fn renew_keys(&self) -> io::Result<()> {
		self.proxy.renew_keys()
	}

	/// What the task asked for and was not opened, each thing once until the hosts change.
	pub fn refusals(&self) -> Receiver<Refusal> {
		self.refusals.clone()
	}

	/// Where the person's browser finds a server of the task.
	pub fn reach(&self, port: u16) -> io::Result<SocketAddr> {
		self.system.reach(port)
	}

	/// Gives back the ports of this computer that led to servers that are no longer there.
	pub fn close_unused(&self) {
		self.system.close_unused();
	}

	/// The ports where something of the task listens now, in order.
	pub fn servers(&self) -> Vec<u16> {
		self.system.servers()
	}

	/// The proxy that the task goes out through, for a program that is not behind the wall and has to
	/// reach the same: the browser that shows its pages.
	pub fn way_out(&self) -> io::Result<SocketAddr> {
		self.system.way_out()
	}

	/// The ports of this computer that the task can use for anything. In the others it can listen, if
	/// nobody else does, and reach itself by HTTP. Empty when it can use them all.
	pub fn ports(&self) -> &[u16] {
		&self.ports
	}

	/// What [`end_left`] needs to end what is inside if Astreo ends before the wall. Nothing where the
	/// system does it by itself.
	pub(crate) fn mark(&self) -> Option<&str> {
		self.system.mark()
	}

	/// The temporary folder of the task, which goes with the wall.
	pub fn temporary(&self) -> &Path {
		&self.places.temporary
	}

	/// Whether the task can commit. In a worktree on Linux it can't, because there it isn't possible to
	/// let it add to the objects of the project without letting it remove them. It can in a copy with a
	/// repository of its own, such as `git clone --shared` makes, if the objects of the project are in
	/// [`Wall::readable`].
	pub fn can_commit(&self) -> bool {
		self.system.can_commit(&self.places.repository)
	}
}

/// Something that runs behind a wall and ends before it, with all that it started.
pub struct Errand {
	_it: system::Errand,
}

fn real_folder(folder: &Path) -> Result<PathBuf, WallError> {
	folder
		.canonicalize()
		.ok()
		.filter(|real| real.is_dir())
		.ok_or_else(|| WallError::NoFolder(folder.to_owned()))
}

/// A folder with a new name that nobody else can enter.
struct Base(PathBuf);

impl Base {
	fn new() -> io::Result<Self> {
		let parent = std::env::temp_dir().canonicalize()?;
		// Short, because the sockets that programs leave in it have a limit of a hundred letters.
		let base = parent.join(format!("astreo-{:08x}", unique() as u32));
		fs::DirBuilder::new().mode(0o700).create(&base)?;
		Ok(Self(base))
	}
}

impl Drop for Base {
	fn drop(&mut self) {
		// The system empties it some day if something in it can't be removed.
		let _ = fs::remove_dir_all(&self.0);
	}
}

fn unique() -> u64 {
	// Each one of these has keys of its own, made from what the system gives as random.
	RandomState::new().hash_one(std::process::id())
}
