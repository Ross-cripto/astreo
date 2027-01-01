//! Finds things by a few letters of their name.
//!
//! What can be found is on shelves, read once. Each question goes through them in a thread of its
//! own, and a newer one makes the older ones stop.

use std::{
	collections::HashMap,
	hash::{DefaultHasher, Hash, Hasher},
	ops::Range,
	sync::{
		Arc,
		atomic::{AtomicUsize, Ordering},
	},
	time::SystemTime,
};

use astreo_engine::reach::Lately;
use nucleo_matcher::{
	Config, Matcher, Utf32Str, Utf32String, chars,
	pattern::{Atom, AtomKind, CaseMatching, Normalization},
};

/// Things of a kind, with what each is called.
pub struct Shelf<T> {
	entries: Vec<Entry<T>>,
}

struct Entry<T> {
	thing: T,
	name: Utf32String,
	/// Where it is or what else it is called. Letters found here are worth less.
	more: Utf32String,
	key: u64,
	rank: u32,
}

/// What a shelf keeps of a thing.
pub struct Label<'a> {
	/// What shows.
	pub name: &'a str,
	/// The folder of a file, the other words for a setting.
	pub more: &'a str,
	/// How its uses are remembered.
	pub key: &'a str,
	/// Between two that match as well, the one with less goes first.
	pub rank: u32,
}

impl<T> Default for Shelf<T> {
	fn default() -> Self {
		Self {
			entries: Vec::new(),
		}
	}
}

impl<T> Shelf<T> {
	pub fn add(&mut self, label: Label, thing: T) {
		self.entries.push(Entry {
			thing,
			name: letters(label.name),
			more: letters(label.more),
			key: hash(label.key),
			rank: label.rank,
		});
	}

	/// What was used last first, and then the rest as it was put.
	pub fn lately(&self, recent: &Recent, now: SystemTime, most: usize) -> Vec<T>
	where
		T: Clone,
	{
		let mut used: Vec<_> = self
			.entries
			.iter()
			.map(|entry| (recent.of(entry.key, now), entry))
			.filter(|(value, _)| *value > 0.)
			.collect();
		used.sort_by(|(a, _), (b, _)| b.total_cmp(a));
		let unused = self
			.entries
			.iter()
			.filter(|entry| recent.of(entry.key, now) == 0.);
		let all = used.into_iter().map(|(_, entry)| entry).chain(unused);
		all.take(most).map(|entry| entry.thing.clone()).collect()
	}
}

/// When each thing was last used, by the hash of its key.
#[derive(Default)]
pub struct Recent(HashMap<u64, SystemTime>);

impl Recent {
	pub fn new(lately: &Lately) -> Self {
		Self(lately.iter().map(|(key, at)| (hash(key), *at)).collect())
	}

	/// Puts first the last ones used, and leaves the rest as they were.
	pub fn sort<T>(&self, things: &mut [T], key: impl Fn(&T) -> String) {
		things.sort_by_cached_key(|thing| std::cmp::Reverse(self.0.get(&hash(&key(thing)))));
	}

	/// From 0, never or long ago, to 1, now.
	fn of(&self, key: u64, now: SystemTime) -> f32 {
		const DAY: f32 = 24. * 60. * 60.;
		self.0.get(&key).map_or(0., |at| {
			let days = now.duration_since(*at).unwrap_or_default().as_secs_f32() / DAY;
			1. / (1. + days)
		})
	}
}

/// Where to look, and for what.
pub struct Question<T> {
	pub shelves: Vec<Place<T>>,
	/// What the person wrote. With nothing, only what they used lately is found.
	pub text: String,
	pub recent: Arc<Recent>,
	pub now: SystemTime,
	/// How many of each group are wanted.
	pub most: usize,
}

/// A shelf, and how its things are told.
#[derive(Clone)]
pub struct Place<T> {
	pub shelf: Arc<Shelf<T>>,
	/// In which list of the answer they go.
	pub group: usize,
	/// How much they go before those of other shelves, from 0 to 1.
	pub pull: f32,
}

#[derive(Debug, Default)]
pub struct Group<T> {
	pub hits: Vec<Hit<T>>,
	/// How many there are, with those that are not in `hits`.
	pub total: usize,
}

#[derive(Debug)]
pub struct Hit<T> {
	pub thing: T,
	/// What matched of its name, in bytes.
	pub marks: Vec<Range<usize>>,
	/// How well it matches, 1 being the same letters at the start.
	pub value: f32,
}

/// Answers the newest question and forgets the others.
#[derive(Clone, Default)]
pub struct Finder {
	asked: Arc<AtomicUsize>,
}

