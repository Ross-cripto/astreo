//! Small pictures of what a task made or looked at: of pictures, and of the first two pages of a PDF, which
//! the system draws behind a wall. The files are of an agent: nothing is read out of its copy, and what is shown is
//! a picture that Astreo made and keeps, so that it stays as it was.

use std::{
	fs,
	io::{self, Cursor, Read},
	os::unix::fs::{MetadataExt, OpenOptionsExt},
	path::{Path, PathBuf},
	sync::{Mutex, PoisonError},
};

use sha2::{Digest, Sha256};

use crate::{Preview, project::cli::git, sandbox::draw_pdf};

/// In the folder of Astreo.
pub(crate) const FOLDER: &str = "previews";

const PICTURES: [&str; 8] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff"];
const BIGGEST: u64 = 20 * 1024 * 1024;
/// The longest side of what is kept: twice the widest it is shown.
const SIDE: u32 = 600;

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

	fn draw(&self, ending: &str, bytes: &[u8]) -> Vec<PathBuf> {
		let name: String = Sha256::digest(bytes)[..12]
			.iter()
			.map(|byte| format!("{byte:02x}"))
			.collect();
		// What a turn made is often what its agent looked at too, and both are drawn when it ends.
		static DRAWING: Mutex<()> = Mutex::new(());
		let _drawing = DRAWING.lock().unwrap_or_else(PoisonError::into_inner);
		let first = self.into.join(format!("{name}.png"));
		let second = self.into.join(format!("{name}-2.png"));
		if !first.is_file() && fs::create_dir_all(&self.into).is_ok() {
			if ending != "pdf" {
				shrink(bytes, &first);
			} else if self.draws_pdf {
				let beside = self.into.join(format!(".{name}"));
				draw_pages(bytes, &beside, [&first, &second]);
				_ = fs::remove_dir_all(beside);
			}
		}
		[first, second]
			.into_iter()
			.filter(|kept| kept.is_file())
			.collect()
	}
}

/// The first two pages, drawn behind a wall in `folder` from a copy of the file that is only ours.
/// What comes out is read as any other file of an agent, and drawn again by us.
fn draw_pages(bytes: &[u8], folder: &Path, into: [&Path; 2]) -> Option<()> {
	fs::create_dir_all(folder).ok()?;
	let file = folder.join("page.pdf");
	fs::write(&file, bytes).ok()?;
	draw_pdf(&file, folder, SIDE, 2).ok()?;
	// Some programs fill the number with zeros.
	let page = |number: u32| {
		(1..=6).find_map(|width| read_inside(folder, &format!("page-{number:0width$}.png")))
	};
	// The first goes last: with it there, both are.
	if let Some(bytes) = page(2) {
		shrink(&bytes, into[1]);
	}
	shrink(&page(1)?, into[0])
}

/// Takes away the previews that `named`, all that is kept and can name one, doesn't name. For when
/// nothing is being drawn yet.
pub(crate) fn sweep(folder: &Path, named: &str) {
	let Ok(tasks) = fs::read_dir(folder) else {
		return;
	};
	for task in tasks.flatten() {
		let Ok(kept) = fs::read_dir(task.path()) else {
			continue;
		};
		for preview in kept.flatten() {
			let name = Path::new(FOLDER)
				.join(task.file_name())
				.join(preview.file_name());
			match preview.file_type() {
				Ok(kind) if kind.is_dir() => _ = fs::remove_dir_all(preview.path()),
				_ if !name.to_str().is_some_and(|name| named.contains(name)) => {
					_ = fs::remove_file(preview.path());
				}
				_ => {}
			}
		}
		// Only if it was left empty.
		_ = fs::remove_dir(task.path());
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
	// What is there is taken for whole.
	let half = into.with_extension("half");
	small
		.save_with_format(&half, image::ImageFormat::Png)
		.map_err(io::Error::other)
		.and_then(|()| fs::rename(&half, into))
		.inspect_err(|_| _ = fs::remove_file(&half))
		.ok()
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

	/// Red on its first page, blue on the others.
	fn pdf(pages: usize) -> Vec<u8> {
		let kids: String = (0..pages)
			.map(|at| format!("{} 0 R ", 3 + at * 2))
			.collect();
		let mut objects = vec![
			"<</Type/Catalog/Pages 2 0 R>>".to_owned(),
			format!("<</Type/Pages/Kids[{kids}]/Count {pages}>>"),
		];
		for at in 0..pages {
			let color = if at == 0 { "1 0 0" } else { "0 0 1" };
			let paint = format!("{color} rg 0 0 200 280 re f");
			objects.push(format!(
				"<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 280]/Contents {} 0 R>>",
				4 + at * 2
			));
			objects.push(format!(
				"<</Length {}>>stream\n{paint}\nendstream",
				paint.len()
			));
		}
		let mut file = "%PDF-1.4\n".to_owned();
		let mut table = String::new();
		for (at, object) in objects.iter().enumerate() {
			table += &format!("{:010} 00000 n \n", file.len());
			file += &format!("{} 0 obj{object}endobj\n", at + 1);
		}
		let (count, start) = (objects.len() + 1, file.len());
		file += &format!("xref\n0 {count}\n0000000000 65535 f \n{table}");
		file += &format!("trailer<</Size {count}/Root 1 0 R>>\nstartxref\n{start}\n%%EOF\n");
		file.into_bytes()
	}

	#[test]
	fn what_nothing_names_is_taken_away() {
		let data = tempfile::tempdir().unwrap();
		let folder = data.path().join(FOLDER);
		for path in ["1/a.png", "1/b.png", "1/.c/page.pdf", "2/a.png"] {
			let path = folder.join(path);
			fs::create_dir_all(path.parent().unwrap()).unwrap();
			fs::write(path, "").unwrap();
		}
		let named = format!(r#"{{"image":"{}"}}"#, folder.join("1/a.png").display());
		sweep(&folder, &named);
		assert!(folder.join("1/a.png").is_file());
		for gone in ["1/b.png", "1/.c", "2"] {
			assert!(!folder.join(gone).exists(), "{gone}");
		}
	}

	#[test]
	fn the_system_draws_the_first_two_pages_of_a_pdf() {
		let folder = Folder::repository();
		let into = tempfile::tempdir().unwrap();
		folder.write("leeme.txt", "recipes");
		folder.commit("start");
		folder.write("one.pdf", pdf(1));
		folder.write("three.pdf", pdf(3));
		let making = making(&folder, into.path());
		let can = cfg!(target_os = "macos")
			|| ["/usr/bin/pdftoppm", "/usr/local/bin/pdftoppm"]
				.iter()
				.any(|program| Path::new(program).is_file());
		assert_eq!(making.of("one.pdf").unwrap().len(), usize::from(can));
		let drawn = making.of("three.pdf").unwrap();
		assert_eq!(drawn.len(), 2 * usize::from(can));
		for (preview, color) in drawn.iter().zip([[255, 0, 0], [0, 0, 255]]) {
			let Preview::Image(page) = preview else {
				panic!("{preview:?}");
			};
			let page = image::open(page).unwrap().to_rgb8();
			assert_eq!(page.height(), SIDE);
			let seen = page.get_pixel(page.width() / 2, SIDE / 2).0;
			assert!(
				(0..3).all(|at| seen[at].abs_diff(color[at]) < 40),
				"{seen:?}"
			);
		}
		// Nothing is left of the drawing but the pages.
		let left = fs::read_dir(into.path()).unwrap().count();
		assert_eq!(left, 3 * usize::from(can));
		assert_eq!(making.of("three.pdf"), Some(drawn), "what is drawn is kept");
	}
}
