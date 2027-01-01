//! What has been spent and how far it may go.

use astreo_engine::sample;
use gpui::{App, Entity, Window};
use jiff::civil::date;

use super::{Board, board, open_settings};
use crate::{SettingsPage, Workspace};

pub fn boards() -> Vec<Board> {
	vec![
		board("AjustesUso", usage),
		Board {
			data: sample::nothing_spent,
			day: Some(date(2027, 1, 1)),
			..board("VacioUso", usage)
		},
		Board {
			data: sample::all_at_work,
			..board("AjustesLimites", |workspace, _, cx| {
				open_settings(SettingsPage::Limits, workspace, cx);
			})
		},
	]
}

fn usage(workspace: &Entity<Workspace>, _: &mut Window, cx: &mut App) {
	open_settings(SettingsPage::Usage, workspace, cx);
}
