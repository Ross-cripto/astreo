//! Paths as a command or a tool names them: where they really lead, and if a rule talks about them.

use std::path::{Component, Path, PathBuf};

use glob::{MatchOptions, Pattern};

use super::Place;

/// Upper and lower case are the same file on most Macs, so they are the same for a rule.
const MATCH: MatchOptions = MatchOptions {
	case_sensitive: false,
	require_literal_separator: true,
	require_literal_leading_dot: false,
};

/// Without `.` nor `..`, and without looking at the disk.
pub(crate) fn plain(path: &Path) -> PathBuf {
	let mut plain = PathBuf::new();
	for part in path.components() {
		match part {
			Component::CurDir => {}
			Component::ParentDir => {
				if !matches!(
					plain.components().next_back(),
					None | Some(Component::RootDir | Component::Prefix(_))
				) {
					plain.pop();
				}
			}
			other => plain.push(other),
		}
	}
	plain
}

pub(crate) fn join(folder: Option<&Path>, path: &str) -> Option<PathBuf> {
	let path = Path::new(path);
	if path.is_absolute() {
		Some(plain(path))
	} else {
		folder.map(|folder| plain(&folder.join(path)))
	}
}

/// The same as a program finds it: `..` after a link is the folder of what the link leads to. A shell
/// only goes the other way for `cd`.
pub(crate) fn through(folder: Option<&Path>, path: &str) -> Option<PathBuf> {
	let path = Path::new(path);
	let mut reached = if path.is_absolute() {
		PathBuf::new()
	} else {
		folder?.to_path_buf()
	};
	for part in path.components() {
		if part != Component::ParentDir {
			reached.push(part);
			continue;
		}
		if reached.is_symlink()
			&& let Ok(real) = reached.canonicalize()
		{
			reached = real;
		}
		reached.pop();
	}
	Some(plain(&reached))
}

/// Where it is once its links are followed. What does not exist yet hangs from what does.
pub(crate) fn real(path: &Path) -> PathBuf {
	let path = plain(path);
	for known in path.ancestors() {
		if let Ok(real) = known.canonicalize() {
			return match path.strip_prefix(known) {
				Ok(rest) if !rest.as_os_str().is_empty() => real.join(rest),
				_ => real,
			};
		}
	}
	path
}

/// Where the thing itself is, when it can be a link and the link is what matters.
pub(crate) fn real_folder(path: &Path) -> PathBuf {
	let path = plain(path);
	match (path.parent(), path.file_name()) {
		(Some(folder), Some(name)) => real(folder).join(name),
		_ => path,
	}
}

/// The name of a file from the task's copy, if it is in it.
pub(crate) fn from_copy(file: &str, place: &Place) -> Option<String> {
	let file = real(&through(Some(&place.folder), file)?);
	let inside = file.strip_prefix(real(&place.copy)).ok()?;
	let inside = inside.to_string_lossy();
	(!inside.is_empty()).then(|| inside.into_owned())
}

/// A path that a rule names: from the project's folder, from `~/`, from `/`, or `**/` for anywhere.
pub(crate) struct Rule {
	pattern: Pattern,
	/// What comes before its first wildcard, when that says where it is.
	base: Option<PathBuf>,
}

impl Rule {
	pub fn new(text: &str, copy: &Path, home: &Path) -> Option<Self> {
		let escaped = |path: &Path| Pattern::escape(&path.to_string_lossy());
		let (folder, rest) = if let Some(rest) = text.strip_prefix("~/") {
			(Some(home), rest)
		} else if text.starts_with('/') || text.starts_with("**/") {
			(None, text.trim_start_matches('/'))
		} else {
			(Some(copy), text.strip_prefix("./").unwrap_or(text))
		};
		let root = folder.map_or_else(String::new, escaped);
		let rest = rest.trim_end_matches('/');
		let pattern = Pattern::new(&format!("{root}/{rest}")).ok()?;
		let fixed: PathBuf = rest
			.split('/')
			.take_while(|part| !part.contains(['*', '?', '[']))
			.collect();
		let base = match folder {
			Some(folder) => Some(folder.join(fixed)),
			None if fixed.as_os_str().is_empty() => None,
			None => Some(Path::new("/").join(fixed)),
		};
		Some(Self { pattern, base })
	}

	/// `tree` is for what acts on all that hangs from the path, such as `rm -r`.
	pub fn names(&self, path: &Path, tree: bool) -> bool {
		if self.pattern.matches_path_with(path, MATCH) {
			return true;
		}
		// `data/**` is also the folder itself.
		if self.pattern.matches_path_with(&path.join("x"), MATCH)
			&& self.base.as_deref() == Some(path)
		{
			return true;
		}
		tree && self
			.base
			.as_ref()
			.is_some_and(|base| lower(base).starts_with(lower(path)))
	}
}

fn lower(path: &Path) -> PathBuf {
	path.to_string_lossy().to_lowercase().into()
}

/// The files that a path with wildcards stands for now. Nothing when there are none or too many.
pub(crate) fn expand(path: &Path) -> Vec<PathBuf> {
	const MOST: usize = 200;
	let text = path.to_string_lossy();
	// It could walk a whole disk.
	if text.contains("**") {
		return Vec::new();
	}
	let Ok(found) = glob::glob_with(&text, MATCH) else {
		return Vec::new();
	};
	// A shell leaves out what starts with a dot unless the pattern says it, and `glob` can only leave
	// out all of it or nothing.
	let base = before_wildcards(path);
	let hidden = |path: &Path| {
		path.strip_prefix(&base).is_ok_and(|rest| {
			rest.components()
				.any(|part| part.as_os_str().to_string_lossy().starts_with('.'))
		})
	};
	let with_hidden = hidden(path);
	let found: Vec<PathBuf> = found
		.filter_map(Result::ok)
		.filter(|found| with_hidden || !hidden(found))
		.take(MOST + 1)
		.collect();
	if found.len() > MOST {
		Vec::new()
	} else {
		found
	}
}

/// The part of a path before its first wildcard.
pub(crate) fn before_wildcards(path: &Path) -> PathBuf {
	path.components()
		.take_while(|part| !part.as_os_str().to_string_lossy().contains(['*', '?', '[']))
		.collect()
}