/// What matches worse than this is not what the person is looking for.
const LEAST: f32 = 0.5;
/// What a use of this moment is worth, next to a perfect match.
const RECENT: f32 = 0.3;
/// How often it looks whether there is a newer question.
const STRETCH: usize = 1024;

impl Finder {
	/// The turn of a question made now, which ends when another is made.
	pub fn turn(&self) -> Turn {
		Turn {
			asked: self.asked.clone(),
			number: self.asked.fetch_add(1, Ordering::Relaxed) + 1,
		}
	}
}

pub struct Turn {
	asked: Arc<AtomicUsize>,
	number: usize,
}

impl Turn {
	fn is_over(&self) -> bool {
		self.asked.load(Ordering::Relaxed) != self.number
	}

	/// The best of each group, or nothing if somebody asked again meanwhile.
	pub fn find<T: Clone>(&self, question: &Question<T>) -> Option<Vec<Group<T>>> {
		let words = Words::new(&question.text);
		let mut matcher = Matcher::new(config());
		let groups = question.shelves.iter().map(|place| place.group + 1).max();
		let mut found: Vec<Vec<Candidate<T>>> = Vec::new();
		found.resize_with(groups.unwrap_or(0), Vec::new);
		for place in &question.shelves {
			self.look(question, place, false, &words, &mut matcher, &mut found)?;
		}
		// When the letters are in some name, those that only have them in their folder are noise.
		let has_names: Vec<bool> = found.iter().map(|all| !all.is_empty()).collect();
		for place in &question.shelves {
			if !has_names[place.group] && !words.0.is_empty() {
				self.look(question, place, true, &words, &mut matcher, &mut found)?;
			}
		}
		let groups = found.into_iter().map(|mut all| {
			let total = all.len();
			let best = question.most.min(total);
			if best < total {
				all.select_nth_unstable_by(best, Candidate::order);
				all.truncate(best);
			}
			all.sort_by(Candidate::order);
			Group {
				hits: all
					.iter()
					.map(|it| Hit {
						thing: it.entry.thing.clone(),
						marks: words.marks(&it.entry.name, &mut matcher),
						value: it.score,
					})
					.collect(),
				total,
			}
		});
		let groups = groups.collect();
		(!self.is_over()).then_some(groups)
	}

	/// Goes through a shelf, for what has the words in its name or for what has them `elsewhere`.
	fn look<'a, T>(
		&self,
		question: &Question<T>,
		place: &'a Place<T>,
		elsewhere: bool,
		words: &Words,
		matcher: &mut Matcher,
		found: &mut [Vec<Candidate<'a, T>>],
	) -> Option<()> {
		for (index, entry) in place.shelf.entries.iter().enumerate() {
			if index % STRETCH == 0 && self.is_over() {
				return None;
			}
			let Some(score) = words.score(entry, elsewhere, matcher) else {
				continue;
			};
			let recent = question.recent.of(entry.key, question.now);
			if words.0.is_empty() && recent == 0. {
				continue;
			}
			found[place.group].push(Candidate {
				entry,
				score,
				value: score + place.pull + RECENT * recent,
			});
		}
		Some(())
	}
}

struct Candidate<'a, T> {
	entry: &'a Entry<T>,
	score: f32,
	value: f32,
}

impl<T> Candidate<'_, T> {
	/// The best first. The address settles the rest as they were put on the shelf.
	fn order(a: &Self, b: &Self) -> std::cmp::Ordering {
		b.value
			.total_cmp(&a.value)
			.then_with(|| a.entry.rank.cmp(&b.entry.rank))
			.then_with(|| std::ptr::from_ref(a.entry).cmp(&std::ptr::from_ref(b.entry)))
	}
}

/// What the person wrote, word by word: all have to be there, in any order.
struct Words(Vec<Word>);

struct Word {
	/// Its letters can be apart in a name.
	name: Scale,
	/// In a folder they are together, because in a long path any few letters are somewhere. One
	/// letter alone is in all of them, so it is not looked for.
	more: Option<Scale>,
}

/// A match, next to what the same letters would get.
struct Scale {
	atom: Atom,
	perfect: f32,
}

impl Scale {
	fn new(word: &str, kind: AtomKind, matcher: &mut Matcher) -> Self {
		let atom = Atom::new(
			word,
			CaseMatching::Ignore,
			Normalization::Smart,
			kind,
			false,
		);
		let perfect = atom.score(Utf32String::from(word).slice(..), matcher);
		Self {
			atom,
			perfect: f32::from(perfect.unwrap_or(1)),
		}
	}

	fn of(&self, text: Utf32Str, matcher: &mut Matcher) -> Option<f32> {
		let score = f32::from(self.atom.score(text, matcher)?) / self.perfect;
		(score >= LEAST).then_some(score)
	}
}

