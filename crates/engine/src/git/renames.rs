use std::{
	cmp::Ordering,
	collections::HashMap,
	ffi::OsStr,
	hash::{DefaultHasher, Hash, Hasher},
	path::Path,
};

use super::files::{Content, Name};

/// With more files than this that could be another one, only those that are the same are looked for.
const MOST_PAIRS: usize = 40_000;
/// How much of two files has to be the same for one to be the other with another name.
const ALIKE: f32 = 0.5;

/// What tells if a file was another one, without its text.
pub(super) struct Print {
	whole: u64,
	size: u64,
	/// Each line, as a number, and how long it is. Sorted. A file that is not text has none.
	lines: Vec<(u64, u32)>,
}

fn hash(of: impl Hash) -> u64 {
	let mut hasher = DefaultHasher::new();
	of.hash(&mut hasher);
	hasher.finish()
}

impl Print {
	/// None for what is never another file: what is empty, and what was not read.
	pub(super) fn of(content: &Content) -> Option<Self> {
		match content {
			Content::Text(text) if !text.is_empty() => {
				let mut lines: Vec<_> = text
					.split_inclusive('\n')
					.map(|line| (hash(line), line.len() as u32))
					.collect();
				lines.sort_unstable();
				Some(Self {
					whole: hash(text.as_bytes()),
					size: text.len() as u64,
					lines,
				})
			}
			Content::Binary(bytes) => Some(Self {
				whole: hash(&bytes[..]),
				size: bytes.len() as u64,
				lines: Vec::new(),
			}),
			_ => None,
		}
	}

	fn likeness(&self, other: &Self) -> f32 {
		let (small, big) = (self.size.min(other.size), self.size.max(other.size));
		if (small as f32) < big as f32 * ALIKE {
			return 0.0;
		}
		let (mut a, mut b) = (self.lines.iter().peekable(), other.lines.iter().peekable());
		let mut same = 0;
		while let (Some(left), Some(right)) = (a.peek(), b.peek()) {
			match left.cmp(right) {
				Ordering::Less => _ = a.next(),
				Ordering::Greater => _ = b.next(),
				Ordering::Equal => {
					same += u64::from(left.1);
					a.next();
					b.next();
				}
			}
		}
		same as f32 / big as f32
	}
}

type Prints<'a> = Vec<(&'a Name, &'a Print)>;

/// Which of the files that are gone is each of the new ones.
pub(super) fn renames(gone: Prints, new: Prints) -> HashMap<Name, Name> {
	let mut pairs = HashMap::new();
	let mut by_content: HashMap<u64, Vec<&Name>> = HashMap::new();
	for (name, print) in &gone {
		by_content.entry(print.whole).or_default().push(name);
	}
	let mut new_left = Vec::new();
	for (name, print) in new {
		let same = by_content
			.get_mut(&print.whole)
			.filter(|same| !same.is_empty());
		if let Some(same) = same {
			let called_the_same = same.iter().position(|old| last(old) == last(name));
			let old = same.remove(called_the_same.unwrap_or(0));
			pairs.insert(name.clone(), old.clone());
		} else {
			new_left.push((name, print));
		}
	}
	let gone_left: Prints = gone
		.into_iter()
		.filter(|(name, print)| by_content[&print.whole].contains(name))
		.collect();
	if gone_left.len() * new_left.len() > MOST_PAIRS {
		return pairs;
	}
	let mut alike = Vec::new();
	for (old, old_print) in &gone_left {
		for (name, print) in &new_left {
			let likeness = old_print.likeness(print);
			if likeness >= ALIKE {
				alike.push((likeness, last(old) == last(name), *old, *name));
			}
		}
	}
	alike.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.cmp(&a.1)));
	let mut taken = Vec::new();
	for (_, _, old, name) in alike {
		if !pairs.contains_key(name) && !taken.contains(&old) {
			taken.push(old);
			pairs.insert(name.clone(), old.clone());
		}
	}
	pairs
}

fn last(name: &Name) -> Option<&OsStr> {
	Path::new(name).file_name()
}

#[cfg(test)]
mod tests {
	use super::*;

	fn pairs(gone: &[(&str, &str)], new: &[(&str, &str)]) -> Vec<(String, String)> {
		let prints = |files: &[(&str, &str)]| -> Vec<_> {
			files
				.iter()
				.filter_map(|(name, text)| {
					let print = Print::of(&Content::Text(text.to_string()))?;
					Some((Name::from(name), print))
				})
				.collect()
		};
		let (gone, new) = (prints(gone), prints(new));
		let mut pairs: Vec<_> = renames(
			gone.iter().map(|(name, print)| (name, print)).collect(),
			new.iter().map(|(name, print)| (name, print)).collect(),
		)
		.into_iter()
		.map(|(new, old)| (old.into_string().unwrap(), new.into_string().unwrap()))
		.collect();
		pairs.sort();
		pairs
	}

	#[test]
	fn a_moved_file_is_known_by_what_it_has() {
		let found = pairs(
			&[
				("a/one", "1\n2\n3\n"),
				("a/two", "1\n2\n3\n"),
				("old", "x\ny\nz\n"),
				("empty", ""),
			],
			&[
				("b/two", "1\n2\n3\n"),
				("new", "x\ny\nw\n"),
				("else", "q\n"),
				("void", ""),
			],
		);
		let expected = [("a/two", "b/two"), ("old", "new")];
		assert_eq!(found, expected.map(|(a, b)| (a.to_owned(), b.to_owned())));
	}
}
