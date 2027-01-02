//! What the page looks like, as the browser sends it.

use std::io::Cursor;

use base64::{Engine as _, prelude::BASE64_STANDARD};
use zune_jpeg::{
	JpegDecoder,
	zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions},
};

/// A picture of the page, in the pixels of the screen.
#[derive(Clone, PartialEq, Eq)]
pub struct Frame {
	pub width: u32,
	pub height: u32,
	/// Four bytes for each pixel: blue, green, red and 255.
	pub pixels: Vec<u8>,
}

impl std::fmt::Debug for Frame {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		write!(f, "Frame({}x{})", self.width, self.height)
	}
}

/// `None` if it isn't a whole picture: the next one will be.
pub(super) fn decode(picture: &str) -> Option<Frame> {
	read(&BASE64_STANDARD.decode(picture).ok()?)
}

pub(super) fn read(bytes: &[u8]) -> Option<Frame> {
	if bytes.starts_with(b"\x89PNG") {
		png(bytes)
	} else {
		jpeg(bytes)
	}
}

fn jpeg(bytes: &[u8]) -> Option<Frame> {
	let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::BGRA);
	let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
	let pixels = decoder.decode().ok()?;
	let (width, height) = decoder.dimensions()?;
	whole(width as u32, height as u32, pixels)
}

pub(super) fn png(bytes: &[u8]) -> Option<Frame> {
	let mut decoder = png::Decoder::new(Cursor::new(bytes));
	decoder.set_transformations(png::Transformations::ALPHA | png::Transformations::STRIP_16);
	// It comes from a pipe and not from a disk that could have damaged it.
	decoder.ignore_checksums(true);
	let mut reader = decoder.read_info().ok()?;
	let mut pixels = vec![0; reader.output_buffer_size()?];
	let info = reader.next_frame(&mut pixels).ok()?;
	if info.color_type != png::ColorType::Rgba {
		return None;
	}
	pixels.truncate(info.buffer_size());
	for pixel in pixels.as_chunks_mut::<4>().0 {
		pixel.swap(0, 2);
	}
	whole(info.width, info.height, pixels)
}

pub(super) fn to_png(frame: &Frame) -> Option<Vec<u8>> {
	let mut pixels = frame.pixels.clone();
	for pixel in pixels.as_chunks_mut::<4>().0 {
		pixel.swap(0, 2);
	}
	let mut file = Cursor::new(Vec::new());
	let mut encoder = png::Encoder::new(&mut file, frame.width, frame.height);
	encoder.set_color(png::ColorType::Rgba);
	encoder.set_compression(png::Compression::Fast);
	let mut writer = encoder.write_header().ok()?;
	writer.write_image_data(&pixels).ok()?;
	writer.finish().ok()?;
	Some(file.into_inner())
}

fn whole(width: u32, height: u32, pixels: Vec<u8>) -> Option<Frame> {
	(pixels.len() == width as usize * height as usize * 4).then_some(Frame {
		width,
		height,
		pixels,
	})
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_colours_of_a_picture_are_in_the_order_of_the_screen() {
		let mut file = Vec::new();
		let mut encoder = png::Encoder::new(&mut file, 2, 1);
		encoder.set_color(png::ColorType::Rgb);
		let mut writer = encoder.write_header().unwrap();
		writer.write_image_data(&[255, 0, 0, 1, 2, 3]).unwrap();
		writer.finish().unwrap();
		let frame = decode(&BASE64_STANDARD.encode(&file)).unwrap();
		assert_eq!((frame.width, frame.height), (2, 1));
		assert_eq!(frame.pixels, [0, 0, 255, 255, 3, 2, 1, 255]);
		assert!(decode(&BASE64_STANDARD.encode(&file[..file.len() / 2])).is_none());
	}
}
