//! Projects of others: where to find a task in one, how it is brought here and how what was done goes
//! back, which never happens without the person having seen it and said yes.
//!
//! What their code can do while it is here is in [`crate::desk`], with its two walls. All that comes
//! from there was written by people that nobody here knows, so it is only text: it does not say a path,
//! an option of a command nor an address of something that runs here.

mod clone;
mod find;
mod own;
mod rules;
mod state;
mod stop;
#[cfg(test)]
pub(crate) mod tests;
mod upload;
pub(crate) mod words;

pub use find::{Busy, Link, Studied, Unfit, Work, tell_issue, tell_projects, tell_work};
pub use rules::Rules;
pub use state::{AddStep, AddTrouble, Adding, Fork, OfferId, OthersCommand, Stage, Theirs, Took};
pub use upload::{Upload, UploadStage, UploadStep, UploadTrouble};
pub use words::is_yes;

pub(crate) use clone::{add_fork, refresh, take};
pub(crate) use own::among;
pub(crate) use state::{Others, needs};
pub(crate) use upload::{Uploads, can_go};

/// Where their repositories are, in the folder of Astreo.
pub(crate) const FOLDER: &str = "others";
