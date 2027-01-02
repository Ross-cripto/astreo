//! What goes behind the window: a picture that comes with the app, or a photo of the person's.

#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(not(target_os = "macos"), path = "linux.rs")]
mod convert;
mod photo;
#[cfg(test)]
mod tests;

use std::{
	fs,
	path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

pub(crate) use photo::is_photo;

use crate::{Failure, StoreError, Update, engine::State, reach::Dropped};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Background {
	#[default]
	None,
	/// One of the app, by the name the window gives it.
	Picture(String),
	/// [`Settings::photo`](crate::Settings::photo).
	Photo,
}

/// Why a photo could not go behind the window.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PhotoFailure {
	NotFound {
		path: PathBuf,
	},
	/// The system does not let Astreo read it.
	Unreadable {
		path: PathBuf,
	},
	/// It is not a picture, or it is broken or of a kind Astreo can't open.
	NotAPicture {
		path: PathBuf,
	},
	/// Opening it would take too much memory.
	TooBig {
		path: PathBuf,
	},
}

impl From<PhotoFailure> for Failure {
	fn from(failure: PhotoFailure) -> Self {
		Self::Photo(failure)
	}
}

/// The photo of that file as it is kept, to take it to another computer.
pub(crate) fn lighten(path: &Path) -> Result<Vec<u8>, Failure> {
	photo::light(&Dropped::File(path.into()), &std::env::temp_dir())
}

impl State {
	/// Keeps a copy of a photo, made small and without what the camera wrote in it, and puts it behind
	/// the window.
	pub(crate) fn take_photo(&mut self, photo: Dropped) {
		let Some(store) = &self.store else {
			let detail = "there is no folder to keep the photo in".into();
			self.tell(Update::Failed(StoreError::Denied { detail }.into()));
			return;
		};
		let folder = store.folder().to_path_buf();
		self.work(
			"photo",
			move || photo::take(&photo, &folder),
			|state, taken| match taken {
				Ok(photo) => {
					let old = state.settings.photo.replace(photo);
					let mut settings = state.settings.clone();
					settings.background = Background::Photo;
					state.set_settings(settings);
					// Until the new one is kept, it is the one that the next start looks for.
					if state.save()
						&& let Some(old) = old
					{
						state.work("old photo", || fs::remove_file(old), |_, _| {});
					}
				}
				Err(failure) => state.tell(Update::Failed(failure)),
			},
		);
	}
}
