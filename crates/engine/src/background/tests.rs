use std::{
	fs,
	io::Cursor,
	os::unix::fs::PermissionsExt,
	path::{Path, PathBuf},
	sync::{
		Arc,
		atomic::{AtomicUsize, Ordering},
	},
};

use async_channel::Receiver;
use image::{ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};

use super::{Background, PhotoFailure, photo};
use crate::{Command, Engine, Failure, Settings, Update, engine::Message, reach::Dropped};

/// A folder that goes away with the test.
struct Temp(PathBuf);

impl Temp {
	fn new() -> Self {
		static NEXT: AtomicUsize = AtomicUsize::new(0);
		let next = NEXT.fetch_add(1, Ordering::Relaxed);
		let path =
			std::env::temp_dir().join(format!("astreo-background-{}-{next}", std::process::id()));
		fs::remove_dir_all(&path).ok();
		fs::create_dir_all(path.join("data")).unwrap();
		Self(path)
	}

	fn data(&self) -> PathBuf {
		self.0.join("data")
	}

	fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
		let path = self.0.join(name);
		fs::write(&path, bytes).unwrap();
		path
	}
}

impl Drop for Temp {
	fn drop(&mut self) {
		fs::remove_dir_all(&self.0).ok();
	}
}

/// Red at the left and blue at the right.
fn halves(width: u32, height: u32) -> RgbImage {
	RgbImage::from_fn(width, height, |x, _| {
		if x < width / 2 {
			Rgb([250, 0, 0])
		} else {
			Rgb([0, 0, 250])
		}
	})
}

fn jpeg(picture: &RgbImage) -> Vec<u8> {
	let mut bytes = Cursor::new(Vec::new());
	picture.write_to(&mut bytes, ImageFormat::Jpeg).unwrap();
	bytes.into_inner()
}

/// What a camera adds: how it was held, and who made it.
fn with_exif(jpeg: &[u8], orientation: u8) -> Vec<u8> {
	let mut exif = b"Exif\0\0MM\0*\0\0\0\x08\0\x02".to_vec();
	exif.extend(b"\x01\x0f\0\x02\0\0\0\x04Cam\0");
	exif.extend([1, 0x12, 0, 3, 0, 0, 0, 1, 0, orientation, 0, 0]);
	exif.extend([0; 4]);
	let mut bytes = jpeg[..2].to_vec();
	bytes.extend([0xff, 0xe1]);
	bytes.extend((exif.len() as u16 + 2).to_be_bytes());
	bytes.extend(exif);
	bytes.extend(&jpeg[2..]);
	bytes
}

fn taken(temp: &Temp, path: &Path) -> RgbImage {
	let kept = photo::take(&Dropped::File(path.into()), &temp.data()).unwrap();
	assert!(fs::metadata(&kept).unwrap().len() <= 2 * 1024 * 1024);
	image::open(kept).unwrap().to_rgb8()
}

fn is_near(pixel: &Rgb<u8>, color: [u8; 3]) -> bool {
	(0..3).all(|i| pixel.0[i].abs_diff(color[i]) < 24)
}

#[test]
fn a_photo_is_turned_as_it_was_held_and_says_nothing_of_the_camera() {
	let temp = Temp::new();
	let path = temp.write("photo.jpg", &with_exif(&jpeg(&halves(400, 400)), 6));
	let kept = photo::take(&Dropped::File(path), &temp.data()).unwrap();
	let bytes = fs::read(&kept).unwrap();
	assert!(!bytes.windows(4).any(|part| part == b"Exif"));
	assert_eq!(
		fs::metadata(&kept).unwrap().permissions().mode() & 0o777,
		0o600
	);
	let photo = image::load_from_memory(&bytes).unwrap().to_rgb8();
	assert!(is_near(photo.get_pixel(200, 20), [250, 0, 0]));
	assert!(is_near(photo.get_pixel(200, 380), [0, 0, 250]));
}

#[test]
fn a_big_photo_gets_smaller_and_a_small_one_stays() {
	let temp = Temp::new();
	let big = temp.write("big.jpg", &jpeg(&halves(6000, 4000)));
	assert_eq!(taken(&temp, &big).dimensions(), (2560, 1707));
	let small = temp.write("small.jpg", &jpeg(&halves(300, 200)));
	assert_eq!(taken(&temp, &small).dimensions(), (300, 200));
	let tall = temp.write("tall.jpg", &jpeg(&halves(100, 4000)));
	assert_eq!(taken(&temp, &tall).dimensions(), (100, 100));
	let line = temp.write("line.jpg", &jpeg(&halves(9000, 1)));
	assert_eq!(taken(&temp, &line).dimensions(), (2, 1));
}

#[test]
fn what_is_see_through_is_black() {
	let temp = Temp::new();
	let path = temp.0.join("clear.png");
	RgbaImage::from_pixel(40, 30, Rgba([255, 255, 255, 0]))
		.save(&path)
		.unwrap();
	assert!(is_near(taken(&temp, &path).get_pixel(20, 15), [0, 0, 0]));
}

