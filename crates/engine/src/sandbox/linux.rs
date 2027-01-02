//! The wall on Linux: namespaces, through bubblewrap.
//!
//! A first process, the holder, keeps a network and a tree of processes for the task. Each program of
//! the task enters there and then puts on a view with only its own files. When the holder ends, the
//! system kills all that is in its tree, and it ends by itself if the app does.

use std::{
	collections::{BTreeSet, HashMap, HashSet},
	ffi::{OsStr, OsString},
	fs,
	io::{self, BufRead, BufReader, IoSlice, IoSliceMut, Read},
	mem::MaybeUninit,
	net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream},
	os::{
		fd::{AsFd, OwnedFd},
		unix::{net::UnixStream, process::CommandExt},
	},
	path::{Path, PathBuf},
	process::{Child, Command, Stdio},
	sync::{Arc, Mutex, PoisonError},
	thread,
	time::Duration,
};

use rustix::{
	net::{
		AddressFamily, RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer,
		SendAncillaryMessage, SendFlags, SocketFlags, SocketType,
		sockopt::{Timeout, set_socket_timeout},
	},
	thread::{LinkNameSpaceType, move_into_link_name_space},
};

use super::{
	Places, WallError, Who,
	git::Repository,
	limits::Usage,
	proxy::{OwnServer, join, prepare},
};
use crate::computer::{Apart, leave_open_files};

pub(super) const SHELL: &str = "/bin/sh";
/// The task has a network of its own, where what is in this computer is only itself.
pub(super) const DIRECT: &str = "localhost,127.0.0.1,::1";

/// What a program reads in `/etc` to know names, certificates, languages and where things are.
const ETC: &[&str] = &[
	"alternatives",
	"bash.bashrc",
	"bashrc",
	"ca-certificates",
	"ca-certificates.conf",
	"crypto-policies",
	"fonts",
	"gitconfig",
	"group",
	"hosts",
	"java",
	"ld.so.cache",
	"ld.so.conf",
	"ld.so.conf.d",
	"locale.conf",
	"localtime",
	"mime.types",
	"nsswitch.conf",
	"os-release",
	"passwd",
	"pki",
	"profile",
	"profile.d",
	"protocols",
	"services",
	"shells",
	"ssl",
	"static",
	"timezone",
	"zsh",
];

pub(super) fn tool(name: &'static str) -> Result<PathBuf, WallError> {
	// Not in the `PATH`: who puts up the wall can't be something that the person's tools left there.
	[
		"/usr/bin",
		"/bin",
		"/usr/local/bin",
		"/run/current-system/sw/bin",
	]
	.iter()
	.map(|folder| Path::new(folder).join(name))
	.find(|tool| tool.is_file())
	.ok_or(WallError::ToolMissing(name.into()))
}

/// The process that keeps what the programs of the task share.
struct Holder {
	bwrap: Child,
	/// The first of its tree, as it is seen from here.
	first: rustix::process::Pid,
}

impl Holder {
	fn start(bwrap: &Path) -> Result<Self, WallError> {
		let mut holder = Command::new(bwrap)
			.args([
				"--unshare-user",
				"--unshare-pid",
				"--unshare-net",
				"--cap-drop",
				"ALL",
				"--dev-bind",
				"/",
				"/",
				// Each bubblewrap that enters looks there for what it starts, by its number in this tree.
				"--proc",
				"/proc",
			])
			// It says that it is there, and then waits for the end of what it reads, which comes with ours.
			.args(["--info-fd", "1", "/bin/sh", "-c", "echo >&2; read -r _"])
			.env_clear()
			.current_dir("/")
			.stdin(Stdio::piped())
			.stdout(Stdio::piped())
			.stderr(Stdio::piped())
			// Ctrl+C in the terminal where the app was opened is not for it.
			.process_group(0)
			.apart()
			.spawn()?;
		let (mut about, mut said) = (String::new(), String::new());
		if let (Some(out), Some(errors)) = (&mut holder.stdout, &mut holder.stderr) {
			let mut errors = BufReader::new(errors);
			while errors.read_line(&mut said)? > 1 {}
			out.read_to_string(&mut about)?;
		}
		let about: serde_json::Value = serde_json::from_str(&about).unwrap_or_default();
		let first = about["child-pid"]
			.as_i64()
			.and_then(|first| rustix::process::Pid::from_raw(first.try_into().ok()?));
		match first {
			Some(first) if said.ends_with("\n\n") || said == "\n" => Ok(Self {
				bwrap: holder,
				first,
			}),
			_ => {
				let _ = holder.kill();
				let _ = holder.wait();
				Err(rejection(&said))
			}
		}
	}

