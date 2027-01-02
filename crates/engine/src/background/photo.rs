//! Makes of any photo one that is light to keep and to paint. Photos come from anywhere, so nothing
//! they say about themselves is trusted.

use std::{
	fs::{self, File, OpenOptions},
	io::{self, Cursor, Read, Write},
	os::unix::fs::OpenOptionsExt,
	path::{Path, PathBuf},
	time::{Duration, SystemTime, UNIX_EPOCH},
};

use image::{
	DynamicImage, ImageDecoder, ImageError, ImageFormat, ImageReader, Limits, RgbImage,
	codecs::jpeg::JpegEncoder, error::LimitErrorKind, imageops::FilterType,
};

use super::{PhotoFailure, convert};
use crate::{Failure, StoreError, reach::Dropped};

/// The heaviest file that is read.
const MOST_BYTES: u64 = 200 * 1024 * 1024;
/// More than the biggest photo of a phone.
const MOST_PIXELS: u64 = 130_000_000;
const MOST_MEMORY: u64 = 1024 * 1024 * 1024;
/// A photo keeps enough to cover a window of this size on a dense screen.
const COVERS: (u32, u32) = (2560, 1600);
/// The narrowest and the widest shape worth keeping: what is beyond never shows.
const SHAPES: (f64, f64) = (1., 2.4);
const WEIGHS: usize = 2 * 1024 * 1024;

/// Copies a photo into `folder` and says where it is.
pub(super) fn take(photo: &Dropped, folder: &Path) -> Result<PathBuf, Failure> {
	let bytes = light(photo, folder)?;
	keep(&bytes, folder).map_err(|error| StoreError::from(error).into())
}

/// A photo as it is kept. `folder` is for what is needed in between.
pub(super) fn light(photo: &Dropped, folder: &Path) -> Result<Vec<u8>, Failure> {
	let (path, read) = match photo {
		Dropped::File(path) => (path.as_path(), read(path, folder)?),
		Dropped::Picture { name, bytes } => {
			let path = Path::new(name);
			let format = image::guess_format(bytes).ok();
			let format = format.filter(ImageFormat::reading_enabled);
			let format = format.ok_or_else(|| Problem::NotAPicture.of(path))?;
			(path, (bytes.to_vec(), format))
		}
	};
	let photo = open(read.0, read.1).map_err(|problem| problem.of(path))?;
	Ok(encode(&photo))
}

/// Whether it is one of those kept in `folder`.
pub(crate) fn is_photo(path: &Path, folder: &Path) -> bool {
	let name = path.file_name().and_then(|name| name.to_str());
	path.parent() == Some(folder)
		&& name.is_some_and(|name| name.starts_with("background-") && name.ends_with(".jpg"))
}

/// What is wrong with what is inside a file.
pub(super) enum Problem {
	NotAPicture,
	TooBig,
}

impl Problem {
	fn of(self, path: &Path) -> Failure {
		let path = path.to_path_buf();
		match self {
			Self::NotAPicture => PhotoFailure::NotAPicture { path },
			Self::TooBig => PhotoFailure::TooBig { path },
		}
		.into()
	}
}

fn read(path: &Path, folder: &Path) -> Result<(Vec<u8>, ImageFormat), Failure> {
	let failure = |error: io::Error| -> Failure {
		let path = path.to_path_buf();
		match error.kind() {
			io::ErrorKind::NotFound => PhotoFailure::NotFound { path },
			_ => PhotoFailure::Unreadable { path },
		}
		.into()
	};
	// Opening a pipe or a device could wait forever.
	let found = fs::metadata(path).map_err(failure)?;
	if !found.is_file() {
		return Err(Problem::NotAPicture.of(path));
	}
	if found.len() > MOST_BYTES {
		return Err(Problem::TooBig.of(path));
	}
	let mut bytes = Vec::new();
	File::open(path)
		.and_then(|file| file.take(MOST_BYTES).read_to_end(&mut bytes))
		.map_err(failure)?;
	// What the file says inside, and not its name.
	if let Ok(format) = image::guess_format(&bytes)
		&& format.reading_enabled()
	{
		return Ok((bytes, format));
	}
	let converted = convert::to_jpeg(
		path,
		&temporary(folder, "converted"),
		COVERS.0.max(COVERS.1),
	);
	match converted {
		Some(bytes) => Ok((bytes, ImageFormat::Jpeg)),
		None => Err(Problem::NotAPicture.of(path)),
	}
}