#[test]
fn what_is_not_a_good_picture_is_said() {
	let temp = Temp::new();
	let problem = |path: &Path| match photo::take(&Dropped::File(path.into()), &temp.data()) {
		Err(Failure::Photo(failure)) => failure,
		other => panic!("expected a failure, got {other:?}"),
	};
	let missing = temp.0.join("missing.jpg");
	assert_eq!(
		problem(&missing),
		PhotoFailure::NotFound {
			path: missing.clone()
		}
	);
	let words = temp.write("words.jpg", b"these are only words");
	let cut = temp.write("cut.png", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR");
	for path in [&words, &cut, &temp.data()] {
		assert_eq!(
			problem(path),
			PhotoFailure::NotAPicture { path: path.clone() }
		);
	}
	// A few bytes that say they are 60 000 pixels each way.
	let mut bomb = Cursor::new(Vec::new());
	RgbImage::new(1, 1)
		.write_to(&mut bomb, ImageFormat::Bmp)
		.unwrap();
	let mut bomb = bomb.into_inner();
	bomb[18..22].copy_from_slice(&60_000u32.to_le_bytes());
	bomb[22..26].copy_from_slice(&60_000u32.to_le_bytes());
	let bomb = temp.write("bomb.bmp", &bomb);
	assert_eq!(problem(&bomb), PhotoFailure::TooBig { path: bomb.clone() });
	assert_eq!(fs::read_dir(temp.data()).unwrap().count(), 0);
}

fn next_settings(updates: &Receiver<Update>) -> Arc<Settings> {
	loop {
		match updates.recv_blocking().unwrap() {
			Update::Settings(settings) => return settings,
			Update::Failed(failure) => panic!("{failure:?}"),
			_ => {}
		}
	}
}

#[test]
fn a_photo_stays_behind_the_window_until_another_takes_its_place() {
	let temp = Temp::new();
	let first = temp.write("first.jpg", &jpeg(&halves(40, 30)));
	let second = temp.write("second.jpg", &jpeg(&halves(60, 30)));
	let database = temp.data().join("astreo.db");

	let (engine, updates) = Engine::open(&database).unwrap();
	let before = next_settings(&updates);
	engine.send(Command::TakePhoto(Dropped::File(first)));
	let with_first = next_settings(&updates);
	assert_eq!(with_first.background, Background::Photo);
	let old = with_first.photo.clone().unwrap();
	engine.send(Command::TakePhoto(Dropped::File(second)));
	let with_second = next_settings(&updates);
	let photo = with_second.photo.clone().unwrap();
	assert_ne!(photo, old);
	// The window may not have heard of the photo yet.
	engine.send(Command::ChangeSettings {
		was: before.clone(),
		to: Settings {
			background: Background::Picture("giza".into()),
			..(*before).clone()
		},
	});
	assert_eq!(next_settings(&updates).photo.as_ref(), Some(&photo));
	drop(engine);
	while updates.recv_blocking().is_ok() {}

	let (_engine, updates) = Engine::open(&database).unwrap();
	let after = next_settings(&updates);
	assert_eq!(after.background, Background::Picture("giza".into()));
	assert_eq!(
		image::open(after.photo.as_ref().unwrap()).unwrap().width(),
		60
	);
	assert!(!old.exists());
}

/// The photos of an iPhone, which only the system can open.
#[cfg(target_os = "macos")]
#[test]
fn a_heic_photo_is_opened_by_the_system() {
	let temp = Temp::new();
	let path = temp.write("photo.jpg", &with_exif(&jpeg(&halves(400, 400)), 6));
	let heic = temp.0.join("photo.heic");
	let made = std::process::Command::new("/usr/bin/sips")
		.args(["-s", "format", "heic"])
		.arg(&path)
		.arg("--out")
		.arg(&heic)
		.output()
		.unwrap();
	assert!(made.status.success());
	let photo = taken(&temp, &heic);
	assert!(is_near(photo.get_pixel(200, 20), [250, 0, 0]));
	assert_eq!(fs::read_dir(temp.data()).unwrap().count(), 1);
}

#[test]
fn a_photo_is_not_thrown_away_before_the_next_one_is_kept() {
	let temp = Temp::new();
	let first = temp.write("first.jpg", &jpeg(&halves(40, 30)));
	let second = temp.write("second.jpg", &jpeg(&halves(60, 30)));
	let database = temp.data().join("astreo.db");
	let (engine, updates) = Engine::open(&database).unwrap();
	next_settings(&updates);
	engine.send(Command::TakePhoto(Dropped::File(first)));
	let old = next_settings(&updates).photo.clone().unwrap();
	let close_the_disk = Message::Apply(Box::new(|state| {
		let db = state.store.as_ref().unwrap().db();
		db.execute_batch("PRAGMA query_only = true").unwrap();
	}));
	engine.inbox.try_send(close_the_disk).ok().unwrap();
	engine.send(Command::TakePhoto(Dropped::File(second)));
	while !matches!(updates.recv_blocking(), Ok(Update::Failed(_))) {}
	drop(engine);
	while updates.recv_blocking().is_ok() {}

	let (_engine, updates) = Engine::open(&database).unwrap();
	assert_eq!(next_settings(&updates).photo.as_ref(), Some(&old));
	assert!(old.exists());
}
