//! The wall on macOS: a Seatbelt profile, through `sandbox-exec`.
//!
//! Each path goes in as a parameter and is never written in the profile, where a name with quotes
//! could add rules of its own.

use std::{
	collections::{BTreeSet, HashSet},
	ffi::{CString, OsString, c_char, c_int, c_void},
	fs, io,
	net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream},
	os::unix::{fs::PermissionsExt, process::CommandExt},
	path::{Path, PathBuf},
	process::{Command, Stdio},
	ptr::null_mut,
	sync::{Arc, Mutex, PoisonError},
	thread,
	time::{Duration, Instant},
};

use super::{
	Places, WallError, Who,
	git::{Repository, Worktree},
	limits::Usage,
	proxy::OwnServer,
	unique,
};
use crate::computer::{Apart, leave_open_files, prepare_to_fork};

const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";
pub(super) const SHELL: &str = "/bin/zsh";
/// Nothing goes without the proxy. A connection to a port of this computer can't be allowed only for
/// the servers of the task, and the proxy can tell which ones they are.
pub(super) const DIRECT: &str = "";

/// What every task has. Later rules win over earlier ones.
const RULES: &str = r#"(version 1)
(deny default)
; These stay open after `deny default`. The first one gives the variables of every process of the person.
(deny process-info* nvram* iokit-get-properties iokit-open* darwin-notification-post)

(allow process-fork)
(allow process-info* signal (target same-sandbox))

(define (open-to-read . places)
	(allow file-read* file-test-existence file-map-executable process-exec* (apply require-any places)))
(define (open-to-write . places)
	(allow file-read* file-test-existence file-map-executable process-exec* file-write* (apply require-any places)))

; The system, without the folders of the person that have a second name in /System/Volumes.
(open-to-read
	(literal "/")
	(subpath "/System/Library") (subpath "/System/Cryptexes") (subpath "/System/iOSSupport")
	(subpath "/System/Volumes/Preboot/Cryptexes")
	(subpath "/usr/bin") (subpath "/usr/sbin") (subpath "/usr/lib") (subpath "/usr/libexec") (subpath "/usr/share")
	(subpath "/bin") (subpath "/sbin")
	(subpath "/Library/Apple") (subpath "/Library/Developer") (subpath "/Library/Frameworks") (subpath "/Library/Java")
	(subpath "/Library/Perl") (subpath "/Library/Ruby")
	(subpath "/private/etc/ssl") (subpath "/private/etc/paths.d") (subpath "/private/var/db/timezone")
	(subpath "/private/var/select") (literal "/private/var/db/xcode_select_link")
	(literal "/Library/Preferences/com.apple.dt.Xcode.plist"))
(allow file-read* (require-any
	(literal "/private/etc/hosts") (literal "/private/etc/passwd") (literal "/private/etc/group")
	(literal "/private/etc/protocols") (literal "/private/etc/services") (literal "/private/etc/localtime")
	(literal "/private/etc/shells") (literal "/private/etc/paths") (literal "/private/etc/profile")
	(literal "/private/etc/bashrc") (literal "/private/etc/zshenv") (literal "/private/etc/zprofile")
	(literal "/private/etc/zshrc") (literal "/private/etc/gitconfig") (literal "/private/etc/gitattributes")))
(allow file-read-metadata file-test-existence (require-any
	(literal "/etc") (literal "/tmp") (literal "/var") (literal "/dev") (literal "/private/etc") (literal "/private/tmp")
	(path-ancestors "/Library/Developer/CommandLineTools") (path-ancestors "/private/var/db/xcode_select_link")
	(path-ancestors "/System/Volumes/Preboot/Cryptexes") (path-ancestors "/usr/local/bin")))

(allow file-read* (require-any
	(literal "/dev/null") (literal "/dev/zero") (literal "/dev/random") (literal "/dev/urandom")
	(literal "/dev/dtracehelper") (literal "/dev/tty") (literal "/dev/ptmx") (subpath "/dev/fd")))
(allow file-write-data (require-any
	(literal "/dev/null") (literal "/dev/zero") (literal "/dev/dtracehelper") (literal "/dev/tty")
	(literal "/dev/ptmx") (subpath "/dev/fd")))