impl Words {
	fn new(text: &str) -> Self {
		let mut matcher = Matcher::new(config());
		// An accent in what is written also finds the name without it, and the other way round.
		let text: String = base_letters(text)
			.map(|(_, letter)| chars::normalize(letter))
			.collect();
		let words = text.split_whitespace().map(|word| {
			let in_more = if word.contains('/') {
				AtomKind::Fuzzy
			} else {
				AtomKind::Substring
			};
			Word {
				name: Scale::new(word, AtomKind::Fuzzy, &mut matcher),
				more: (word.chars().count() > 1).then(|| Scale::new(word, in_more, &mut matcher)),
			}
		});
		Self(words.collect())
	}

	/// How well it matches. Some word has to be in its name, or none if they are `elsewhere`.
	fn score<T>(&self, entry: &Entry<T>, elsewhere: bool, matcher: &mut Matcher) -> Option<f32> {
		const IN_MORE: f32 = 0.6;
		if self.0.is_empty() {
			return Some(0.);
		}
		let name = entry.name.slice(..);
		let (mut sum, mut missing) = (0., 0);
		for word in &self.0 {
			match word.name.of(name, matcher) {
				Some(score) => sum += score,
				None => missing += 1,
			}
		}
		if missing == self.0.len() && !elsewhere {
			return None;
		}
		if missing > 0 {
			for word in &self.0 {
				if word.name.of(name, matcher).is_none() {
					sum += word.more.as_ref()?.of(entry.more.slice(..), matcher)? * IN_MORE;
				}
			}
		}
		// A letter further from the start is not worth more than having been used yesterday.
		Some((sum / self.0.len() as f32 * 20.).round() / 20.)
	}

	fn marks(&self, name: &Utf32String, matcher: &mut Matcher) -> Vec<Range<usize>> {
		let mut places = Vec::new();
		for Word {
			name: Scale { atom, perfect },
			..
		} in &self.0
		{
			let before = places.len();
			let score = atom.indices(name.slice(..), matcher, &mut places);
			if score.is_none_or(|score| f32::from(score) / perfect < LEAST) {
				places.truncate(before);
			}
		}
		places.sort_unstable();
		places.dedup();
		let mut marks: Vec<Range<usize>> = Vec::new();
		for place in places {
			let place = place as usize;
			match marks.last_mut() {
				Some(last) if last.end == place => last.end += 1,
				_ => marks.push(place..place + 1),
			}
		}
		marks
	}
}

/// From the letters that matched to their bytes in the name they are of.
pub fn bytes_of(name: &str, marks: &[Range<usize>]) -> Vec<Range<usize>> {
	let starts: Vec<usize> = base_letters(name).map(|(at, _)| at).collect();
	let at = |letter: usize| starts.get(letter).copied().unwrap_or(name.len());
	marks
		.iter()
		.map(|mark| at(mark.start)..at(mark.end))
		.collect()
}

fn config() -> Config {
	let mut config = Config::DEFAULT.match_paths();
	config.prefer_prefix = true;
	config
}

fn letters(text: &str) -> Utf32String {
	if text.is_ascii() {
		Utf32String::Ascii(text.into())
	} else {
		Utf32String::Unicode(base_letters(text).map(|(_, letter)| letter).collect())
	}
}

/// The letters without the accents that come apart from them, as macOS writes file names.
fn base_letters(text: &str) -> impl Iterator<Item = (usize, char)> {
	text.char_indices()
		.filter(|(_, letter)| !('\u{300}'..='\u{36f}').contains(letter))
}

fn hash(key: &str) -> u64 {
	let mut hasher = DefaultHasher::new();
	key.hash(&mut hasher);
	hasher.finish()
}

#[cfg(test)]
mod tests {
	use std::time::{Duration, Instant};

	use super::*;

