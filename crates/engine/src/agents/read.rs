//! Reads the agent folders of the tools the person has. Nothing is written and nothing in them is
//! run. A file that can't be read is counted and passed over, and a link that leads out of its
//! folder is not followed.

use std::{
	fs,
	io::Read,
	os::unix::fs::OpenOptionsExt,
	path::{Path, PathBuf},
	sync::Arc,
};

use super::{Face, Found, Machine, parse};
use crate::{Agent, BotShape, Look, ProjectId};

/// What bounds a reading, so no folder can fill the memory or keep the app busy.
const MOST_BYTES: u64 = 256 * 1024;
const MOST_AGENTS: usize = 500;
const MOST_ENTRIES: usize = 4000;
const DEEPEST: usize = 4;

/// A folder that may hold agents.
pub(super) struct Place {
	pub tool: Agent,
	pub folder: PathBuf,
	/// A folder of a project must stay inside the project, which may hold links of other people.
	pub within: Option<PathBuf>,
	pub shown: String,
	pub project: Option<(ProjectId, String, Look)>,
}

#[derive(Default)]
pub(super) struct Reading {
	pub found: Vec<Arc<Found>>,
	pub skipped: usize,
}

pub(super) fn read(places: &[Place]) -> Reading {
	let mut out = Reading::default();
	for place in places {
		let Ok(root) = fs::canonicalize(&place.folder) else {
			continue;
		};
		if let Some(within) = &place.within
			&& !fs::canonicalize(within).is_ok_and(|within| root.starts_with(within))
		{
			continue;
		}
		let mut entries = MOST_ENTRIES;
		walk(
			place,
			&root,
			&root,
			Path::new(""),
			0,
			&mut entries,
			&mut out,
		);
	}
	out
}

/// How many files there are that may be of agents. None is read.
pub(super) fn count(tool: Agent, folder: &Path) -> usize {
	let mut entries = MOST_ENTRIES;
	count_in(tool, folder, 0, &mut entries).min(MOST_AGENTS)
}

fn count_in(tool: Agent, folder: &Path, depth: usize, entries: &mut usize) -> usize {
	let Ok(listed) = fs::read_dir(folder) else {
		return 0;
	};
	let listed: Vec<_> = listed.take(*entries).filter_map(Result::ok).collect();
	*entries -= listed.len();
	let mut count = 0;
	for entry in listed {
		if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
			if tool == Agent::Claude && depth < DEEPEST {
				count += count_in(tool, &entry.path(), depth + 1, entries);
			}
		} else if entry
			.path()
			.extension()
			.is_some_and(|it| it == extension(tool))
		{
			count += 1;
		}
	}
	count
}

fn extension(tool: Agent) -> &'static str {
	if tool == Agent::Codex { "toml" } else { "md" }
}

fn walk(
	place: &Place,
	root: &Path,
	folder: &Path,
	relative: &Path,
	depth: usize,
	entries: &mut usize,
	out: &mut Reading,
) {
	let Ok(listed) = fs::read_dir(folder) else {
		return;
	};
	let mut listed: Vec<_> = listed
		.take(*entries)
		.filter_map(Result::ok)
		.map(|entry| entry.file_name())
		.collect();
	*entries -= listed.len();
	listed.sort();
	let extension = extension(place.tool);
	for name in listed {
		if out.found.len() >= MOST_AGENTS {
			return;
		}
		let relative = relative.join(&name);
		let Ok(path) = fs::canonicalize(folder.join(&name)) else {
			continue;
		};
		if !path.starts_with(root) {
			continue;
		}
		let Ok(about) = fs::symlink_metadata(&path) else {
			continue;
		};
		if about.is_dir() {
			// Only Claude Code looks inside folders.
			if place.tool == Agent::Claude && depth < DEEPEST {
				walk(place, root, &path, &relative, depth + 1, entries, out);
			}
			continue;
		}
		if !about.is_file() || relative.extension().is_none_or(|e| e != extension) {
			continue;
		}
		match agent(place, &path, &relative) {
			Ok(Some(found)) => out.found.push(Arc::new(found)),
			Ok(None) => {}
			Err(parse::Broken) => out.skipped += 1,
		}
	}
}

