//! The one sound of a notice, made here: two soft notes, the second higher, in a fifth of a second.

use std::{f32::consts::TAU, sync::OnceLock};

const RATE: u32 = 22_050;

pub fn wav() -> &'static [u8] {
	static WAV: OnceLock<Vec<u8>> = OnceLock::new();
	WAV.get_or_init(|| {
		let mut samples = vec![0f32; (RATE as f32 * 0.24) as usize];
		for (pitch, start) in [(880.0, 0.0), (1318.5, 0.07)] {
			let first = (RATE as f32 * start) as usize;
			for (index, sample) in samples.iter_mut().enumerate().skip(first) {
				let time = (index - first) as f32 / RATE as f32;
				// Rises in a few milliseconds, so it does not click, and dies away.
				let loud = (time / 0.006).min(1.0) * (-time * 28.0).exp();
				*sample += (TAU * pitch * time).sin() * loud * 0.16;
			}
		}
		let bytes = samples.len() as u32 * 2;
		let mut wav = Vec::with_capacity(44 + bytes as usize);
		wav.extend(b"RIFF");
		wav.extend((36 + bytes).to_le_bytes());
		wav.extend(b"WAVEfmt ");
		wav.extend(16u32.to_le_bytes());
		// Plain samples, one channel.
		wav.extend(1u16.to_le_bytes());
		wav.extend(1u16.to_le_bytes());
		wav.extend(RATE.to_le_bytes());
		wav.extend((RATE * 2).to_le_bytes());
		wav.extend(2u16.to_le_bytes());
		wav.extend(16u16.to_le_bytes());
		wav.extend(b"data");
		wav.extend(bytes.to_le_bytes());
		for sample in samples {
			wav.extend(((sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16).to_le_bytes());
		}
		wav
	})
}