	fn shelf<'a>(names: impl IntoIterator<Item = &'a str>) -> Shelf<String> {
		let mut shelf = Shelf::default();
		for path in names {
			let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
			let label = Label {
				name,
				more: if folder.is_empty() { "" } else { path },
				key: path,
				rank: name.len() as u32,
			};
			shelf.add(label, path.to_owned());
		}
		shelf
	}

	fn question(shelf: Shelf<String>, text: &str) -> Question<String> {
		let place = Place {
			shelf: Arc::new(shelf),
			group: 0,
			pull: 0.,
		};
		Question {
			shelves: vec![place],
			text: text.into(),
			recent: Arc::default(),
			now: SystemTime::now(),
			most: 100,
		}
	}

	fn found(question: &Question<String>) -> Vec<String> {
		let groups = Finder::default().turn().find(question).unwrap();
		groups[0].hits.iter().map(|hit| hit.thing.clone()).collect()
	}

	#[test]
	fn the_closest_name_goes_first() {
		let names = [
			"src/app/recipe_photo.rs",
			"src/photo/mod.rs",
			"src/Photo.tsx",
			"docs/telephone.md",
			"src/main.rs",
		];
		let all = found(&question(shelf(names), "photo"));
		assert_eq!(all, ["src/Photo.tsx", "src/app/recipe_photo.rs"]);
		// With no name like it, its folder counts.
		let all = found(&question(
			shelf(["src/photo/mod.rs", "src/main.rs"]),
			"photo",
		));
		assert_eq!(all, ["src/photo/mod.rs"]);
		// A few letters are somewhere in any long path, so there they have to be together.
		let path = ["src/app/recipes/list/main.rs"];
		assert!(found(&question(shelf(path), "photo")).is_empty());
		assert!(found(&question(shelf(path), "rcps")).is_empty());
		assert_eq!(found(&question(shelf(path), "app/list")), path);
		assert!(found(&question(shelf(["src/one.rs"]), "s")).is_empty());
		// Each word can be in a place of its own.
		let all = found(&question(shelf(names), "photo mod"));
		assert_eq!(all, ["src/photo/mod.rs"]);
	}

	#[test]
	fn what_was_used_lately_goes_before_what_matches_as_well() {
		let names = ["a/list.rs", "b/list.rs", "c/listing_of_all.rs"];
		let mut asked = question(shelf(names), "list");
		assert_eq!(found(&asked)[0], "a/list.rs");
		let yesterday = asked.now - Duration::from_secs(24 * 60 * 60);
		let lately = Lately::from_iter([("b/list.rs".to_owned(), yesterday)]);
		asked.recent = Arc::new(Recent::new(&lately));
		assert_eq!(
			found(&asked),
			["b/list.rs", "a/list.rs", "c/listing_of_all.rs"]
		);
		// With nothing written there is only what was used.
		asked.text = "  ".into();
		assert_eq!(found(&asked), ["b/list.rs"]);
	}

	#[test]
	fn accents_do_not_matter_and_marks_fall_on_whole_letters() {
		// The second is written as macOS does, with the accent apart.
		let names = ["Día de la canción", "Cancio\u{301}n", "Nada"];
		for text in ["cancion", "canción", "cancio\u{301}n", "CANCIÓN"] {
			let asked = question(shelf(names), text);
			let groups = Finder::default().turn().find(&asked).unwrap();
			assert_eq!(groups[0].total, 2, "{text}");
			for hit in &groups[0].hits {
				let marks = bytes_of(&hit.thing, &hit.marks);
				let marked: String = marks.iter().map(|mark| &hit.thing[mark.clone()]).collect();
				assert_eq!(marked.to_lowercase().chars().next(), Some('c'));
				assert!(hit.thing.ends_with(&marked), "{text}: {marked}");
			}
		}
	}

	#[test]
	fn a_newer_question_ends_the_others() {
		let finder = Finder::default();
		let asked = question(shelf(["list.rs"]), "list");
		let (older, newer) = (finder.turn(), finder.turn());
		assert!(older.find(&asked).is_none());
		assert!(newer.find(&asked).is_some());
	}

	/// Run it with `--release --nocapture --ignored`.
	#[test]
	#[ignore = "it measures"]
	fn measure() {
		let parts = [
			"src", "recipe", "Photo", "button", "list", "server", "models", "print",
		];
		let name = |index: usize| {
			let of = |by: usize| parts[index / by % parts.len()];
			format!(
				"{}/{}/{}/{}{}{index}.tsx",
				of(512),
				of(64),
				of(8),
				of(1),
				of(40)
			)
		};
		let files: Vec<String> = (0..50_000).map(name).collect();
		let tasks: Vec<String> = (0..2_000)
			.map(|index| {
				format!(
					"{} the {} of {index}",
					parts[index % 8],
					parts[index / 8 % 8]
				)
			})
			.collect();
		let mut asked = question(shelf(files.iter().map(|it| &**it)), "");
		asked.shelves.push(Place {
			shelf: Arc::new(shelf(tasks.iter().map(|it| &**it))),
			group: 1,
			pull: 0.,
		});
		for text in [
			"r",
			"re",
			"rec",
			"reci",
			"recipe",
			"recipe ph",
			"rcphbt",
			"zzzz",
		] {
			asked.text = text.into();
			let mut times: Vec<_> = (0..20)
				.map(|_| {
					let start = Instant::now();
					let groups = Finder::default().turn().find(&asked).unwrap();
					(start.elapsed(), groups[0].total + groups[1].total)
				})
				.collect();
			times.sort();
			println!("{text:>10}: {:.1?}, {} found", times[10].0, times[10].1);
		}
	}
}
