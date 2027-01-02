//! Small pictures of what a task made or looked at: of pictures, and of the first page of a PDF, which
//! the system draws. The files are of an agent: nothing is read out of its copy, and what is shown is
//! a picture that Astreo made and keeps, so that it stays as it was.

use std::{
	fs,
	io::{Cursor, Read},
	os::unix::fs::{MetadataExt, OpenOptionsExt},
	path::{Path, PathBuf},
	process::Command,
	time::Duration,
};

use sha2::{Digest, Sha256};

use crate::{Preview, agent::run, project::cli::git};

/// In the folder of Astreo.
pub(crate) const FOLDER: &str = "previews";

const PICTURES: [&str; 8] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff"];
const BIGGEST: u64 = 20 * 1024 * 1024;
/// The longest side of what is kept: twice the widest it is shown.
const SIDE: u32 = 600;
const DRAWING: Duration = Duration::from_secs(10);

pub(crate) fn is_result(path: &str) -> bool {
	ending(path).is_some_and(|end| end == "pdf" || PICTURES.contains(&end.as_str()))
}

fn ending(path: &str) -> Option<String> {
	let end = Path::new(path).extension()?.to_str()?;
	Some(end.to_ascii_lowercase())
}

/// Where a file is read from and where its preview goes.
pub(crate) struct Making {
	/// The project in the copy of the task.
	pub folder: PathBuf,
	/// The commit the copy started from.
	pub base: String,
	/// Of the previews of the task.
	pub into: PathBuf,
	/// A PDF is not drawn for a project of others.
	pub draws_pdf: bool,
}

impl Making {
	/// Nothing when it is not a file that the work made or changed, inside the copy. Empty when it
	/// is, and nothing in this computer can draw it.
	pub fn of(&self, path: &str) -> Option<Vec<Preview>> {
		if !is_result(path) || !self.is_of_the_work(path) {
			return None;
		}
		let bytes = read_inside(&self.folder, path)?;
		let drawn = self.draw(ending(path)?.as_str(), &bytes);
		Some(drawn.into_iter().map(Preview::Image).collect())
	}

	/// New, or not as it was when the task began. A picture the project already had is not a result.
	fn is_of_the_work(&self, path: &str) -> bool {
		let said = |args: &[&str]| {
			let mut all = vec!["--literal-pathspecs"];
			all.extend(args);
			all.extend(["--", path]);
			git(&self.folder, &all).ok()
		};
		let tracked = said(&["ls-files", "-z"]);
		let changed = said(&[
			"diff",
			"--name-only",
			"--no-ext-diff",
			"--no-textconv",
			&self.base,
		]);
		match (tracked, changed) {
			(Some(tracked), Some(changed)) => tracked.is_empty() || !changed.is_empty(),
			_ => false,
		}
	}

	fn draw(&self, ending: &str, bytes: &[u8]) -> Option<PathBuf> {
		let name: String = Sha256::digest(bytes)[..12]
			.iter()
			.map(|byte| format!("{byte:02x}"))
			.collect();
		let kept = self.into.join(format!("{name}.png"));
		if kept.is_file() {
			return Some(kept);
		}
		fs::create_dir_all(&self.into).ok()?;
		if ending == "pdf" {
			let beside = self.into.join(format!(".{name}"));
			let page = (self.draws_pdf)
				.then(|| first_page(bytes, &beside))
				.flatten()
				.and_then(|page| fs::rename(page, &kept).ok());
			_ = fs::remove_dir_all(beside);
			page.map(|()| kept)
		} else {
			shrink(bytes, &kept)?;
			Some(kept)
		}
	}
}

fn shrink(bytes: &[u8], into: &Path) -> Option<()> {
	let mut reader = image::ImageReader::new(Cursor::new(bytes))
		.with_guessed_format()
		.ok()?;
	let mut limits = image::Limits::default();
	limits.max_image_width = Some(12_000);
	limits.max_image_height = Some(12_000);
	limits.max_alloc = Some(256 * 1024 * 1024);
	reader.limits(limits);
	let picture = reader.decode().ok()?;
	let small = if picture.width().max(picture.height()) > SIDE {
		picture.thumbnail(SIDE, SIDE)
	} else {
		picture
	};
	small.save_with_format(into, image::ImageFormat::Png).ok()
}

/// The first page as the system draws it, in `folder`, from a copy of the file that is only ours.
fn first_page(bytes: &[u8], folder: &Path) -> Option<PathBuf> {
	fs::create_dir_all(folder).ok()?;
	let file = folder.join("page.pdf");
	fs::write(&file, bytes).ok()?;
	let (mut command, page) = drawer(&file, folder)?;
	let done = run(&mut command, DRAWING).ok()?;
	(done.status.success() && page.is_file()).then_some(page)
}

