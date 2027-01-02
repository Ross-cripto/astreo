//! What a bot puts on its card of «Hoy» besides the words, and the picture of the page that it can
//! show.

use std::io::Cursor;

use image::{ImageReader, codecs::jpeg::JpegEncoder};

use super::{act::Hands, inputs::CardAbout, web};
use crate::{
	TaskId,
	bots::{Heard, Why},
};

/// The widest that a picture of a page is kept.
const WIDEST: u32 = 960;

/// Only the tasks of projects that it may read: a title says what is in one.
pub(super) fn about(hands: &Hands, asked: CardAbout) -> Result<String, String> {
	if matches!(hands.why, Why::Bot(_)) {
		return Err("You are answering a bot: the person gets no card of this.".into());
	}
	let mut tasks = Vec::new();
	for number in asked.tasks.into_iter().take(12) {
		let id = TaskId(number);
		let project = hands
			.voice
			.look(move |state, _| state.data.world.task(id).map(|task| task.project))
			.flatten()
			.ok_or_else(|| format!("There is no task {number}."))?;
		hands.ground(&project.0.to_string())?;
		tasks.push(id);
	}
	hands.voice.tell(Heard::About(tasks, asked.see));
	Ok("Noted.".into())
}

/// The page on screen in JPEG, without what only the person writes.
pub(super) fn of_page(hands: &Hands) -> Result<Vec<u8>, String> {
	let browser = hands.web.as_ref().ok_or("You have no browser.")?;
	let page = web::on_page(hands, browser)?;
	let picture = page.reins().picture();
	let picture = picture
		.map_err(|no| web::refused(hands, &page, no))?
		.ok_or("The person has typed a secret in this page, so there is no picture of it.")?;
	small(&picture).ok_or_else(|| "The picture could not be made.".into())
}

fn small(picture: &[u8]) -> Option<Vec<u8>> {
	let reader = ImageReader::new(Cursor::new(picture));
	let picture = reader.with_guessed_format().ok()?.decode().ok()?;
	let picture = if picture.width() > WIDEST {
		picture.thumbnail(WIDEST, u32::MAX)
	} else {
		picture
	};
	let mut small = Vec::new();
	let encoder = JpegEncoder::new_with_quality(&mut small, 80);
	picture.into_rgb8().write_with_encoder(encoder).ok()?;
	Some(small)
}