pub(super) fn open(bytes: Vec<u8>, format: ImageFormat) -> Result<RgbImage, Problem> {
	let problem = |error: ImageError| match error {
		ImageError::Limits(limit)
			if !matches!(limit.kind(), LimitErrorKind::Unsupported { .. }) =>
		{
			Problem::TooBig
		}
		_ => Problem::NotAPicture,
	};
	let mut limits = Limits::default();
	limits.max_alloc = Some(MOST_MEMORY);
	let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
	reader.limits(limits);
	let mut decoder = reader.into_decoder().map_err(problem)?;
	let (width, height) = decoder.dimensions();
	if width == 0 || height == 0 {
		return Err(Problem::NotAPicture);
	}
	if u64::from(width) * u64::from(height) > MOST_PIXELS {
		return Err(Problem::TooBig);
	}
	let turned = decoder.orientation().map_err(problem)?;
	let picture = DynamicImage::from_decoder(decoder).map_err(problem)?;
	// A photo on its side covers the window the other way round.
	let sideways = matches!(turned.to_exif(), 5..=8);
	let covers = if sideways {
		(COVERS.1, COVERS.0)
	} else {
		COVERS
	};
	let mut picture = fit(picture, covers);
	picture.apply_orientation(turned);
	Ok(opaque(&crop(picture)))
}

/// Shrinks a picture until it just covers `covers`. A smaller one stays as it is.
fn fit(picture: DynamicImage, covers: (u32, u32)) -> DynamicImage {
	let (width, height) = (picture.width(), picture.height());
	let scale = (f64::from(covers.0) / f64::from(width))
		.max(f64::from(covers.1) / f64::from(height))
		.min(1.);
	if scale == 1. {
		return picture;
	}
	let scaled = |side: u32| ((f64::from(side) * scale).round() as u32).max(1);
	picture.resize_exact(scaled(width), scaled(height), FilterType::CatmullRom)
}

/// Leaves out the ends of a picture too tall or too wide to show whole.
fn crop(picture: DynamicImage) -> DynamicImage {
	let (width, height) = (picture.width(), picture.height());
	let shape = f64::from(width) / f64::from(height);
	let (wanted_width, wanted_height) = if shape > SHAPES.1 {
		((f64::from(height) * SHAPES.1).round() as u32, height)
	} else if shape < SHAPES.0 {
		(width, (f64::from(width) / SHAPES.0).round() as u32)
	} else {
		return picture;
	};
	let (wanted_width, wanted_height) = (wanted_width.max(1), wanted_height.max(1));
	picture.crop_imm(
		(width - wanted_width) / 2,
		(height - wanted_height) / 2,
		wanted_width,
		wanted_height,
	)
}

/// What can be seen through is black, as most of what is around the photo.
fn opaque(picture: &DynamicImage) -> RgbImage {
	if !picture.color().has_alpha() {
		return picture.to_rgb8();
	}
	let seen = picture.to_rgba8();
	RgbImage::from_fn(seen.width(), seen.height(), |x, y| {
		let [red, green, blue, alpha] = seen.get_pixel(x, y).0;
		let over = |channel: u8| (u16::from(channel) * u16::from(alpha) / 255) as u8;
		image::Rgb([over(red), over(green), over(blue)])
	})
}

/// Only the pixels are written, so what the camera knew of the person stays out.
fn encode(photo: &RgbImage) -> Vec<u8> {
	let mut bytes = Vec::new();
	for quality in [84, 74, 62, 48] {
		bytes.clear();
		photo
			.write_with_encoder(JpegEncoder::new_with_quality(&mut bytes, quality))
			.expect("a picture of this size fits in a JPEG");
		if bytes.len() <= WEIGHS {
			break;
		}
	}
	bytes
}

/// Writes it apart and then gives it its name, so a photo is there whole or not at all.
fn keep(bytes: &[u8], folder: &Path) -> io::Result<PathBuf> {
	let half = temporary(folder, "half");
	let written = (|| {
		let mut file = OpenOptions::new()
			.write(true)
			.create_new(true)
			.mode(0o600)
			.open(&half)?;
		file.write_all(bytes)?;
		file.sync_all()?;
		let path = folder.join(format!("background-{}.jpg", moment()));
		fs::rename(&half, &path)?;
		Ok(path)
	})();
	if written.is_err() {
		fs::remove_file(&half).ok();
	}
	written
}

fn temporary(folder: &Path, what: &str) -> PathBuf {
	folder.join(format!(".background-{}-{what}", moment()))
}

/// Tells apart two photos taken one after the other.
fn moment() -> u128 {
	SystemTime::now()
		.duration_since(UNIX_EPOCH)
		.unwrap_or(Duration::ZERO)
		.as_nanos()
}