(allow file-ioctl (require-any (literal "/dev/dtracehelper") (literal "/dev/tty") (literal "/dev/ptmx")
	(regex #"^/dev/ttys[0-9]+$")))
(allow file-read-metadata (regex #"^/dev/ttys[0-9]+$"))
; The terminals that the task opens, and not those of the person.
(allow pseudo-tty)
(allow file-read* file-write* (require-all (regex #"^/dev/ttys[0-9]+$") (extension "com.apple.sandbox.pty")))

(allow sysctl-read (require-any
	(sysctl-name-prefix "hw.") (sysctl-name-prefix "machdep.cpu.") (sysctl-name-prefix "machdep.ptrauth")
	(sysctl-name "kern.argmax") (sysctl-name "kern.boottime") (sysctl-name "kern.hostname")
	(sysctl-name "kern.iossupportversion") (sysctl-name "kern.maxfiles") (sysctl-name "kern.maxfilesperproc")
	(sysctl-name "kern.maxproc") (sysctl-name "kern.ngroups") (sysctl-name "kern.osproductversion")
	(sysctl-name "kern.osrelease") (sysctl-name "kern.ostype") (sysctl-name "kern.osvariant_status")
	(sysctl-name "kern.osversion") (sysctl-name "kern.secure_kernel") (sysctl-name "kern.tcsm_available")
	(sysctl-name "kern.tcsm_enable") (sysctl-name "kern.usrstack64") (sysctl-name "kern.version")
	(sysctl-name "kern.willshutdown") (sysctl-name "sysctl.proc_cputype") (sysctl-name "vm.loadavg")
	(sysctl-name "security.mac.lockdown_mode_state")))
(allow sysctl-write (sysctl-name "kern.tcsm_enable"))

; Who the user is, what changes in the folders (it only tells what can be read from here) and how the
; network is set up, without which `uv` and others written in Rust end at once. Without the rest there is
; no Keychain, no pasteboard, no other apps and nothing started by someone else.
(allow mach-lookup (require-any
	(global-name "com.apple.SystemConfiguration.configd")
	(global-name "com.apple.system.opendirectoryd.libinfo")
	(global-name "com.apple.system.opendirectoryd.membership")
	(global-name "com.apple.FSEvents")))

; Listening is free where nobody else does, and going out is not. Names are not resolved here either:
; asking for one already tells it to someone.
(allow network-bind network-inbound (local ip "*:*"))
(allow network-bind network-inbound network-outbound (require-any
	(subpath (param "TEMPORARY")) (subpath (param "COPY")) (subpath (param "PRIVATE"))))
(allow system-socket (require-any (socket-domain AF_UNIX) (socket-domain AF_INET) (socket-domain AF_INET6)
	(socket-domain AF_ROUTE)))
(allow ipc-posix-sem* ipc-posix-shm* (ipc-posix-name-prefix (param "NAME")))
"#;

/// How many ports of this computer are kept for each task.
const PORTS: usize = 8;
/// Below those that the system gives to who doesn't ask for one.
const PORT_RANGE: std::ops::Range<u16> = 47_000..49_000;
static TAKEN: Mutex<BTreeSet<u16>> = Mutex::new(BTreeSet::new());

/// Ports where nobody listened, that no other task has.
struct Ports(Vec<u16>);

impl Ports {
	fn take() -> Self {
		let mut taken = TAKEN.lock().unwrap_or_else(PoisonError::into_inner);
		let length = PORT_RANGE.end - PORT_RANGE.start;
		let first = (unique() % u64::from(length)) as u16;
		let is_free = |port: &u16| {
			// Asked in each one, because in the same port there can be a different server for each address.
			let addresses: [IpAddr; 4] = [
				Ipv4Addr::UNSPECIFIED.into(),
				Ipv4Addr::LOCALHOST.into(),
				Ipv6Addr::UNSPECIFIED.into(),
				Ipv6Addr::LOCALHOST.into(),
			];
			addresses
				.into_iter()
				.all(|address| match TcpListener::bind((address, *port)) {
					Ok(_) => true,
					Err(error) => error.kind() != io::ErrorKind::AddrInUse,
				})
		};
		let ports: Vec<_> = (0..length)
			.map(|step| PORT_RANGE.start + (first + step) % length)
			.filter(|port| !taken.contains(port))
			.filter(is_free)
			.take(PORTS)
			.collect();
		taken.extend(&ports);
		Self(ports)
	}
}

impl Drop for Ports {
	fn drop(&mut self) {
		let mut taken = TAKEN.lock().unwrap_or_else(PoisonError::into_inner);
		for port in &self.0 {
			taken.remove(port);
		}
	}
}

/// What there is before the proxy, which needs to know who is inside.
pub(super) struct Beginning {
	members: Arc<Members>,
	ports: Ports,
	proxy: std::cell::Cell<u16>,
}

impl Beginning {
	pub(super) fn new(_: &Places) -> Result<Self, WallError> {
		if !Path::new(SANDBOX_EXEC).is_file() {
			return Err(WallError::ToolMissing("sandbox-exec".into()));
		}
		Ok(Self {
			members: Arc::new(Members::new()),
			ports: Ports::take(),
			proxy: Default::default(),
		})
	}

	pub(super) fn door(&self) -> io::Result<TcpListener> {
		let door = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
		self.proxy.set(door.local_addr()?.port());
		Ok(door)
	}

	pub(super) fn own_server(&self) -> Box<OwnServer> {
		let members = self.members.clone();
		Box::new(move |port| members.connect(port))
	}

	pub(super) fn finish(self, places: &Places) -> Result<System, WallError> {
		let tools = places.base.join("tools");
		fs::create_dir(&tools)?;
		let mktemp = tools.join("mktemp");
		fs::write(&mktemp, MKTEMP)?;
		fs::set_permissions(&mktemp, fs::Permissions::from_mode(0o755))?;

		let proxy = self.proxy.get();
		let profile = Profile::new(places, &tools, &self.members.name, proxy, &self.ports.0);
		Ok(System {
			profile,
			members: self.members,
			ports: self.ports,
			proxy,
			tools,
		})
	}
}

/// The one of macOS writes in the temporary folder of the person, whatever `TMPDIR` says, unless it is
/// told the whole path.
const MKTEMP: &str = r#"#!/bin/sh
case "$1" in --*) exec /usr/bin/mktemp "$@" ;; esac
flags= prefix=tmp folder=${TMPDIR%/}
while getopts dqut:p: option; do
	case $option in
		t) prefix=$OPTARG ;;
		p) folder=$OPTARG ;;
		*) flags="$flags -$option" ;;
	esac
done
shift $((OPTIND - 1))
[ $# -gt 0 ] || set -- "$folder/$prefix.XXXXXXXXXX"
exec /usr/bin/mktemp $flags "$@"
"#;

pub(super) struct System {
	profile: Profile,
	members: Arc<Members>,
	ports: Ports,
	proxy: u16,
	tools: PathBuf,
}

impl System {
	pub(super) fn command(&self, program: &Path, _: &Places) -> Command {
		start(&self.profile(), program)
	}

	pub(super) fn errand(&self, program: &Path, _: &Places) -> (Command, Errand) {
		let members = Members::new();
		let mut profile = self.profile();
		profile
			.values
			.push(("ERRAND".into(), (&members.name).into()));
		profile.add("(allow mach-lookup (global-name (param \"ERRAND\")))");
		(start(&profile, program), Errand(members))
	}

	pub(super) fn crowd(&self) -> Crowd {
		Crowd(self.members.clone())
	}

	/// The rules for what starts now, which finds taken the ports of everybody else. For the system each
	/// address has ports of its own: in the one of a server of the person, another of the task would get
	/// what was for it, with its passwords.
	fn profile(&self) -> Profile {
		let mut profile = self.profile.clone();
		let (_, others) = self.members.sockets();
		let others = others.iter().filter(|socket| socket.listens);
		let mut others: BTreeSet<u16> = others.map(|socket| socket.port).collect();
		// Ours is there for sure: without it the system tells of them in some way that is not known here,
		// and then nobody can say which ones are taken.
		if !others.contains(&self.proxy) {
			profile.add("(deny network-bind (with errno EADDRINUSE) (local ip \"*:*\"))");
			for port in self.ports() {
				profile.add(&format!(
					"(allow network-bind (local ip \"localhost:{port}\"))"
				));
			}
			return profile;
		}
		let kept = TAKEN.lock().unwrap_or_else(PoisonError::into_inner);
		others.extend(kept.iter().filter(|port| !self.ports.0.contains(port)));
		for port in others {
			profile.add(&format!(
				"(deny network-bind (with errno EADDRINUSE) (local ip \"*:{port}\"))"
			));
		}
		profile
	}

	fn behind_the_wall(&self) -> Command {
		self.profile.put_on()
	}
}

fn start(profile: &Profile, program: &Path) -> Command {
	let mut command = profile.put_on();
	command.arg(program);
	prepare_to_fork();
	// SAFETY: it runs between `fork` and `exec`, and only makes calls to the system.
	unsafe { command.pre_exec(leave_the_app) };
	command
}

/// The processes of one program and of all that it started, which have a mark of their own besides that
/// of the wall.
pub(super) struct Errand(Members);

impl Drop for Errand {
	fn drop(&mut self) {
		self.0.kill();
	}
}

/// All that is inside, for who only counts it and ends it.
pub(super) struct Crowd(Arc<Members>);

impl Crowd {
	pub(super) fn usage(&self) -> Usage {
		let inside = every_process()
			.into_iter()
			.filter(|process| self.0.is_inside(*process));
		inside.fold(Usage::default(), |so_far, process| Usage {
			processes: so_far.processes + 1,
			memory: so_far.memory + memory_of(process),
		})
	}

	pub(super) fn end(&self) {
		self.0.kill();
	}
}

/// What the system says that a process costs, with what is compressed and what went to the disk.
pub(super) fn memory_of(process: libc::pid_t) -> u64 {
	// SAFETY: a list of bytes is a valid value for it, and the system writes at most its size.
	unsafe {
		let mut about: libc::rusage_info_v2 = std::mem::zeroed();
		let read = libc::proc_pid_rusage(
			process,
			libc::RUSAGE_INFO_V2,
			(&raw mut about).cast::<libc::rusage_info_t>(),
		);
		if read == 0 {
			about.ri_phys_footprint
		} else {
			0
		}
	}
}

/// The memory of this computer.
pub(super) fn memory() -> u64 {
	let mut memory = 0_u64;
	let mut size = size_of_val(&memory);
	// SAFETY: it writes at most `size` bytes, which is what the number takes.
	unsafe {
		libc::sysctlbyname(
			c"hw.memsize".as_ptr(),
			(&raw mut memory).cast(),
			&mut size,
			std::ptr::null_mut(),
			0,
		);
	}
	memory
}

pub(super) fn processes_of_the_person() -> u64 {
	every_process().len() as u64
}

impl Profile {
	fn put_on(&self) -> Command {
		let mut command = Command::new(SANDBOX_EXEC);
		command.arg("-p").arg(&self.text);
		for (name, value) in &self.values {
			let mut definition = OsString::from(format!("{name}="));
			definition.push(value);
			command.arg("-D").arg(definition);
		}
		command
	}
}

impl System {
	/// Tries to read from inside something that is outside.
	pub(super) fn check(&self) -> Result<(), WallError> {
		let outside = self.tools.with_file_name("outside");
		fs::write(&outside, "")?;
		let done = self
			.behind_the_wall()
			.args([
				"/bin/sh",
				"-c",
				r#"/bin/cat "$1" 2>/dev/null && exit 3; exit 0"#,
				"sh",
			])
			.arg(&outside)
			.apart()
			.env_clear()
			.current_dir("/")
			.stdin(Stdio::null())
			.output()?;
		let said = String::from_utf8_lossy(&done.stderr);
		match done.status.code() {
			Some(0) => Ok(()),
			Some(3) => Err(WallError::Leaks),
			_ if said.contains("sandbox_apply: Operation not permitted") => {
				Err(WallError::AlreadyInside)
			}
			_ => Err(WallError::Rejected(format!(
				"{}: {}",
				done.status,
				said.trim()
			))),
		}
	}

	pub(super) fn mark(&self) -> Option<&str> {
		Some(&self.members.name)
	}

	pub(super) fn own_tools(&self) -> Option<PathBuf> {
		Some(self.tools.clone())
	}

	pub(super) fn proxy_port(&self) -> u16 {
		self.proxy
	}

	pub(super) fn servers(&self) -> Vec<u16> {
		let (own, _) = self.members.sockets();
		let listening = own.iter().filter(|socket| socket.listens);
		let ports: BTreeSet<u16> = listening.map(|socket| socket.port).collect();
		ports.into_iter().collect()
	}

	pub(super) fn way_out(&self) -> io::Result<SocketAddr> {
		Ok(SocketAddr::from(([127, 0, 0, 1], self.proxy)))
	}

	pub(super) fn ports(&self) -> &[u16] {
		&self.ports.0
	}

	pub(super) fn environment(&self, places: &Places) -> Vec<(OsString, OsString)> {
		let mut out = vec![
			// The certificates are in the Keychain for who doesn't look in this file.
			("SSL_CERT_FILE".into(), "/etc/ssl/cert.pem".into()),
			// Where `git` and `cc` note which Xcode they are of. Without it, each call takes a second more.
			("xcrun_db".into(), places.private.join("xcrun_db").into()),
		];
		// The same folder for the programs that ask the system for it instead of reading `TMPDIR`.
		if let Some(parent) = places.base.parent()
			&& let Ok(inside) = places.temporary.strip_prefix(parent)
		{
			out.push(("DIRHELPER_USER_DIR_SUFFIX".into(), inside.into()));
		}
		out
	}

	pub(super) fn reach(&self, port: u16) -> io::Result<SocketAddr> {
		self.members
			.listening(port)
			.ok_or_else(|| io::ErrorKind::ConnectionRefused.into())
	}

	/// A server of the task listens in this computer itself, and its port goes with it.
	pub(super) fn close_unused(&self) {}

	pub(super) fn can_commit(&self, repository: &Repository) -> bool {
		match repository {
			Repository::None => false,
			Repository::Whole => true,
			Repository::Worktree(worktree) => worktree.branch.is_some(),
		}
	}
}

impl Drop for System {
	fn drop(&mut self) {
		self.members.kill();
	}
}

/// Makes who waits in `accept` look up.
pub(super) fn wake(door: &TcpListener) {
	let _ = door.local_addr().and_then(TcpStream::connect);
}

/// Cuts the last ties with the app: its open files and its terminal, where keys could be written.
///
/// It doesn't start a session, because who gives the task a terminal of its own has to do it.
fn leave_the_app() -> io::Result<()> {
	/// `libc` has it only for Linux.
	const TIOCNOTTY: libc::c_ulong = 0x2000_7471;
	// SAFETY: calls to the system with numbers and a fixed text.
	unsafe {
		let terminal = libc::open(c"/dev/tty".as_ptr(), libc::O_RDWR | libc::O_NOCTTY);
		if terminal != -1 {
			let left = libc::ioctl(terminal, TIOCNOTTY, 0);
			libc::close(terminal);
			if left == -1 {
				return Err(io::Error::last_os_error());
			}
		}
	}
	leave_open_files();
	Ok(())
}

#[derive(Clone)]
struct Profile {
	text: String,
	values: Vec<(String, OsString)>,
}

impl Profile {
	fn new(places: &Places, tools: &Path, name: &str, proxy: u16, ports: &[u16]) -> Self {
		let mut profile = Self {
			text: RULES.to_owned(),
			values: Vec::new(),
		};
		profile.values.push(("NAME".into(), name.into()));
		// The mark that tells who is inside: see `Members`.
		profile.add("(allow mach-lookup (global-name (param \"NAME\")))");

		for port in ports.iter().chain([&proxy]) {
			profile.add(&format!(
				"(allow network-outbound (remote ip \"localhost:{port}\"))"
			));
		}

		// The rest of the project isn't there, as on Linux. Codex looks in it for the hooks of a worktree,
		// and doesn't start when it's told that it may not.
		if let Repository::Worktree(worktree) = &places.repository
			&& worktree.common.ends_with(".git")
			&& let Some(project) = worktree.common.parent()
		{
			let project = profile.parameter(project);
			profile.add(&format!(
				"(deny file-read* (with errno ENOENT) (subpath {project}))"
			));
		}
		let xcode = xcode();
		for place in places
			.readable
			.iter()
			.map(PathBuf::as_path)
			.chain([tools])
			.chain(xcode.as_deref())
		{
			let place = profile.parameter(place);
			profile.add(&format!(
				"(open-to-read (subpath {place}))(allow file-read-metadata (path-ancestors {place}))"
			));
		}

		profile
			.values
			.push(("TEMPORARY".into(), places.temporary.clone().into()));
		profile
			.values
			.push(("COPY".into(), places.copy.clone().into()));
		profile
			.values
			.push(("PRIVATE".into(), places.private.clone().into()));
		let mut roots: Vec<_> = ["TEMPORARY", "COPY", "PRIVATE"]
			.map(|name| format!("(param \"{name}\")"))
			.into();
		roots.extend(places.writable.iter().map(|place| profile.parameter(place)));
		for root in &roots {
			profile.add(&format!(
				"(open-to-write (subpath {root}))(allow file-read-metadata (path-ancestors {root}))"
			));
		}
		// Changing one of them for a link would move the wall the next time it goes up.
		for root in &roots {
			profile.add(&format!(
				"(deny file-write-create file-write-unlink (literal {root}))"
			));
		}
		for place in &places.sealed {
			let place = profile.parameter(place);
			profile.add(&format!("(deny file-write* file-link (subpath {place}))"));
		}

		match &places.repository {
			// A repository that appears later is the task's, and nobody outside should trust it. But it
			// could be taken for the one of the copy.
			Repository::None => profile
				.add(r#"(deny file-write* (subpath (string-append (param "COPY") "/.git")))"#),
			Repository::Whole => profile.add(OWN_REPOSITORY),
			Repository::Worktree(worktree) if places.who.of_others() => {
				profile.show_worktree(worktree);
			}
			Repository::Worktree(worktree) => {
				profile.open_worktree(worktree);
				profile.add(NO_LINKS);
			}
		}
		if places.who == Who::Reader {
			profile.add(FOLLOWS_NOTHING);
		}
		profile
	}

	fn add(&mut self, rule: &str) {
		self.text.push_str(rule);
		self.text.push('\n');
	}

	fn parameter(&mut self, path: &Path) -> String {
		let name = format!("P{}", self.values.len());
		self.values.push((name.clone(), path.into()));
		format!("(param \"{name}\")")
	}

	/// What is in the repository can only be read.
	fn show_worktree(&mut self, worktree: &Worktree) {
		self.values
			.push(("COMMON".into(), worktree.common.clone().into()));
		self.add(SHUT_WORKTREE);
	}

	fn open_worktree(&mut self, worktree: &Worktree) {
		self.values
			.push(("COMMON".into(), worktree.common.clone().into()));
		self.values
			.push(("OWN".into(), worktree.own.clone().into()));
		self.add(WORKTREE);
		let Some(branch) = &worktree.branch else {
			return;
		};
		for root in [worktree.common.clone(), worktree.common.join("logs")] {
			let file = root.join(branch);
			let mut lock = file.clone().into_os_string();
			lock.push(".lock");
			for file in [file.clone(), lock.into()] {
				let file = self.parameter(&file);
				self.add(&format!("(allow file-write* (literal {file}))"));
			}
			// `fix` in `fix/login` isn't there until the first commit if the branches are packed.
			let between = file
				.ancestors()
				.skip(1)
				.take_while(|folder| *folder != root.join("refs/heads"));
			for folder in between.map(Path::to_owned).collect::<Vec<_>>() {
				let folder = self.parameter(&folder);
				self.add(&format!(
					"(allow file-write-create (require-all (literal {folder}) (vnode-type DIRECTORY)))"
				));
			}
		}
	}
}

/// What git runs by itself when someone uses the copy from outside: hooks and some lines of `config`.
const OWN_REPOSITORY: &str = r#"
(deny file-write-create file-write-unlink (literal (string-append (param "COPY") "/.git")))
(deny file-write* (regex (string-append "^" (regex-quote (param "COPY"))
	"/\.git/(modules/.+/)?(config|config\.lock|config\.worktree|hooks|hooks/.*|commondir)$")))
"#;

/// Objects are added and never changed: they are of all the branches. git writes each one with a
/// temporary name and then gives it its own.
const WORKTREE: &str = r#"
(deny file-write* (literal (string-append (param "COPY") "/.git")))
(allow file-read* file-test-existence (subpath (param "COMMON")))
(allow file-read-metadata (path-ancestors (param "COMMON")))
(allow file-write* (subpath (param "OWN")))
(deny file-write-create file-write-unlink (literal (param "OWN")))
(deny file-write* (regex (string-append "^" (regex-quote (param "OWN"))
	"/(commondir|gitdir|config\.worktree|modules/.+/(config|hooks|hooks/.*))$")))
(define (object pattern) (regex (string-append "^" (regex-quote (param "COMMON")) "/objects/" pattern "$")))
(allow file-write-create (require-any
	(object "[0-9a-f][0-9a-f]") (object "[0-9a-f][0-9a-f]/[0-9a-f]+") (object "pack/pack-[0-9a-f]+\.[a-z]+")))
(allow file-write-times (object ".*"))
(allow file-write* (require-any (object "[0-9a-f][0-9a-f]/tmp_obj_[^/]+") (object "pack/tmp_[^/]+")))
"#;

/// git follows a link that is where it writes, and outside it writes anywhere. A folder that is brought
/// with one inside is not seen, so the one of the logs stays where it is.
const NO_LINKS: &str = r#"
(deny file-write-create (require-all (subpath (param "COMMON")) (vnode-type SYMLINK)))
(deny file-link (subpath (param "COMMON")))
(deny file-write-unlink (literal (string-append (param "OWN") "/logs")))
"#;

/// git outside trusts all of it: nothing that code of others leaves can be there.
const SHUT_WORKTREE: &str = r#"
(allow file-read* file-test-existence (subpath (param "COMMON")))
(allow file-read-metadata (path-ancestors (param "COMMON")))
(deny file-write* file-link (require-any
	(subpath (param "COMMON")) (subpath (string-append (param "COPY") "/.git"))))
"#;

/// Without this right the system doesn't go through a link either. And what is in the copy is to be read,
/// not to run.
const FOLLOWS_NOTHING: &str = r#"
(deny file-read-metadata file-read-data (require-all (subpath (param "COPY")) (vnode-type SYMLINK)))
(deny process-exec* file-map-executable (subpath (param "COPY")))
"#;

/// The folder of the tools that `git` and `cc` are, if the person chose Xcode and not the small ones.
fn xcode() -> Option<PathBuf> {
	let chosen = fs::canonicalize("/var/db/xcode_select_link").ok()?;
	let app = chosen.ancestors().find(|folder| {
		folder
			.extension()
			.is_some_and(|extension| extension == "app")
	})?;
	Some(app.to_owned())
}

unsafe extern "C" {
	/// Whether a process may do something. It isn't in the headers, but browsers live on it.
	fn sandbox_check(process: libc::pid_t, operation: *const c_char, kind: c_int, ...) -> c_int;
}

/// How the name of the service of each wall begins.
const MARK: &str = "astreo.wall.";

/// Ends what is inside of a wall of an Astreo that is gone.
pub(super) fn end_left(mark: &str) {
	if mark.starts_with(MARK) {
		Members::named(mark.to_owned()).kill();
	}
}

/// Everything that runs inside, whoever started it and however it tried to detach itself.
///
/// The profile lets in a service with a name that only this wall has. Who can look for it and can't look
/// for any other is inside, and that can't be put off: a process never leaves its sandbox.
struct Members {
	name: String,
	own: CString,
	other: CString,
}

/// A socket of a process that waits for connections, or has one.
struct TcpSocket {
	/// The last that did something with it. One that nobody has taken yet is of who listens there.
	process: libc::pid_t,
	port: u16,
	peer: u16,
	listens: bool,
	version_4: bool,
}

impl Members {
	fn new() -> Self {
		Self::named(format!("{MARK}{:016x}", unique()))
	}

	fn named(name: String) -> Self {
		let other = format!("{name}.other");
		let plain = |name: &str| CString::new(name).unwrap_or_default();
		Self {
			own: plain(&name),
			other: plain(&other),
			name,
		}
	}

	fn is_inside(&self, process: libc::pid_t) -> bool {
		const GLOBAL_NAME: c_int = 2;
		const WITHOUT_REPORT: c_int = 0x4000_0000;
		let refused = |name: &CString| {
			// SAFETY: the texts live through the call, and this kind of filter takes one text.
			unsafe {
				sandbox_check(
					process,
					c"mach-lookup".as_ptr(),
					GLOBAL_NAME | WITHOUT_REPORT,
					name.as_ptr(),
				)
			}
		};
		// In this order. A process may be putting its own wall on right now, ours or of any other app, and
		// until then it may look for everything: asked the other way, it would pass for one of this wall.
		refused(&self.other) == 1 && refused(&self.own) == 0
	}

	/// `sandbox-exec` with our profile, that hasn't put it on yet.
	fn is_entering(&self, process: libc::pid_t) -> bool {
		// SAFETY: a list of bytes is a valid value for it, and the system writes at most its size.
		let about = unsafe {
			let mut about: libc::proc_bsdshortinfo = std::mem::zeroed();
			let size = size_of_val(&about) as c_int;
			let read = libc::proc_pidinfo(
				process,
				libc::PROC_PIDT_SHORTBSDINFO,
				0,
				(&raw mut about).cast(),
				size,
			);
			if read != size {
				return false;
			}
			about
		};
		about.pbsi_ppid == std::process::id()
			&& arguments(process)
				.windows(self.name.len())
				.any(|part| part == self.name.as_bytes())
	}

	fn kill(&self) {
		let alive = || {
			every_process().into_iter().filter(|process| {
				(self.is_inside(*process) || self.is_entering(*process)) && !is_dead(*process)
			})
		};
		// SAFETY: a call with numbers.
		let send = |process, signal| unsafe { libc::kill(process, signal) };
		let limit = || Instant::now() + Duration::from_secs(5);
		// Stopped first: those that multiply do it as fast as they are ended, and each one that ends makes
		// room for another.
		let (until, mut stopped) = (limit(), HashSet::new());
		let mut quiet = 0;
		// Twice, because while the list is being made one can leave another behind.
		while quiet < 2 && Instant::now() < until {
			quiet += 1;
			for process in alive() {
				if stopped.insert(process) {
					send(process, libc::SIGSTOP);
					quiet = 0;
				}
			}
		}
		let (until, mut quiet) = (limit(), 0);
		while quiet < 2 && Instant::now() < until {
			quiet += 1;
			for process in alive() {
				send(process, libc::SIGKILL);
				quiet = 0;
			}
			if quiet == 0 {
				thread::sleep(Duration::from_millis(2));
			}
		}
	}

	/// Every socket of the computer: those of what is inside, and the rest.
	fn sockets(&self) -> (Vec<TcpSocket>, Vec<TcpSocket>) {
		let (mut own, others): (Vec<_>, Vec<_>) =
			(every_socket().into_iter()).partition(|socket| self.is_inside(socket.process));
		// A server that goes to the background leaves its socket to another process, and the system still
		// tells of the first one.
		let (left, mut others): (Vec<_>, Vec<_>) =
			(others.into_iter()).partition(|socket| socket.listens && is_dead(socket.process));
		if !left.is_empty() {
			let held: HashSet<_> = (every_process().into_iter())
				.filter(|process| self.is_inside(*process))
				.flat_map(ports_of)
				.collect();
			for socket in left {
				if held.contains(&socket.port) {
					own.push(socket);
				} else {
					others.push(socket);
				}
			}
		}
		(own, others)
	}

	/// Where the task listens in that port.
	fn listening(&self, port: u16) -> Option<SocketAddr> {
		let (own, _) = self.sockets();
		let mut there = own
			.iter()
			.filter(|socket| socket.listens && socket.port == port)
			.peekable();
		there.peek()?;
		let address: IpAddr = if there.any(|socket| socket.version_4) {
			Ipv4Addr::LOCALHOST.into()
		} else {
			Ipv6Addr::LOCALHOST.into()
		};
		Some((address, port).into())
	}

	/// Connects to a server of the task, and says nothing until it is sure that it is: in the same port
	/// there can also be one of the person, in another address.
	fn connect(&self, port: u16) -> Option<TcpStream> {
		let address = self.listening(port)?;
		let stream = TcpStream::connect_timeout(&address, Duration::from_secs(5)).ok()?;
		let peer = stream.local_addr().ok()?.port();
		let limit = Instant::now() + Duration::from_secs(20);
		let mut pause = Duration::from_micros(200);
		while Instant::now() < limit {
			let (own, _) = self.sockets();
			let is_it = |socket: &TcpSocket| socket.port == port && socket.peer == peer;
			if own.iter().any(is_it) {
				return Some(stream);
			}
			thread::sleep(pause);
			pause = (pause * 2).min(Duration::from_millis(50));
		}
		None
	}
}

fn every_process() -> Vec<libc::pid_t> {
	// SAFETY: it writes at most the size that it is given.
	unsafe {
		let count = libc::proc_listallpids(std::ptr::null_mut(), 0).max(0) as usize;
		// More, for those that start between one call and the other.
		let mut all = vec![0; count + 256];
		let size = (all.len() * size_of::<libc::pid_t>()) as c_int;
		let count = libc::proc_listallpids(all.as_mut_ptr().cast(), size).max(0) as usize;
		all.truncate(count);
		all
	}
}

/// It was killed and who started it hasn't asked yet how it ended.
fn is_dead(process: libc::pid_t) -> bool {
	// SAFETY: a list of bytes is a valid value for it, and the system writes at most its size.
	unsafe {
		let mut about: libc::proc_bsdshortinfo = std::mem::zeroed();
		let size = size_of_val(&about) as c_int;
		let read = libc::proc_pidinfo(
			process,
			libc::PROC_PIDT_SHORTBSDINFO,
			0,
			(&raw mut about).cast(),
			size,
		);
		read != size || about.pbsi_status == libc::SZOMB
	}
}

/// The arguments of a process, one behind another as the system keeps them.
fn arguments(process: libc::pid_t) -> Vec<u8> {
	let mut name = [libc::CTL_KERN, libc::KERN_PROCARGS2, process];
	let mut bytes = vec![0_u8; 1024 * 1024];
	let mut size = bytes.len();
	// SAFETY: it writes at most `size` bytes, and says there how many.
	let result = unsafe {
		libc::sysctl(
			name.as_mut_ptr(),
			name.len() as u32,
			bytes.as_mut_ptr().cast(),
			&mut size,
			std::ptr::null_mut(),
			0,
		)
	};
	bytes.truncate(if result == 0 { size } else { 0 });
	bytes
}

/// The start of `socket_fdinfo` in `sys/proc_info.h`, up to what is read here. `libc` doesn't have it.
#[repr(C)]
struct SocketInfo {
	about: [u8; 256],
	kind: c_int,
	reserved: u32,
	peer_port: c_int,
	port: c_int,
	rest: [u8; 520],
}

const _: () = assert!(size_of::<SocketInfo>() == 792);

/// Every TCP socket of the computer, as the system keeps them. None when it says it in some other way.
///
/// The files of a process are not looked at for this. While one is being started it has those of who
/// starts it, and to look at one of them in that moment breaks it for good for its owner too: whoever
/// waits there is told that it is closed.
fn every_socket() -> Vec<TcpSocket> {
	// The parts of each one come one behind another, with their size and kind at the start and as they are
	// in `bsd/netinet/in_pcb.h`, `bsd/sys/socketvar.h` and `bsd/netinet/tcp_var.h` of the system.
	const ADDRESSES: u32 = 0x10;
	const SOCKET: u32 = 0x1;
	const CONNECTION: u32 = 0x20;
	const LISTENS: u32 = 1;
	const VERSION_4: u8 = 1;

	let table = c"net.inet.tcp.pcblist_n".as_ptr();
	let mut size = 0;
	// SAFETY: without a place to write to, it only says how much there is.
	let result = unsafe { libc::sysctlbyname(table, null_mut(), &raw mut size, null_mut(), 0) };
	if result != 0 {
		return Vec::new();
	}
	// More, for those that come between one call and the other.
	let mut bytes = vec![0_u8; size + 64 * 1024];
	size = bytes.len();
	// SAFETY: it writes at most `size` bytes, and says there how many.
	let result = unsafe {
		let to = bytes.as_mut_ptr().cast();
		libc::sysctlbyname(table, to, &raw mut size, null_mut(), 0)
	};
	bytes.truncate(if result == 0 { size } else { 0 });

	let word = |part: &[u8], at: usize| {
		let word = part.get(at..at + 4)?;
		Some(u32::from_ne_bytes(word.try_into().ok()?))
	};
	let port = |part: &[u8], at: usize| {
		let port = part.get(at..at + 2)?;
		Some(u16::from_be_bytes(port.try_into().ok()?))
	};
	let mut found = Vec::new();
	let (mut ends, mut process) = (None, None);
	let mut left = &bytes[..];
	while let Some(size) = word(left, 0) {
		let size = size as usize;
		let (Some(part), true) = (left.get(..size), size > 0) else {
			break;
		};
		// The first and the last one are of the whole table, and smaller than any other.
		match word(part, 4).filter(|_| size > 24) {
			Some(ADDRESSES) => {
				ends = port(part, 16).zip(port(part, 18)).zip(part.get(44));
			}
			Some(SOCKET) => process = word(part, 68),
			Some(CONNECTION) => {
				if let (Some(((peer, port), version)), Some(process), Some(state)) =
					(ends.take(), process.take(), word(part, 36))
				{
					found.push(TcpSocket {
						process: process.cast_signed(),
						port,
						peer,
						listens: state == LISTENS,
						version_4: version & VERSION_4 != 0,
					});
				}
			}
			_ => {}
		}
		left = left.get(size.next_multiple_of(8)..).unwrap_or_default();
	}
	found
}

/// The ports where a process waits for connections. Only for what is inside of a wall: see
/// [`every_socket`].
fn ports_of(process: libc::pid_t) -> Vec<u16> {
	const SOCKET: u32 = 2;
	const ABOUT_SOCKET: c_int = 3;
	const TCP: c_int = 2;
	// SAFETY: each call writes at most the size that it is given, in a place of that size, and any bytes
	// are a valid value for what is read.
	unsafe {
		let size = libc::proc_pidinfo(process, libc::PROC_PIDLISTFDS, 0, std::ptr::null_mut(), 0)
			.max(0) as usize;
		let mut files = vec![
			libc::proc_fdinfo {
				proc_fd: 0,
				proc_fdtype: 0
			};
			size / size_of::<libc::proc_fdinfo>() + 32
		];
		let size = (files.len() * size_of::<libc::proc_fdinfo>()) as c_int;
		let size = libc::proc_pidinfo(
			process,
			libc::PROC_PIDLISTFDS,
			0,
			files.as_mut_ptr().cast(),
			size,
		)
		.max(0) as usize;
		files.truncate(size / size_of::<libc::proc_fdinfo>());

		let mut found = Vec::new();
		for file in files.iter().filter(|file| file.proc_fdtype == SOCKET) {
			let mut about: SocketInfo = std::mem::zeroed();
			let size = size_of::<SocketInfo>() as c_int;
			let into = (&raw mut about).cast::<c_void>();
			if libc::proc_pidfdinfo(process, file.proc_fd, ABOUT_SOCKET, into, size) == size
				&& about.kind == TCP
			{
				found.push(u16::from_be(about.port as u16));
			}
		}
		found
	}
}

#[cfg(test)]
mod tests {
	use std::{
		io::{Read, Write},
		os::unix::net::UnixStream,
		sync::atomic::{AtomicBool, Ordering},
	};

	use super::*;

	#[test]
	fn to_ask_who_listens_breaks_no_socket_of_who_starts_programs() {
		let (mut here, mut there) = UnixStream::pair().unwrap();
		let hears = thread::spawn(move || {
			let mut heard = [0];
			there.read_exact(&mut heard).map(|()| heard)
		});
		let ended = AtomicBool::new(false);
		thread::scope(|scope| {
			scope.spawn(|| {
				let nobody = Members::new();
				while !ended.load(Ordering::Relaxed) {
					nobody.sockets();
				}
			});
			// Without `apart`, which is what other programs of the computer are kept from.
			let starts = || (0..1000).for_each(|_| drop(Command::new("/usr/bin/true").status()));
			let starting = [(); 8].map(|()| scope.spawn(starts));
			for some in starting {
				some.join().unwrap();
			}
			ended.store(true, Ordering::Relaxed);
		});
		here.write_all(b"a").unwrap();
		assert_eq!(hears.join().unwrap().unwrap(), *b"a");
	}

	#[test]
	fn a_program_that_is_putting_its_own_wall_on_is_not_taken_for_ours() {
		const ANOTHER: &str = "(version 1)(allow default)(deny mach-lookup)";
		let nobody = Members::new();
		for _ in 0..100 {
			let mut other = Command::new(SANDBOX_EXEC);
			other.args(["-p", ANOTHER, "/usr/bin/true"]);
			let mut other = other.spawn().unwrap();
			while other.try_wait().unwrap().is_none() {
				let taken = (0..200).any(|_| nobody.is_inside(other.id() as libc::pid_t));
				assert!(!taken);
			}
		}
	}
}
