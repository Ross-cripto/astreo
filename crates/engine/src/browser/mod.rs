//! Pages of the web drawn by a browser of this computer, without a window.
//!
//! [`Browser::open`] starts the browser the person has, with a folder of its own, and speaks to it
//! over two pipes. Its [`Page`] gives the pictures of what is on screen, which the window paints, and
//! takes what the person does. None of that goes through the engine's thread.
//!
//! The browser runs outside the wall of the task, with its own sandbox up, and everything that its
//! pages ask for goes to the proxy of that wall: a page reaches what its task reaches.

mod control;
mod find;
mod frame;
mod input;
mod launch;
mod page;
mod pipe;
mod point;
#[cfg(test)]
pub(crate) mod tests;

use std::{
	hash::{BuildHasher, RandomState},
	io,
	net::SocketAddr,
	path::PathBuf,
	process::Child,
	sync::Arc,
	thread::{self, JoinHandle},
	time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use serde_json::json;

pub use control::{Look, Refusal, Reins, Shot, Touch};
pub use find::{Installed, installed};
pub use frame::Frame;
pub use input::{Input, Key, Modifiers, MouseButton, Spot};
pub(crate) use page::{Act, Far};
pub use page::{
	Answer, Area, Asks, Choice, Download, Hands, List, NotAPage, Page, Sight, Trouble, Viewport,
};
pub use point::{Kind, Pointed, Source};

/// Chrome forks as it starts on macOS, and once in many times, in a busy computer, stays there for
/// ever. Then another is started. The second waits longer because the first time of all the system
/// checks a browser before it lets it start.
const STARTS: [Duration; 2] = [Duration::from_secs(10), Duration::from_secs(40)];
const ANSWER: Duration = Duration::from_secs(10);
const GOODBYE: Duration = Duration::from_secs(4);

#[derive(Clone, Debug)]
pub struct Options {
	pub program: PathBuf,
	/// A folder only for this browser, where what the pages save stays. What is behind the wall can't
	/// have it: who writes in it decides how the browser works.
	pub profile: PathBuf,
	/// The proxy of the wall, where all that the pages ask for goes: [`crate::sandbox::Enclosure::way_out`].
	pub way_out: SocketAddr,
	/// How many pixels of the screen there are in one of the page.
	pub scale: f32,
	pub view: Viewport,
	/// Who has the page first. Only the one of a bot can change hands.
	pub hands: Hands,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpenError {
	Folder(#[serde(with = "crate::link::kind")] io::ErrorKind),
	Start(#[serde(with = "crate::link::kind")] io::ErrorKind),
	/// It started and does not work as a browser of this kind does.
	Broken,
}

/// A browser that is open. Dropping it ends it and waits until it is gone, so not in a thread that
/// someone waits for.
pub struct Browser {
	page: Arc<Page>,
	child: Child,
	threads: Vec<JoinHandle<()>>,
	downloads: PathBuf,
	/// How long it has to close by itself.
	goodbye: Duration,
}

impl Browser {
	/// Starts the browser with a blank page. It can take seconds.
	pub fn open(options: Options) -> Result<Self, OpenError> {
		let [first, second] = STARTS;
		match Self::start(&options, first) {
			Err(OpenError::Broken) => Self::start(&options, second),
			other => other,
		}
	}

	fn start(options: &Options, wait: Duration) -> Result<Self, OpenError> {
		let folder = |error: io::Error| OpenError::Folder(error.kind());
		launch::prepare(&options.profile).map_err(folder)?;
		let downloads = options.profile.join("Downloads");
		let _ = std::fs::remove_dir_all(&downloads);
		std::fs::create_dir_all(&downloads).map_err(folder)?;
		let scale = options.scale.clamp(1., 4.);
		let command = launch::command(&options.program, &options.profile, options.way_out, scale);
		let started = |error: io::Error| OpenError::Start(error.kind());
		let (child, line, ear) = pipe::start(command).map_err(started)?;

		let event = format!("astreo-{:x}", unique());
		let script = |script: &str| script.replace("ASTREO_EVENT", &event);
		let scripts = page::Scripts {
			page: script(include_str!("page.js")),
			world: script(include_str!("world.js")),
		};
		let (page, pictures) = Page::new(
			line,
			scripts,
			downloads.clone(),
			scale,
			options.view,
			options.hands,
		);
		let mut browser = Self {
			page: page.clone(),
			child,
			threads: Vec::new(),
			downloads,
			goodbye: Duration::ZERO,
		};
		let hears = page.clone();
		let hears = thread::Builder::new()
			.name("browser".into())
			.spawn(move || {
				ear.listen(&hears.line, |heard| hears.hear(heard));
				hears.ended();
			});
		browser.threads.push(hears.map_err(started)?);
		let draws = thread::Builder::new()
			.name("browser pictures".into())
			.spawn(move || Page::draw(&page, &pictures));
		browser.threads.push(draws.map_err(started)?);
		browser.begin(wait)?;
		browser.goodbye = GOODBYE;
		Ok(browser)
	}

	fn begin(&self, wait: Duration) -> Result<(), OpenError> {
		let call = |method: &str, params, wait| {
			self.page
				.line
				.call("", method, params, wait)
				.map_err(|_| OpenError::Broken)
		};
		call("Browser.getVersion", json!({}), wait)?;
		let downloads = json!({
			"behavior": "allowAndName",
			"downloadPath": self.downloads,
			"eventsEnabled": true,
		});
		call("Browser.setDownloadBehavior", downloads, ANSWER)?;
		let attach = json!({"autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true});
		call("Target.setAutoAttach", attach, ANSWER)?;
		call("Target.createTarget", json!({"url": page::BLANK}), ANSWER)?;
		let until = Instant::now() + wait;
		while !self.page.is_there() {
			if Instant::now() > until {
				return Err(OpenError::Broken);
			}
			thread::sleep(Duration::from_millis(5));
		}
		Ok(())
	}

	pub fn page(&self) -> &Arc<Page> {
		&self.page
	}
}

impl Drop for Browser {
	fn drop(&mut self) {
		self.page.line.send("", "Browser.close", json!({}));
		let until = Instant::now() + self.goodbye;
		while !pipe::has_ended(&self.child) && Instant::now() < until {
			thread::sleep(Duration::from_millis(10));
		}
		// What it saves is in files that stand being cut.
		pipe::kill_group(&self.child);
		let _ = self.child.wait();
		self.page.close_pictures();
		// A program that was started at the same time as the browser can have its pipe too, and then
		// who listens hears nothing of the end.
		let until = Instant::now() + GOODBYE;
		for thread in self.threads.drain(..) {
			while !thread.is_finished() && Instant::now() < until {
				thread::sleep(Duration::from_millis(5));
			}
			if thread.is_finished() {
				let _ = thread.join();
			}
		}
		let _ = std::fs::remove_dir_all(&self.downloads);
	}
}

fn unique() -> u64 {
	// Each one of these has keys of its own, made from what the system gives as random.
	RandomState::new().hash_one(std::process::id())
}