	/// Makes the system not go through any link of that folder, for who sees it from now on.
	///
	/// bubblewrap has no option for it, and leaves it as it finds it if it has nothing else to change in
	/// the folder: hence the other two.
	fn follow_nothing(&self, bwrap: &Path, folder: &Path) -> Result<(), WallError> {
		use std::os::unix::ffi::OsStrExt;
		let user = fs::File::open(self.space("user"))?;
		let mount = fs::File::open(self.space("mnt"))?;
		let place = std::ffi::CString::new(folder.as_os_str().as_bytes())
			.map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
		// Only a process with one thread can enter.
		let mut visitor = Command::new(bwrap);
		visitor
			.arg("--version")
			.env_clear()
			.stdin(Stdio::null())
			.stdout(Stdio::null())
			.stderr(Stdio::null());
		// SAFETY: it runs between `fork` and `exec`, and only makes calls to the system.
		unsafe {
			visitor.pre_exec(move || {
				move_into_link_name_space(user.as_fd(), Some(LinkNameSpaceType::User))?;
				move_into_link_name_space(mount.as_fd(), Some(LinkNameSpaceType::Mount))?;
				let mount = |from: *const libc::c_char, flags| {
					let kind = std::ptr::null();
					match libc::mount(from, place.as_ptr(), kind, flags, std::ptr::null()) {
						0 => Ok(()),
						_ => Err(io::Error::last_os_error()),
					}
				};
				mount(place.as_ptr(), libc::MS_BIND)?;
				mount(
					std::ptr::null(),
					libc::MS_BIND
						| libc::MS_REMOUNT
						| libc::MS_NOSUID
						| libc::MS_NODEV
						| libc::MS_NOSYMFOLLOW,
				)
			});
		}
		visitor.apart().status()?;
		// Before 5.10 Linux takes the option and does nothing with it.
		let first = self.first.as_raw_nonzero();
		let mounts = fs::read(format!("/proc/{first}/mountinfo"))?;
		let folder = escaped(folder.as_os_str().as_bytes());
		let is_shut = mounts.split(|byte| *byte == b'\n').any(|line| {
			let mut parts = line.split(|byte| *byte == b' ').skip(4);
			parts.next() == Some(&folder)
				&& parts.next().is_some_and(|options| {
					(options.split(|byte| *byte == b',')).any(|option| option == b"nosymfollow")
				})
		});
		if is_shut {
			Ok(())
		} else {
			Err(WallError::Rejected(
				"the links of a folder can't be shut before Linux 5.10".into(),
			))
		}
	}

	/// All that is inside, which has the network of this one and nothing outside has it.
	fn crowd(&self) -> Crowd {
		let space = |name| fs::read_link(self.space(name)).ok();
		let ours = fs::read_link("/proc/self/ns/net").ok();
		Crowd {
			// If the holder ended by itself another process can have its number, and then that would be the
			// network of the whole computer.
			network: space("net").filter(|network| ours.is_some_and(|ours| ours != *network)),
			entrance: space("pid"),
		}
	}

	fn space(&self, name: &str) -> String {
		format!("/proc/{}/ns/{name}", self.first.as_raw_nonzero())
	}

	/// The table of the sockets of its network.
	fn sockets(&self, name: &str) -> String {
		let table = format!("/proc/{}/net/{name}", self.first.as_raw_nonzero());
		fs::read_to_string(table).unwrap_or_default()
	}
}

