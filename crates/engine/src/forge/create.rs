//! A new repository in the account of the person, and the first thing that it gets.

use std::path::Path;

use serde_json::json;

use super::{
	Error, GitHub, Listing, Slug,
	explore::listing,
	github::{HOST, Refusal},
	push::push,
};

impl GitHub {
	/// Makes an empty one in the account that is signed in. None when that name is taken.
	pub(crate) fn create(&self, name: &str, public: bool) -> Result<Option<Listing>, Error> {
		let input = json!({ "name": name, "private": !public, "auto_init": false });
		let arguments = [
			"api",
			"--hostname",
			HOST,
			"-X",
			"POST",
			"user/repos",
			"--input",
			"-",
		];
		match self.request(&arguments, Some(input.to_string().into_bytes())) {
			Ok(made) => listing(&made).map(Some),
			Err(Refusal {
				status: 422, body, ..
			}) if body.to_string().contains("already exists") => Ok(None),
			Err(Refusal { error, .. }) => Err(error),
		}
	}

	/// Sends one commit as the main branch of a repository that has nothing else. It goes with the
	/// account of `gh`, which is the one that the person was told, and it forces nothing.
	pub(crate) fn push_first(
		&self,
		folder: &Path,
		repository: &Slug,
		commit: &str,
		branch: &str,
	) -> Result<(), Error> {
		let (url, settings) = self.address(repository)?;
		let reference = format!("{commit}:refs/heads/{branch}");
		push(folder, &settings, &[], &url, &reference, branch)
	}
}