/// Quick Look, which draws in a sandbox of its own.
#[cfg(target_os = "macos")]
fn drawer(file: &Path, folder: &Path) -> Option<(Command, PathBuf)> {
	let mut command = Command::new("/usr/bin/qlmanage");
	command.args(["-t", "-s", &SIDE.to_string(), "-o"]);
	command.arg(folder).arg(file);
	Some((command, folder.join("page.pdf.png")))
}

#[cfg(not(target_os = "macos"))]
fn drawer(file: &Path, folder: &Path) -> Option<(Command, PathBuf)> {
	let program = ["/usr/bin/pdftoppm", "/usr/local/bin/pdftoppm"]
		.into_iter()
		.find(|program| Path::new(program).is_file())?;
	let mut command = Command::new(program);
	command.args(["-png", "-singlefile", "-f", "1", "-l", "1", "-scale-to"]);
	command.arg(SIDE.to_string()).arg(file);
	command.arg(folder.join("page"));
	Some((command, folder.join("page.png")))
}

/// A file of the folder, never one that a link takes out of it.
fn read_inside(folder: &Path, path: &str) -> Option<Vec<u8>> {
	let root = folder.canonicalize().ok()?;
	let real = root.join(path).canonicalize().ok()?;
	if !real.starts_with(&root) {
		return None;
	}
	let file = fs::OpenOptions::new()
		.read(true)
		.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
		.open(&real)
		.ok()?;
	let about = file.metadata().ok()?;
	// A folder on the way can have turned into a link between the two looks.
	let there = fs::symlink_metadata(real.canonicalize().ok()?.as_path()).ok()?;
	let same = (about.dev(), about.ino()) == (there.dev(), there.ino());
	if !same || !about.is_file() || about.len() > BIGGEST {
		return None;
	}
	let mut bytes = Vec::new();
	file.take(BIGGEST).read_to_end(&mut bytes).ok()?;
	Some(bytes)
}

#[cfg(test)]
mod tests {
	use std::os::unix::fs::symlink;

	use super::*;
	use crate::project::testing::Folder;

	fn picture(path: &Path) {
		image::RgbImage::new(8, 8)
			.save_with_format(path, image::ImageFormat::Png)
			.unwrap();
	}

	fn making(folder: &Folder, into: &Path) -> Making {
		Making {
			folder: folder.path().into(),
			base: "HEAD".into(),
			into: into.into(),
			draws_pdf: true,
		}
	}

	#[test]
	fn only_what_the_work_made_inside_its_copy_is_shown() {
		let folder = Folder::repository();
		let outside = tempfile::tempdir().unwrap();
		picture(&folder.path().join("logo.png"));
		folder.commit("logo");
		picture(&folder.path().join("new.png"));
		picture(&outside.path().join("theirs.png"));
		symlink(
			outside.path().join("theirs.png"),
			folder.path().join("link.png"),
		)
		.unwrap();
		symlink(outside.path(), folder.path().join("out")).unwrap();
		folder.write("broken.png", "not a picture");
		let into = outside.path().join("kept");
		let making = making(&folder, &into);
		assert_eq!(making.of("new.png").map(|it| it.len()), Some(1));
		for path in [
			"logo.png",
			"link.png",
			"out/theirs.png",
			"leeme.rs",
			"gone.png",
		] {
			assert_eq!(making.of(path), None, "{path}");
		}
		assert_eq!(making.of("broken.png"), Some(Vec::new()));
	}

	#[test]
	fn the_system_draws_the_first_page_of_a_pdf() {
		let folder = Folder::repository();
		let into = tempfile::tempdir().unwrap();
		folder.write("leeme.txt", "recipes");
		folder.commit("start");
		folder.write(
			"page.pdf",
			"%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n\
			2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n\
			3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 280]>>endobj\n\
			trailer<</Root 1 0 R>>\n%%EOF\n",
		);
		let making = making(&folder, into.path());
		let drawn = making.of("page.pdf").unwrap();
		let can = cfg!(target_os = "macos")
			|| ["/usr/bin/pdftoppm", "/usr/local/bin/pdftoppm"]
				.iter()
				.any(|program| Path::new(program).is_file());
		assert_eq!(drawn.len(), usize::from(can));
		// Nothing is left of the drawing but the page.
		let left = fs::read_dir(into.path()).unwrap().count();
		assert_eq!(left, drawn.len());
	}
}