/// A path as the system writes it in its list of mounts.
fn escaped(path: &[u8]) -> Vec<u8> {
	path.iter().fold(Vec::new(), |mut text, byte| {
		match byte {
			b' ' | b'\t' | b'\n' | b'\\' | b'#' => text.extend(format!("\\{byte:03o}").bytes()),
			_ => text.push(*byte),
		}
		text
	})
}

/// The ports where someone listens, in a table of sockets of the system.
fn listening(table: &str) -> impl Iterator<Item = u16> {
	const LISTENS: &str = "0A";
	table.lines().skip(1).filter_map(|line| {
		let mut parts = line.split_whitespace().skip(1);
		let (address, state) = (parts.next()?, parts.nth(1)?);
		let port = address.rsplit(':').next()?;
		(state == LISTENS).then(|| u16::from_str_radix(port, 16).ok())?
	})
}

impl Drop for Holder {
	fn drop(&mut self) {
		// Nobody else ends it or waits for it, so the number is still its own. It doesn't come back from
		// `wait` until the last one of its tree has ended.
		let _ = rustix::process::kill_process(self.first, rustix::process::Signal::KILL);
		let _ = self.bwrap.wait();
	}
}

/// What bubblewrap says when the system, or its AppArmor, doesn't let it make namespaces.
fn rejection(said: &str) -> WallError {
	if ["namespace", "uid map", "loopback:"]
		.iter()
		.any(|sign| said.contains(sign))
	{
		WallError::NamespacesDisabled
	} else {
		WallError::Rejected(said.trim().to_owned())
	}
}

/// The network of the task, used from here. A socket is of the network where it was made, whoever has it.
struct Network {
	user: fs::File,
	network: fs::File,
	bwrap: PathBuf,
}

impl Network {
	fn socket(&self, family: AddressFamily) -> io::Result<OwnedFd> {
		let (ours, theirs) = UnixStream::pair()?;
		let (user, network) = (self.user.try_clone()?, self.network.try_clone()?);
		// Only a process with one thread can enter. This one makes the socket, hands it over and ends.
		let mut visitor = Command::new(&self.bwrap);
		visitor
			.arg("--version")
			.env_clear()
			.stdin(Stdio::null())
			.stdout(Stdio::null())
			.stderr(Stdio::null());
		// SAFETY: it runs between `fork` and `exec`, and only makes calls to the system.
		unsafe {
			visitor.pre_exec(move || {
				move_into_link_name_space(user.as_fd(), Some(LinkNameSpaceType::User))?;
				move_into_link_name_space(network.as_fd(), Some(LinkNameSpaceType::Network))?;
				let socket = rustix::net::socket_with(
					family,
					SocketType::STREAM,
					SocketFlags::CLOEXEC,
					None,
				)?;
				let files = [socket.as_fd()];
				let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
				let mut message = SendAncillaryBuffer::new(&mut space);
				message.push(SendAncillaryMessage::ScmRights(&files));
				rustix::net::sendmsg(
					&theirs,
					&[IoSlice::new(b"s")],
					&mut message,
					SendFlags::empty(),
				)?;
				Ok(())
			});
		}
		visitor.apart().status()?;
		// With it goes the other end, so there is always an answer.
		drop(visitor);
		let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
		let mut message = RecvAncillaryBuffer::new(&mut space);
		rustix::net::recvmsg(
			&ours,
			&mut [IoSliceMut::new(&mut [0])],
			&mut message,
			RecvFlags::CMSG_CLOEXEC,
		)?;
		let socket = message.drain().find_map(|part| match part {
			RecvAncillaryMessage::ScmRights(mut files) => files.next(),
			_ => None,
		});
		socket.ok_or_else(|| io::ErrorKind::UnexpectedEof.into())
	}

	fn listen(&self) -> io::Result<TcpListener> {
		let socket = self.socket(AddressFamily::INET)?;
		rustix::net::bind(&socket, &SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))?;
		rustix::net::listen(&socket, 128)?;
		Ok(socket.into())
	}

	/// Connects to a server of the task.
	fn connect(&self, port: u16) -> io::Result<TcpStream> {
		let connect = |family, address: SocketAddr| {
			let socket = self.socket(family)?;
			set_socket_timeout(&socket, Timeout::Send, Some(Duration::from_secs(5)))?;
			rustix::net::connect(&socket, &address)?;
			set_socket_timeout(&socket, Timeout::Send, None)?;
			io::Result::Ok(socket.into())
		};
		connect(AddressFamily::INET, (Ipv4Addr::LOCALHOST, port).into())
			.or_else(|_| connect(AddressFamily::INET6, (Ipv6Addr::LOCALHOST, port).into()))
	}
}

