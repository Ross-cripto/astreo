//! Files that the engine tells of by their path, which are in this computer or in the one it uses.

use std::{
	hash::{Hash, Hasher},
	io::{self, ErrorKind},
	path::{Path, PathBuf},
	sync::Arc,
};

use astreo_engine::Engine;
use gpui::{App, Asset, Global, Image, ImageCacheError, ImageFormat, ImageSource};

/// The way to the computer that has the files, if it is not this one.
#[derive(Default)]
struct Far {
	engine: Option<Engine>,
	/// The pictures that did not arrive.
	missed: Vec<Kept>,
}

impl Global for Far {}

/// Where the files are from now on. Without an engine they are in this computer.
pub fn files_in(engine: Option<Engine>, cx: &mut App) {
	cx.set_global(Far {
		engine,
		missed: Vec::new(),
	});
}

/// A picture that the engine keeps.
#[derive(Clone)]
pub struct Kept {
	pub path: PathBuf,
	far: Option<Engine>,
}

impl Kept {
	pub fn new(path: PathBuf, cx: &App) -> Self {
		let far = cx.try_global::<Far>().and_then(|far| far.engine.clone());
		Self { path, far }
	}

	#[cfg(test)]
	pub fn here(path: PathBuf) -> Self {
		Self { path, far: None }
	}

	/// Slow: never in the window's thread.
	pub fn read(&self) -> io::Result<Vec<u8>> {
		match &self.far {
			None => std::fs::read(&self.path),
			Some(engine) => gpui::block_on(engine.far_picture(self.path.clone()))
				.ok_or_else(|| ErrorKind::NotConnected.into()),
		}
	}
}

impl PartialEq for Kept {
	fn eq(&self, other: &Self) -> bool {
		self.path == other.path && self.far.is_some() == other.far.is_some()
	}
}

impl Eq for Kept {}

impl Hash for Kept {
	fn hash<H: Hasher>(&self, state: &mut H) {
		self.path.hash(state);
		self.far.is_some().hash(state);
	}
}

/// Brings one from the other computer, once for all the places that show it.
struct Brings;

impl Asset for Brings {
	type Source = Kept;
	type Output = Option<Arc<Image>>;

	// Not an `async fn`: that would hold the app too, which stays in the window's thread.
	#[allow(clippy::manual_async_fn)]
	fn load(
		source: Kept,
		_: &mut App,
	) -> impl Future<Output = Option<Arc<Image>>> + Send + 'static {
		async move {
			let bytes = source.far?.far_picture(source.path).await?;
			let format = image::guess_format(&bytes).ok()?;
			let format = ImageFormat::from_mime_type(format.to_mime_type())?;
			Some(Arc::new(Image::from_bytes(format, bytes)))
		}
	}
}

/// To show a picture that the engine told of.
pub fn picture(path: &Path, cx: &App) -> ImageSource {
	let kept = Kept::new(path.into(), cx);
	if kept.far.is_none() {
		return kept.path.into();
	}
	ImageSource::Custom(Arc::new(move |window, cx| {
		if let Some(image) = window.use_asset::<Brings>(&kept, cx)? {
			return image.use_render_image(window, cx).map(Ok);
		}
		let missed = &mut cx.default_global::<Far>().missed;
		if !missed.contains(&kept) {
			missed.push(kept.clone());
		}
		Some(Err(ImageCacheError::Asset("it did not arrive".into())))
	}))
}

/// The other computer is back: what did not arrive is asked for again.
pub fn ask_again(cx: &mut App) {
	let missed = std::mem::take(&mut cx.default_global::<Far>().missed);
	for kept in &missed {
		cx.remove_asset::<Brings>(kept);
	}
	if !missed.is_empty() {
		cx.refresh_windows();
	}
}
