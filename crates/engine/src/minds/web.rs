//! The browser of a bot: who opens it, where it may go and what it is told of each page.
//!
//! The page draws what it likes from all over the web, but it is only shown to the bot, and only
//! touched by it, in the sites that the person named or let it go to. What a page tries on a bot
//! ends there: it has nowhere to take what it learns.

use std::{
	any::Any,
	sync::{Arc, Mutex, MutexGuard, PoisonError, atomic::Ordering},
	thread,
	time::{Duration, Instant, SystemTime},
};

use serde_json::Value;

use super::{
	act::Hands,
	inputs::{Nothing, WebChoose, WebOpen, WebPress, WebScroll, WebStep, WebWrite, read},
	less,
	look::short,
	place::Nest,
	seat::own_words,
};
use crate::{
	bots::{self, Heard, Power, Verdict, Voice, What},
	browser::{self, Browser, Look, OpenError, Options, Page, Refusal, Reins, Viewport},
	desk::private_folder,
	sandbox::{Enclosure, HostRule, Wall, host_name},
	tools::Reply,
};

/// The most that any of its tools takes, with the browser still to be opened.
pub(super) const TIME: Duration = Duration::from_secs(120);

/// A page that is still loading after this is told as it is.
const LOADS: Duration = Duration::from_secs(20);
/// What a page takes to begin to go somewhere, when it does.
const BEGINS: Duration = Duration::from_secs(2);
/// A page that loads nothing for this long has done what it was going to do.
const QUIET: Duration = Duration::from_millis(400);
/// How many of the last things said in the conversation count as what the person asks now.
const LAST_SAID: usize = 20;

const CLOSED: &str = "Your browser is closed. Open a page with `web_open`.";
const NO_BROWSER: &str = "There is no browser in this computer that Astreo can use.";

/// A browser, and all that has to go on while it is open. The fields go in the order they end.
pub(super) struct Opened {
	pub browser: Browser,
	pub _way: Box<dyn Any + Send>,
}

/// It can take seconds.
pub(super) type Opener = Arc<dyn Fn(&Nest) -> Result<Opened, String> + Send + Sync>;

/// The browser of the person's computer with a folder only of this bot. All it asks of the web goes
/// through the box, which keeps it out of this computer and of its network.
pub(super) fn open(nest: &Nest) -> Result<Opened, String> {
	let program = browser::installed().into_iter().next().ok_or(NO_BROWSER)?;
	let own = nest.own.join("browser");
	let (empty, home) = (own.join("empty"), own.join("home"));
	let broken =
		|error: &dyn std::fmt::Debug| format!("The browser could not be opened: {error:?}.");
	for folder in [&empty, &home] {
		private_folder(folder).map_err(|error| broken(&error.kind()))?;
	}
	let mut wall = Wall::new(&empty, &home);
	wall.hosts = vec![HostRule::anywhere()];
	let wall = Enclosure::raise(wall).map_err(|error| broken(&error))?;
	let browser = Browser::open(Options {
		program: program.program,
		profile: own.join("profile"),
		way_out: wall.way_out().map_err(|error| broken(&error.kind()))?,
		scale: 2.,
		view: Viewport {
			width: 1280,
			height: 800,
			phone: false,
			dark: false,
		},
		hands: browser::Hands::Bot,
	});
	Ok(Opened {
		browser: browser.map_err(|error: OpenError| broken(&error))?,
		_way: Box::new(wall),
	})
}