/// A port of this computer that leads to one of the task.
struct Door {
	address: SocketAddr,
	listener: Arc<TcpListener>,
}

impl Door {
	fn open(network: Arc<Network>, port: u16) -> io::Result<Self> {
		// The same number if it is free, because a server can write its address in what it answers.
		let same = TcpListener::bind((Ipv4Addr::LOCALHOST, port));
		let listener = Arc::new(same.or_else(|_| TcpListener::bind((Ipv4Addr::LOCALHOST, 0)))?);
		let address = listener.local_addr()?;
		thread::Builder::new().name("wall browser".into()).spawn({
			let listener = listener.clone();
			move || {
				loop {
					let browser = match listener.accept() {
						Ok((browser, _)) => browser,
						// It was told to end.
						Err(error) if error.kind() == io::ErrorKind::InvalidInput => return,
						Err(_) => {
							thread::sleep(Duration::from_millis(50));
							continue;
						}
					};
					let network = network.clone();
					// If there is no thread for it, the connection closes here.
					let _ = thread::Builder::new()
						.name("wall browser".into())
						.spawn(move || {
							let Ok(server) = network.connect(port) else {
								return;
							};
							if prepare(&browser).and_then(|()| prepare(&server)).is_ok() {
								join(&browser, &server);
							}
						});
				}
			}
		})?;
		Ok(Self { address, listener })
	}
}

impl Drop for Door {
	fn drop(&mut self) {
		wake(&self.listener);
	}
}

/// Makes who waits in `accept` look up, and nobody else can enter.
pub(super) fn wake(door: &TcpListener) {
	let _ = rustix::net::shutdown(door, rustix::net::Shutdown::Both);
}

/// What there is before the proxy, which listens in the network of the task.
pub(super) struct Beginning {
	nsenter: PathBuf,
	bwrap: PathBuf,
	holder: Holder,
	network: Arc<Network>,
	proxy: std::cell::Cell<u16>,
}

impl Beginning {
	pub(super) fn new(_: &Places) -> Result<Self, WallError> {
		let (bwrap, nsenter) = (tool("bwrap")?, tool("nsenter")?);
		let holder = Holder::start(&bwrap)?;
		let network = Network {
			user: fs::File::open(holder.space("user"))?,
			network: fs::File::open(holder.space("net"))?,
			bwrap: bwrap.clone(),
		};
		Ok(Self {
			nsenter,
			bwrap,
			holder,
			network: Arc::new(network),
			proxy: Default::default(),
		})
	}

	pub(super) fn door(&self) -> io::Result<TcpListener> {
		let door = self.network.listen()?;
		self.proxy.set(door.local_addr()?.port());
		Ok(door)
	}

	pub(super) fn own_server(&self) -> Box<OwnServer> {
		let network = self.network.clone();
		Box::new(move |port| network.connect(port).ok())
	}

	pub(super) fn finish(self, places: &Places) -> Result<System, WallError> {
		let mut enter: Vec<OsString> = vec!["--preserve-credentials".into()];
		enter.extend(
			[
				("user", "user"),
				("net", "net"),
				("pid", "pid"),
				("mount", "mnt"),
			]
			.map(|(option, space)| format!("--{option}={}", self.holder.space(space)).into()),
		);
		if places.who == Who::Reader {
			self.holder.follow_nothing(&self.bwrap, &places.copy)?;
		}
		enter.push(self.bwrap.into());
		enter.extend(View::of(places)?.0);
		Ok(System {
			_holder: self.holder,
			network: self.network,
			nsenter: self.nsenter,
			enter,
			proxy: self.proxy.get(),
			outside: places.base.join("outside"),
			doors: Mutex::default(),
		})
	}
}

