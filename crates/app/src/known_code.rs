//! The last the engine told of some code: one answer of each kind.

use std::sync::Arc;

use astreo_engine::{
	browse::{CodeFile, CodeFiles, CodeUpdate, CommitList, FileBlame, Signed},
	project::Error,
};

#[derive(Default)]
pub struct KnownCode {
	pub files: Option<Result<Arc<CodeFiles>, Error>>,
	pub file: Option<Arc<CodeFile>>,
	/// With the path it is of.
	pub blame: Option<(String, Result<Arc<FileBlame>, Error>)>,
	pub history: Option<Result<Arc<CommitList>, Error>>,
	/// With the commit that was asked for.
	pub commit: Option<(String, Result<Arc<Signed>, Error>)>,
	/// With the commit it is from.
	pub commit_file: Option<(String, Arc<CodeFile>)>,
}

impl KnownCode {
	pub(crate) fn apply(&mut self, update: CodeUpdate) {
		match update {
			CodeUpdate::Files(files) => self.files = Some(files),
			CodeUpdate::File(file) => self.file = Some(file),
			CodeUpdate::Blame { path, blame } => self.blame = Some((path, blame)),
			CodeUpdate::History(history) => self.history = Some(history),
			CodeUpdate::Commit { commit, found } => self.commit = Some((commit, found)),
			CodeUpdate::CommitFile { commit, file } => self.commit_file = Some((commit, file)),
		}
	}

	/// What is known of the files, when they could be read.
	pub fn read_files(&self) -> Option<&Arc<CodeFiles>> {
		self.files.as_ref()?.as_ref().ok()
	}
}
