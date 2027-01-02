//! An image of a project, made ready to be painted.

use std::{io::Cursor, sync::Arc};

use gpui::{
	App, Context, ObjectFit, Render, RenderImage, Subscription, Window, div, img, prelude::*, px,
};
use image::{DynamicImage, Frame, ImageDecoder, ImageReader, Limits};

use super::quiet;
use crate::text::code as text;

/// A small file can say that it holds an image of any size.
const MOST_SIDE: u32 = 20_000;
const MOST_BYTES: u64 = 400 * 1024 * 1024;
/// More than this the graphics card may not take, and no window shows.
const MOST_SHOWN: u32 = 4096;

struct Picture {
	image: Arc<RenderImage>,
	/// What the file says it measures.
	size: (u32, u32),
}

/// An image, as large as it is or as the room there is for it.
pub struct PictureView {
	/// None until it is open, and then nothing inside if it can't be.
	picture: Option<Option<Picture>>,
	_subscription: Subscription,
}

impl PictureView {
	pub fn new(bytes: Arc<[u8]>, cx: &mut Context<Self>) -> Self {
		// Opening one takes longer than a window can wait.
		let reading = cx.background_executor().spawn(async move { read(&bytes) });
		cx.spawn(async move |this, cx| {
			let picture = reading.await;
			_ = this.update(cx, |this, cx| {
				this.picture = Some(picture);
				cx.notify();
			});
		})
		.detach();
		Self {
			picture: None,
			_subscription: cx.on_release(Self::forget),
		}
	}

	/// The graphics card keeps an image until it is told not to.
	fn forget(&mut self, cx: &mut App) {
		if let Some(Some(picture)) = self.picture.take() {
			cx.drop_image(picture.image, None);
		}
	}
}

impl Render for PictureView {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let room = div().size_full();
		match &self.picture {
			None => room,
			Some(None) => room.child(quiet(text::broken_image(cx), cx)),
			Some(Some(picture)) => {
				let (width, height) = picture.size;
				room.flex()
					.items_center()
					.justify_center()
					.p(px(24.))
					.child(
						img(picture.image.clone())
							.w(px(width as f32))
							.h(px(height as f32))
							.max_w_full()
							.max_h_full()
							.object_fit(ObjectFit::ScaleDown),
					)
			}
		}
	}
}

/// None for what is not a whole image, or is too big to be opened.
fn read(bytes: &[u8]) -> Option<Picture> {
	let mut reader = ImageReader::new(Cursor::new(bytes))
		.with_guessed_format()
		.ok()?;
	let mut limits = Limits::default();
	limits.max_image_width = Some(MOST_SIDE);
	limits.max_image_height = Some(MOST_SIDE);
	limits.max_alloc = Some(MOST_BYTES);
	reader.limits(limits);
	let mut decoder = reader.into_decoder().ok()?;
	if decoder.total_bytes() > MOST_BYTES {
		return None;
	}
	let orientation = decoder.orientation().ok()?;
	let mut image = DynamicImage::from_decoder(decoder).ok()?;
	image.apply_orientation(orientation);
	let size = (image.width(), image.height());
	if size.0.max(size.1) > MOST_SHOWN {
		image = image.thumbnail(MOST_SHOWN, MOST_SHOWN);
	}
	let mut pixels = image.into_rgba8();
	// The order the graphics card wants.
	for pixel in pixels.as_chunks_mut::<4>().0 {
		pixel.swap(0, 2);
	}
	Some(Picture {
		image: Arc::new(RenderImage::new([Frame::new(pixels)])),
		size,
	})
}

#[cfg(test)]
mod tests {
	use super::*;

	fn png(width: u32, height: u32) -> Vec<u8> {
		let mut bytes = Cursor::new(Vec::new());
		let image = DynamicImage::new_luma8(width, height);
		image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
		bytes.into_inner()
	}

	#[test]
	fn a_large_image_is_made_smaller() {
		let picture = read(&png(6000, 30)).unwrap();
		assert_eq!(picture.size, (6000, 30));
		assert_eq!(picture.image.size(0).width.0, 4096);
	}

	#[test]
	fn what_is_not_a_whole_image_is_not_shown() {
		let mut bytes = png(40, 40);
		// It says that it measures more than any computer can hold.
		bytes[16..24].copy_from_slice(&[0x7f, 0xff, 0xff, 0xff, 0x7f, 0xff, 0xff, 0xff]);
		assert!(read(&bytes).is_none());
		assert!(read(&png(40, 40)[..50]).is_none());
		assert!(read(b"GIF89a").is_none());
	}
}