pub(super) fn end_left(_: &str) {}

/// What the task sees of the files, as bubblewrap is told. Later parts cover earlier ones.
///
/// It is made before anything of the task runs: afterwards the task could leave a link where a folder was.
struct View(Vec<OsString>);

impl View {
	fn of(places: &Places) -> Result<Self, WallError> {
		let mut view = Self(Vec::new());
		view.add(&[
			"--unshare-user",
			"--disable-userns",
			"--unshare-pid",
			"--unshare-ipc",
			"--unshare-uts",
		]);
		view.add(&[
			"--unshare-cgroup-try",
			"--die-with-parent",
			"--cap-drop",
			"ALL",
		]);

		view.add(&["--ro-bind", "/usr", "/usr"]);
		for folder in ["/bin", "/sbin", "/lib", "/lib32", "/lib64", "/libx32"] {
			match fs::read_link(folder) {
				Ok(link) => view.add(&[
					OsStr::new("--symlink"),
					link.as_os_str(),
					OsStr::new(folder),
				]),
				Err(_) => view.add(&["--ro-bind-try", folder, folder]),
			}
		}
		for name in ETC {
			let place = format!("/etc/{name}");
			view.add(&["--ro-bind-try", &place, &place]);
		}
		view.add(&[
			"--proc",
			"/proc",
			"--dev",
			"/dev",
			"--perms",
			"1777",
			"--tmpfs",
			"/tmp",
			"--symlink",
			"../tmp",
			"/var/tmp",
		]);

		for place in &places.readable {
			view.show("--ro-bind", place);
		}
		for place in [&places.temporary, &places.copy, &places.private]
			.into_iter()
			.chain(&places.writable)
		{
			view.show("--bind", place);
		}
		for place in &places.sealed {
			view.show("--ro-bind", place);
		}
		match &places.repository {
			// There is no way to say that something can't appear.
			Repository::None => {}
			Repository::Whole => view.protect_own_repository(&places.copy.join(".git"))?,
			Repository::Worktree(worktree) => {
				view.show("--ro-bind", &worktree.common);
				view.show("--ro-bind", &places.copy.join(".git"));
			}
		}
		// The folders on the way to each place are only names. Nothing can be left in them.
		view.add(&["--remount-ro", "/", "--chdir"]);
		view.0.push(places.copy.clone().into());
		Ok(view)
	}

	fn add(&mut self, parts: &[impl AsRef<OsStr>]) {
		self.0
			.extend(parts.iter().map(|part| part.as_ref().to_owned()));
	}

	fn show(&mut self, how: &str, place: &Path) {
		self.add(&[OsStr::new(how), place.as_os_str(), place.as_os_str()]);
	}

	/// What git runs by itself when someone uses the copy from outside: hooks and some lines of `config`.
	///
	/// Only what exists can be covered, so what git would also read is written first, saying nothing new.
	fn protect_own_repository(&mut self, git: &Path) -> Result<(), WallError> {
		// Covered as a whole too, so that it can't be changed for another.
		self.show("--bind", git);
		for (name, text) in [
			("config", ""),
			("config.worktree", ""),
			("commondir", ".\n"),
		] {
			match fs::File::create_new(git.join(name)) {
				Ok(mut file) => io::Write::write_all(&mut file, text.as_bytes())?,
				Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
				Err(error) => return Err(error.into()),
			}
		}
		fs::create_dir(git.join("hooks")).or_else(|error| match error.kind() {
			io::ErrorKind::AlreadyExists => Ok(()),
			_ => Err(error),
		})?;
		for name in ["config", "config.worktree", "commondir", "hooks", "modules"] {
			let place = git.join(name);
			match fs::symlink_metadata(&place) {
				Ok(about) if about.is_symlink() => return Err(WallError::UnknownRepository),
				Ok(_) => self.show("--ro-bind", &place),
				Err(_) => {}
			}
		}
		Ok(())
	}
}

/// It is the whole of its tree of processes, which bubblewrap ends when the first one does.
pub(super) struct Errand;