fn agent(place: &Place, path: &Path, relative: &Path) -> Result<Option<Found>, parse::Broken> {
	// Not to follow a link put there since it was looked at, nor to wait on a pipe.
	let file = fs::OpenOptions::new()
		.read(true)
		.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
		.open(path)
		.map_err(|_| parse::Broken)?;
	let about = file.metadata().map_err(|_| parse::Broken)?;
	if !about.is_file() {
		return Err(parse::Broken);
	}
	let mut text = String::new();
	file.take(MOST_BYTES + 1)
		.read_to_string(&mut text)
		.map_err(|_| parse::Broken)?;
	if text.len() as u64 > MOST_BYTES {
		return Err(parse::Broken);
	}
	let stem = relative
		.file_stem()
		.map(|stem| stem.to_string_lossy().into_owned())
		.unwrap_or_default();
	let read = match place.tool {
		Agent::Codex => parse::toml_agent(&text)?,
		Agent::Claude => match parse::markdown(&text)? {
			// Without a name it is a document that lives beside the agents.
			Some(file) if !file.name.is_empty() => {
				if file.summary.is_empty() {
					return Err(parse::Broken);
				}
				file
			}
			_ => return Ok(None),
		},
		Agent::Cursor => match parse::markdown(&text)? {
			Some(mut file) => {
				if file.name.is_empty() {
					file.name = stem.clone();
				}
				file
			}
			None => return Ok(None),
		},
	};
	let relative = relative.to_string_lossy();
	Ok(Some(Found {
		path: place.folder.join(&*relative),
		shown: format!("{}/{relative}", place.shown),
		folder: place.shown.clone(),
		tool: place.tool,
		project: place.project.clone(),
		machine: Machine::HERE,
		face: face(&read.name),
		name: read.name,
		summary: read.summary,
		manual: read.manual,
		modified: about.modified().ok(),
		in_use: false,
		original: text.into(),
	}))
}

/// The same name always gets the same bot.
pub(super) fn face(name: &str) -> Face {
	const SHAPES: [BotShape; 8] = [
		BotShape::Ball,
		BotShape::Hexagon,
		BotShape::Drop,
		BotShape::Cloud,
		BotShape::Capsule,
		BotShape::Peak,
		BotShape::Box,
		BotShape::Egg,
	];
	const COLORS: [u32; 7] = [
		0xe8824a, 0x45b07f, 0x5b86e0, 0xbb5fd6, 0xd9607a, 0x38a3ea, 0xe3ab2f,
	];
	let hash = name.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
		(hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
	}) as usize;
	Face {
		shape: SHAPES[hash % SHAPES.len()],
		color: COLORS[(hash / SHAPES.len()) % COLORS.len()],
	}
}

#[cfg(test)]
mod tests {
	use std::os::unix::fs::symlink;

	use super::*;
	use crate::project::testing::Folder;

	fn place(tool: Agent, folder: &Path, within: Option<&Path>) -> Place {
		Place {
			tool,
			folder: folder.into(),
			within: within.map(Into::into),
			shown: "~/agents".into(),
			project: None,
		}
	}

	const GOOD: &str = "---\nname: good\ndescription: d\n---\nbody";

	#[test]
	fn a_broken_file_is_counted_and_the_rest_are_read() {
		let folder = Folder::new();
		folder.write("a/broken.md", "---\nname: x\n");
		folder.write("a/big.md", &"x".repeat(MOST_BYTES as usize + 1));
		folder.write("a/notes.md", "# not an agent");
		folder.write("a/review/good.md", GOOD);
		folder.write("a/other.txt", GOOD);
		let read = read(&[place(Agent::Claude, &folder.path().join("a"), None)]);
		assert_eq!(read.skipped, 2);
		assert_eq!(read.found.len(), 1);
		assert_eq!(read.found[0].shown, "~/agents/review/good.md");
	}

	#[test]
	fn links_that_lead_out_are_not_followed() {
		let folder = Folder::new();
		folder.write("out/secret.md", GOOD);
		folder.write("project/.claude/agents/inside.md", GOOD);
		let agents = folder.path().join("project/.claude/agents");
		symlink(folder.path().join("out/secret.md"), agents.join("file.md")).unwrap();
		symlink(folder.path().join("out"), agents.join("folder")).unwrap();
		let project = folder.path().join("project");
		let found = read(&[place(Agent::Claude, &agents, Some(&project))]).found;
		assert_eq!(found.len(), 1);

		// A project whose whole folder of agents is a link to somewhere else.
		folder.write("other/.claude/x", "");
		let linked = folder.path().join("other/.claude/agents");
		symlink(folder.path().join("out"), &linked).unwrap();
		let project = folder.path().join("other");
		assert!(
			read(&[place(Agent::Claude, &linked, Some(&project))])
				.found
				.is_empty()
		);
		// The person's own folder may be a link: it is theirs.
		assert_eq!(read(&[place(Agent::Claude, &linked, None)]).found.len(), 1);
	}
}