/// The browser of one bot, open or not.
pub(super) struct Web {
	nest: Nest,
	opener: Opener,
	/// Held while it opens and while it ends, so the next one waits for its folder. The thread of
	/// the bot never waits for it.
	opened: Mutex<Option<Opened>>,
	/// There is none from the moment it has to end.
	page: Mutex<Option<Arc<Page>>>,
	/// The hosts where it was let go since it was opened, and when.
	lets: Mutex<Vec<(String, SystemTime)>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
	mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Web {
	pub fn new(nest: Nest, opener: Opener) -> Self {
		Self {
			nest,
			opener,
			opened: Mutex::default(),
			page: Mutex::default(),
			lets: Mutex::default(),
		}
	}

	pub fn page(&self) -> Option<Arc<Page>> {
		lock(&self.page).clone()
	}

	fn open(&self) -> Result<Arc<Page>, String> {
		let mut opened = lock(&self.opened);
		let ended = |page: &Arc<Page>| page.sight().trouble == Some(browser::Trouble::Ended);
		if let Some(page) = self.page().filter(|page| !ended(page)) {
			return Ok(page);
		}
		drop(opened.take());
		let new = (self.opener)(&self.nest)?;
		let page = new.browser.page().clone();
		*opened = Some(new);
		*lock(&self.page) = Some(page.clone());
		Ok(page)
	}

	/// From now on it is not there for anyone. [`Self::end`] waits until it is gone.
	pub fn close(&self, voice: Option<&Voice>) {
		let page = lock(&self.page).take();
		lock(&self.lets).clear();
		if let (Some(page), Some(voice)) = (page, voice) {
			voice.closed_browser(page);
		}
	}

	pub fn end(&self) {
		let mut opened = lock(&self.opened);
		// Another may have been opened in the meantime.
		if self.page().is_none() {
			drop(opened.take());
		}
	}
}

/// The host that a bot asks leave for.
pub(super) fn site(text: &str) -> Result<String, String> {
	let text = text.trim();
	let host = match text.contains("://") {
		true => host_of(text),
		false => host_name(text.split('/').next().unwrap_or_default()),
	};
	host.filter(|host| host.contains('.'))
		.ok_or_else(|| format!("{} is not a site like example.com.", short(text, 80)))
}

/// Where a page comes from, read as browsers do.
fn host_of(address: &str) -> Option<String> {
	let (scheme, rest) = address.split_once("://")?;
	if !["http", "https"]
		.iter()
		.any(|web| scheme.eq_ignore_ascii_case(web))
	{
		return None;
	}
	let end = rest.find(['/', '\\', '?', '#']).unwrap_or(rest.len());
	let place = &rest[..end];
	let place = place.rsplit_once('@').map_or(place, |(_, place)| place);
	let name = match place.rsplit_once(':') {
		Some((name, port)) if port.bytes().all(|byte| byte.is_ascii_digit()) => name,
		Some(_) => return None,
		None => place,
	};
	host_name(name)
}

/// What is the end of many files and of some hosts too.
const FILES: [&str; 14] = [
	"cc", "in", "js", "md", "ml", "mov", "pl", "ps", "py", "rs", "sh", "so", "ts", "zip",
];

/// Whether the person wrote the name of that site, or of the one that it is under.
fn names(text: &str, host: &str) -> bool {
	let is_part = |letter: char| letter.is_alphanumeric() || "-_.".contains(letter);
	let mut before = "";
	let mut rest = text;
	while let Some(start) = rest.find(is_part) {
		let (gap, from) = rest.split_at(start);
		let end = from.find(|letter| !is_part(letter)).unwrap_or(from.len());
		let (word, after) = from.split_at(end);
		// What is before is only what joins it to the word of before.
		let told = gap.ends_with("://") || word.starts_with("www.");
		let is_mail = gap.ends_with('@');
		// `src/app.sh` is a file, and so is what comes after the host in an address.
		let inside = !told && gap == "/" && !before.is_empty();
		before = word;
		rest = after;
		let word = word.trim_matches(['.', '-', '_']);
		let word = word.strip_prefix("www.").unwrap_or(word);
		let Some((_, last)) = word.rsplit_once('.') else {
			continue;
		};
		let is_file = !told && FILES.contains(&last.to_ascii_lowercase().as_str());
		if is_mail || inside || is_file {
			continue;
		}
		let Some(given) = host_name(word) else {
			continue;
		};
		let (given, wanted) = (
			Power::Browse { host: given },
			Power::Browse { host: host.into() },
		);
		if given.covers(&wanted) {
			return true;
		}
	}
	false
}

/// Every tool but the one that gives the browser away.
pub(super) fn act(hands: &Hands, tool: &str, input: Value) -> Result<Reply, String> {
	let web = hands.web.as_deref().ok_or(NO_BROWSER)?;
	match tool {
		"web_open" => {
			let asked: WebOpen = read(input)?;
			let address = asked.address.trim();
			let address = match address.contains("://") {
				true => address.to_owned(),
				false => format!("https://{address}"),
			};
			let host = host_of(&address)
				.filter(|host| host.contains('.'))
				.ok_or("Write the address of a page of the web, such as https://example.com.")?;
			let power = Power::Browse { host: host.clone() };
			let why = less::because(hands, &power, asked.why.as_deref())?;
			may_go(hands, web, &host, true)?;
			less::say_why(hands, why);
			hands.step(&asked.step, || {
				let page = web.open()?;
				tell(hands, &page);
				let before = page.sight().address;
				page.reins()
					.go(&address)
					.map_err(|no| refused(hands, &page, no))?;
				begins(hands, &page, &before);
				told(hands, web, &page)
			})
		}
		"web_look" => {
			let asked: WebStep = read(input)?;
			let page = on_page(hands, web)?;
			hands.step(&asked.step, || {
				settles(hands, &page);
				let look = page.reins().look_well();
				let (look, shot) = look.map_err(|no| refused(hands, &page, no))?;
				let text = written(hands, web, &look)?;
				Ok(Reply::text(text).and_picture("image/png", &shot))
			})
		}
		"web_press" => {
			let asked: WebPress = read(input)?;
			does(hands, web, &asked.step, |reins| reins.press(asked.part))
		}
		"web_write" => {
			let asked: WebWrite = read(input)?;
			does(hands, web, &asked.step, |reins| {
				reins.write(asked.part, &asked.text, asked.enter)
			})
		}
		"web_choose" => {
			let asked: WebChoose = read(input)?;
			does(hands, web, &asked.step, |reins| {
				reins.choose(asked.part, &asked.option)
			})
		}
		"web_scroll" => {
			let asked: WebScroll = read(input)?;
			if !asked.screens.is_finite() {
				return Err("Say how many screens.".into());
			}
			let screens = asked.screens.clamp(-20., 20.);
			does(hands, web, &asked.step, |reins| reins.scroll(screens))
		}
		"web_back" => {
			let asked: WebStep = read(input)?;
			// From a page where it may not be, this is the way out.
			let page = web.page().ok_or(CLOSED)?;
			tell(hands, &page);
			hands.step(&asked.step, || {
				let before = page.sight().address;
				page.reins()
					.back()
					.map_err(|no| refused(hands, &page, no))?;
				begins(hands, &page, &before);
				told(hands, web, &page)
			})
		}
		"web_close" => {
			let Nothing {} = read(input)?;
			let page = web.page().ok_or("It is already closed.")?;
			if page.hands() == browser::Hands::Person {
				return Err(refused(hands, &page, Refusal::Taken));
			}
			web.close(Some(&hands.voice));
			web.end();
			Ok(Reply::text("It is closed."))
		}
		_ => Err("There is no such tool.".into()),
	}
}

/// Gives the browser to the person, and its turn ends.
pub(super) fn hand_over(hands: &Hands, _: &Nothing) -> Result<(), String> {
	hands.is_heard()?;
	hands.has_asked()?;
	let page = hands.web.as_ref().and_then(|web| web.page());
	tell(hands, &page.ok_or(CLOSED)?);
	hands.voice.tell(Heard::GivesBrowser);
	Ok(())
}

/// The person sees it where the bot is at.
fn tell(hands: &Hands, page: &Arc<Page>) {
	let browser = bots::Browser::new(page.clone());
	hands.voice.tell(Heard::Browser(browser));
}

fn does(
	hands: &Hands,
	web: &Web,
	step: &str,
	act: impl FnOnce(Reins) -> Result<(), Refusal>,
) -> Result<Reply, String> {
	let page = on_page(hands, web)?;
	hands.step(step, || {
		act(page.reins()).map_err(|no| refused(hands, &page, no))?;
		told(hands, web, &page)
	})
}

/// The page, if the bot may be where it is now.
pub(super) fn on_page(hands: &Hands, web: &Web) -> Result<Arc<Page>, String> {
	let page = web.page().ok_or(CLOSED)?;
	tell(hands, &page);
	if page.hands() == browser::Hands::Person {
		return Err(refused(hands, &page, Refusal::Taken));
	}
	may_be(hands, web, &page.sight().address)?;
	Ok(page)
}

/// How the page is after what was done in it.
fn told(hands: &Hands, web: &Web, page: &Arc<Page>) -> Result<Reply, String> {
	settles(hands, page);
	let look = page.reins().look();
	let look = look.map_err(|no| refused(hands, page, no))?;
	Ok(Reply::text(written(hands, web, &look)?))
}

fn written(hands: &Hands, web: &Web, look: &Look) -> Result<String, String> {
	may_be(hands, web, &look.address)?;
	// The page can't end by itself what is known to be of it.
	let plain = |text: &str| text.replace("</page", "< /page").replace("<page", "< page");
	let mut text = format!(
		"<page>\nAddress: {}\nTitle: {}\n\n{}\n</page>",
		plain(&short(&look.address, 2000)),
		plain(&look.title),
		plain(look.text.trim_end()),
	);
	if look.stopped {
		text.push_str(
			"\nThe page tried to send something and it was stopped, as only the person sends. If it has \
			 to be sent, use `web_hand_over`.",
		);
	}
	Ok(text)
}

/// A page that is nowhere has nothing to hide, such as a blank one or the one that says that there
/// is nothing at an address.
fn may_be(hands: &Hands, web: &Web, address: &str) -> Result<(), String> {
	let Some((scheme, _)) = address.split_once("://") else {
		return Ok(());
	};
	if scheme == "chrome-error" {
		return Ok(());
	}
	let host =
		host_of(address).ok_or("It went where there is no page of the web. Use `web_back`.")?;
	may_go(hands, web, &host, false).map_err(|why| {
		format!("The browser is now in {host}, and you do not see it. {why} Or use `web_back`.")
	})
}

/// Whether the bot may go to the pages of a host. It is asked to the person once while the browser is
/// open. `says_why` is whether it gave the reason that some need.
fn may_go(hands: &Hands, web: &Web, host: &str, says_why: bool) -> Result<(), String> {
	let power = Power::Browse { host: host.into() };
	let (wanted, talks) = (power.clone(), hands.why.is_talk() && hands.job.is_none());
	let now = SystemTime::now();
	let lets = lock(&web.lets).clone();
	let known = hands.voice.look(move |state, bot| {
		let inside = state.inside(bot);
		if state.is_denied(bot, &wanted) {
			return Err(());
		}
		let asker = state.asker_may(bot, &wanted, now);
		if asker.is_some_and(|asker| asker != Verdict::Yes) {
			return Ok(false);
		}
		let Power::Browse { host } = &wanted else {
			return Ok(false);
		};
		let left = inside.browser.as_ref().and_then(|it| it.left_in.as_deref());
		let left = left.and_then(host_of).is_some_and(|left| left == *host);
		let talk = state.data.bots.talks.get(&bot).filter(|_| talks);
		let said = talk.into_iter().flat_map(|talk| talk.said.iter().rev());
		// Once it was taken back, its name is not enough.
		let said = said.filter(|_| inside.taken_at(&wanted).is_none());
		let named = said.take(LAST_SAID).any(|said| match &said.what {
			What::Person { text, chosen } => !chosen && names(&own_words(text), host),
			What::Bot { .. } => false,
		});
		let given = lets.into_iter().any(|(host, since)| {
			Power::Browse { host }.covers(&wanted) && !state.was_taken(bot, &wanted, since)
		});
		Ok(left || named || given)
	});
	match known {
		None => return Err("Astreo is closing.".into()),
		Some(Err(())) => {
			return Err(format!("The person does not want you to go to {host}."));
		}
		Some(Ok(true)) => return Ok(()),
		Some(Ok(false)) => {}
	}
	if !says_why && less::only_for(hands, &power).is_some() {
		return Err(format!(
			"The person let you go to {host} for something only: use `web_open` with its address and say `why`."
		));
	}
	match hands.voice.may(power) {
		Verdict::Yes | Verdict::YesOnce => {
			lock(&web.lets).push((host.into(), now));
			Ok(())
		}
		Verdict::Ask => Err(format!(
			"The person wants to be asked before you go to {host}: use `ask` with `lets`."
		)),
		Verdict::No => Err(format!(
			"The person has not named {host} nor let you go there. If you need to, use `ask_leave`."
		)),
	}
}

/// Why something could not be done, for the bot.
pub(super) fn refused(hands: &Hands, page: &Page, why: Refusal) -> String {
	match why {
		Refusal::Taken => {
			hands.voice.tell(Heard::NeedsBrowser);
			"The person has the browser now. Say it in a few words and end your turn: when they give it \
			 back, you are told and you go on."
		}
		Refusal::Theirs => {
			"Only the person pays, sends, signs in and writes what is secret. Leave the rest ready, tell \
			 them what they have to do, and use `web_hand_over`."
		}
		Refusal::Waits => {
			"The page asks something that only the person answers. Tell them, and use `web_hand_over`."
		}
		Refusal::Gone => {
			"That is no longer in the page, or cannot be used. Look again with `web_look`."
		}
		Refusal::Covered => {
			"Something of the page is over it, such as a notice. Close that first: `web_look` shows it."
		}
		Refusal::NotAPage => "That is not the address of a page of the web.",
		Refusal::Broken if page.sight().trouble.is_some() => {
			"The page broke. Open it again with `web_open`."
		}
		Refusal::Broken => "The page did not answer. Try again, or open it again with `web_open`.",
	}
	.into()
}

/// Waits until the page begins to go somewhere.
fn begins(hands: &Hands, page: &Page, before: &str) {
	let until = Instant::now() + BEGINS;
	while Instant::now() < until && !hands.over.load(Ordering::Relaxed) {
		let sight = page.sight();
		if sight.loading || sight.address != before || sight.asks.is_some() {
			return;
		}
		thread::sleep(Duration::from_millis(10));
	}
}

/// Waits until the page has done what it was going to do.
fn settles(hands: &Hands, page: &Page) {
	let until = Instant::now() + LOADS;
	let mut since = Instant::now();
	while Instant::now() < until && !hands.over.load(Ordering::Relaxed) {
		let sight = page.sight();
		if sight.asks.is_some() || sight.trouble.is_some() {
			return;
		}
		if sight.loading {
			since = Instant::now();
		} else if since.elapsed() >= QUIET {
			return;
		}
		thread::sleep(Duration::from_millis(20));
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_host_is_read_as_the_browser_reads_it() {
		let host = |address| host_of(address);
		assert_eq!(
			host("https://Shop.Example/a?b=c"),
			Some("shop.example".into())
		);
		assert_eq!(
			host("HTTP://shop.example:8080"),
			Some("shop.example".into())
		);
		assert_eq!(
			host("https://shop.example@evil.example/"),
			Some("evil.example".into())
		);
		assert_eq!(
			host("https://evil.example\\@shop.example/"),
			Some("evil.example".into())
		);
		assert_eq!(
			host("https://evil.example?@shop.example/"),
			Some("evil.example".into())
		);
		for other in [
			"file:///etc/hosts",
			"https:///shop.example",
			"https://127.0.0.1/",
			"https://[::1]/",
			"shop.example",
			"https://shop.example:80a/",
			"https://señal.example/",
		] {
			assert_eq!(host(other), None, "{other}");
		}
	}

	#[test]
	fn a_site_to_ask_for_is_a_host() {
		assert_eq!(site(" Example.com "), Ok("example.com".into()));
		assert_eq!(site("https://example.com/a"), Ok("example.com".into()));
		assert_eq!(site("example.com/a"), Ok("example.com".into()));
		for other in ["com", "localhost", "127.0.0.1", "*.example.com", ""] {
			assert!(site(other).is_err(), "{other}");
		}
	}

	#[test]
	fn the_person_names_a_site_by_writing_it() {
		let yes = [
			(
				"Mira los vuelos en vuelasur.example, por favor.",
				"vuelasur.example",
			),
			("mira vuelasur.example.", "www.vuelasur.example"),
			(
				"https://www.vuelasur.example/madrid?a=b",
				"vuelasur.example",
			),
			(
				"https://www.vuelasur.example/madrid",
				"reservas.vuelasur.example",
			),
			("(vuelasur.example)", "vuelasur.example"),
			("Lee https://docs.rs/gpui", "docs.rs"),
			("VuelaSur.Example", "vuelasur.example"),
		];
		for (text, host) in yes {
			assert!(names(text, host), "{text}: {host}");
		}
		let no = [
			("Mira los vuelos", "vuelasur.example"),
			("mira vuelasur.example", "evil.example"),
			("mira reservas.vuelasur.example", "vuelasur.example"),
			("mira vuelasur.example", "evilvuelasur.example"),
			("escribe a ada@correo.example", "correo.example"),
			("arregla README.md y src/app.py", "readme.md"),
			("https://vuelasur.example/otra.example", "otra.example"),
			("abre com", "evil.com"),
		];
		for (text, host) in no {
			assert!(!names(text, host), "{text}: {host}");
		}
	}
}