/// All that is inside, for who only counts it and ends it.
pub(super) struct Crowd {
	network: Option<PathBuf>,
	/// The tree where the holder is, and who brings in each program. They are not of the task, and all
	/// would end with them: each program of it has a tree of its own.
	entrance: Option<PathBuf>,
}

impl Crowd {
	fn all(&self) -> impl Iterator<Item = i32> {
		let of_the_wall = |process: &i32| {
			let space = |name: &str| fs::read_link(format!("/proc/{process}/ns/{name}")).ok();
			self.network.is_some() && space("net") == self.network && space("pid") != self.entrance
		};
		every_process().filter(of_the_wall)
	}

	pub(super) fn usage(&self) -> Usage {
		self.all().fold(Usage::default(), |so_far, process| Usage {
			processes: so_far.processes + 1,
			memory: so_far.memory + memory_of(process),
		})
	}

	pub(super) fn end(&self) {
		use rustix::process::{Pid, Signal, kill_process};
		let send = |process, signal| {
			if let Some(process) = Pid::from_raw(process) {
				// It may have ended by itself.
				let _ = kill_process(process, signal);
			}
		};
		// Stopped first: those that multiply do it as fast as they are ended, and each one that ends makes
		// room for another. Again, because while the list is being made one can leave another behind.
		let mut stopped = HashSet::new();
		for _ in 0..100 {
			let new: Vec<_> = self
				.all()
				.filter(|process| stopped.insert(*process))
				.collect();
			if new.is_empty() {
				break;
			}
			for process in new {
				send(process, Signal::STOP);
			}
		}
		for _ in 0..100 {
			let all: Vec<_> = self.all().collect();
			if all.is_empty() {
				return;
			}
			for process in all {
				send(process, Signal::KILL);
			}
			thread::sleep(Duration::from_millis(5));
		}
	}
}

fn every_process() -> impl Iterator<Item = i32> {
	let all = fs::read_dir("/proc").into_iter().flatten().flatten();
	all.filter_map(|entry| entry.file_name().to_str()?.parse().ok())
}

/// What is its own and its part of what it shares, with what went to the disk.
fn memory_of(process: i32) -> u64 {
	let about = fs::read_to_string(format!("/proc/{process}/smaps_rollup")).unwrap_or_default();
	about
		.lines()
		.filter_map(|line| {
			let line = line
				.strip_prefix("Pss:")
				.or(line.strip_prefix("SwapPss:"))?;
			line.trim().strip_suffix(" kB")?.parse::<u64>().ok()
		})
		.sum::<u64>()
		* 1024
}

/// The memory of this computer.
pub(super) fn memory() -> u64 {
	let about = fs::read_to_string("/proc/meminfo").unwrap_or_default();
	let total = about.lines().find_map(|line| {
		let line = line.strip_prefix("MemTotal:")?;
		line.trim().strip_suffix(" kB")?.parse::<u64>().ok()
	});
	total.unwrap_or_default() * 1024
}

/// Linux counts each thread as one, so this is all there is and room for those of what comes.
pub(super) fn processes_of_the_person() -> u64 {
	const THREADS: u64 = 4096;
	let about = fs::read_to_string("/proc/loadavg").unwrap_or_default();
	let all = about.split_whitespace().nth(3);
	let all = all.and_then(|all| all.split_once('/')?.1.parse::<u64>().ok());
	all.unwrap_or_default() + THREADS
}

pub(super) struct System {
	// First of all, because what is inside ends with it.
	_holder: Holder,
	network: Arc<Network>,
	nsenter: PathBuf,
	enter: Vec<OsString>,
	proxy: u16,
	outside: PathBuf,
	doors: Mutex<HashMap<u16, Door>>,
}

impl System {
	pub(super) fn command(&self, program: &Path, _: &Places) -> Command {
		let mut command = Command::new(&self.nsenter);
		command.args(&self.enter).arg(program);
		// SAFETY: it runs between `fork` and `exec`, and only makes calls to the system.
		unsafe { command.pre_exec(leave_the_app) };
		command
	}

	pub(super) fn errand(&self, program: &Path, places: &Places) -> (Command, Errand) {
		(self.command(program, places), Errand)
	}

	pub(super) fn crowd(&self) -> Crowd {
		self._holder.crowd()
	}

