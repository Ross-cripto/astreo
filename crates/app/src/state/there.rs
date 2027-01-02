//! The computer that has the projects: whether it is another one, and whether it answers.

use std::{
	path::PathBuf,
	sync::Arc,
	time::{Duration, SystemTime},
};

use astreo_engine::{
	TaskState,
	link::{Connection, Folders, Invitation, There},
};
use gpui::Context;

use super::{AppState, Changed, Layer, Screen};
use crate::{far, paused::paused};

/// What a connection that comes back by itself may take without anybody being told.
const SILENCE: Duration = Duration::from_secs(2);

impl AppState {
	pub(super) fn hear_there(&mut self, there: Arc<There>, cx: &mut Context<Self>) {
		let was_silent = self.silence().is_some();
		if there.connection == Connection::On {
			if self.silent_since.take().is_some() {
				self.behind.hear_back();
				far::ask_again(cx);
			}
		} else if self.silent_since.is_none() {
			self.silent_since = Some(SystemTime::now());
			// The code was good only while this window was there.
			if self.linking.take().is_some() {
				cx.emit(Changed::Linking);
			}
			cx.spawn(async move |state, cx| {
				cx.background_executor().timer(SILENCE).await;
				let told = state.update(cx, |state, cx| {
					state.show_world(cx);
					cx.emit(Changed::There);
				});
				told.ok();
			})
			.detach();
		}
		if self.there.is_none() && !there.here {
			far::files_in(Some(self.engine.clone()), cx);
		}
		self.there = Some(there);
		if was_silent != self.silence().is_some() {
			self.show_world(cx);
		}
		cx.emit(Changed::There);
	}

	/// Whether the projects are in another computer, whose files and screen are not at hand.
	pub fn is_device(&self) -> bool {
		self.there.as_ref().is_some_and(|there| !there.here)
	}

	/// Whether the computer that has the projects can be asked for something now.
	pub fn is_there(&self) -> bool {
		self.silent_since.is_none()
	}

	/// The computer that is used and can't be worked with now, and since when.
	pub fn silence(&self) -> Option<(&There, SystemTime)> {
		let (there, since) = (self.there.as_deref()?, self.silent_since?);
		let lasts = since.elapsed().unwrap_or_default() >= SILENCE;
		(there.connection != Connection::Away || lasts).then_some((there, since))
	}

	/// Asks the person whether to use the computer of that address.
	pub fn invite(&mut self, invitation: Invitation, cx: &mut Context<Self>) {
		self.invitation = Some(invitation);
		cx.emit(Changed::Invitation);
		self.show_layer(Some(Layer::Join), cx);
	}

	/// The folders of the computer that is used, in its home unless it is somewhere else.
	pub fn far_folders(
		&self,
		at: Option<PathBuf>,
	) -> impl Future<Output = Option<Folders>> + use<> {
		self.engine.far_folders(at)
	}

	/// Whether an agent is at work in this computer.
	pub fn works_here(&self) -> bool {
		let mut tasks = self.world.projects.iter().flat_map(|it| &it.tasks);
		!self.is_device() && tasks.any(|it| matches!(it.state, TaskState::Working { .. }))
	}

	/// The last world told, with nothing at work if its computer does not answer.
	pub(super) fn show_world(&mut self, cx: &mut Context<Self>) {
		self.world = match self.silence() {
			Some(_) => Arc::new(paused(&self.told)),
			None => self.told.clone(),
		};
		if !self.exists(self.screen) {
			self.open(Screen::Home, cx);
		}
		self.open_awaited(cx);
		cx.emit(Changed::World);
	}

	/// For the drawing, where there is no other computer: one that stopped answering then.
	#[cfg(feature = "sample")]
	pub fn draw_lost(&mut self, name: &str, since: SystemTime, cx: &mut Context<Self>) {
		self.there = Some(Arc::new(There {
			name: name.into(),
			connection: Connection::Away,
			here: false,
		}));
		self.silent_since = Some(since);
		self.show_world(cx);
		cx.emit(Changed::There);
	}
}