	/// Tries to read from inside something that is outside.
	pub(super) fn check(&self) -> Result<(), WallError> {
		fs::write(&self.outside, "")?;
		// Not a pipe: when bubblewrap fails it can leave behind a process that never closes it.
		let said = self.outside.with_file_name("said");
		let done = Command::new(&self.nsenter)
			.args(&self.enter)
			.args([
				"/bin/sh",
				"-c",
				r#"cat "$1" 2>/dev/null && exit 3; exit 0"#,
				"sh",
			])
			.arg(&self.outside)
			.env_clear()
			.env("PATH", "/usr/bin:/bin")
			.stdin(Stdio::null())
			.stdout(Stdio::null())
			.stderr(fs::File::create(&said)?)
			.apart()
			.status()?;
		match done.code() {
			Some(0) => Ok(()),
			Some(3) => Err(WallError::Leaks),
			_ => Err(rejection(&String::from_utf8_lossy(&fs::read(said)?))),
		}
	}

	/// Nobody needs it: the system itself ends what is inside when Astreo is gone.
	pub(super) fn mark(&self) -> Option<&str> {
		None
	}

	pub(super) fn own_tools(&self) -> Option<PathBuf> {
		None
	}

	pub(super) fn proxy_port(&self) -> u16 {
		self.proxy
	}

	pub(super) fn servers(&self) -> Vec<u16> {
		let tables = ["tcp", "tcp6"].map(|name| self._holder.sockets(name));
		let ports: BTreeSet<u16> = tables
			.iter()
			.flat_map(|table| listening(table))
			.filter(|port| *port != self.proxy)
			.collect();
		ports.into_iter().collect()
	}

	/// The proxy listens where the task is, so there is a door to it here.
	pub(super) fn way_out(&self) -> io::Result<SocketAddr> {
		self.reach(self.proxy)
	}

	pub(super) fn ports(&self) -> &[u16] {
		&[]
	}

	pub(super) fn environment(&self, _: &Places) -> Vec<(OsString, OsString)> {
		Vec::new()
	}

	pub(super) fn reach(&self, port: u16) -> io::Result<SocketAddr> {
		// To know that someone listens.
		self.network.connect(port)?;
		let mut doors = self.doors.lock().unwrap_or_else(PoisonError::into_inner);
		if let Some(door) = doors.get(&port) {
			return Ok(door.address);
		}
		let door = Door::open(self.network.clone(), port)?;
		let address = door.address;
		doors.insert(port, door);
		Ok(address)
	}

	/// A door stays open with nobody behind it, and nobody else could use its port.
	pub(super) fn close_unused(&self) {
		let tables = ["tcp", "tcp6"].map(|name| self._holder.sockets(name));
		let ports: BTreeSet<u16> = tables.iter().flat_map(|table| listening(table)).collect();
		let mut doors = self.doors.lock().unwrap_or_else(PoisonError::into_inner);
		doors.retain(|port, _| ports.contains(port));
	}

	pub(super) fn can_commit(&self, repository: &Repository) -> bool {
		matches!(repository, Repository::Whole)
	}
}

/// Cuts the last ties with the app: its open files, its terminal, where keys could be written, and the
/// secrets that the session of the person keeps in the system, which no name space closes.
///
/// It doesn't start a session, because who gives the task a terminal of its own has to do it.
fn leave_the_app() -> io::Result<()> {
	// SAFETY: calls to the system with numbers and a fixed text.
	unsafe {
		let terminal = libc::open(
			c"/dev/tty".as_ptr(),
			libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC,
		);
		if terminal != -1 && libc::ioctl(terminal, libc::TIOCNOTTY, 0) == -1 {
			return Err(io::Error::last_os_error());
		}
		if libc::syscall(libc::SYS_keyctl, libc::KEYCTL_JOIN_SESSION_KEYRING, 0) == -1 {
			let error = io::Error::last_os_error();
			// A system made without them has none to give.
			if error.raw_os_error() != Some(libc::ENOSYS) {
				return Err(error);
			}
		}
	}
	leave_open_files();
	Ok(())
}
