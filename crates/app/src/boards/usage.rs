//! What has been spent and how far it may go.

use std::{
	sync::Arc,
	time::{Duration, SystemTime},
};

use astreo_engine::{
	AccountUse, Agent, Cap, Data, Desk, Halt, Language, Settings, TasksAtOnce, Update, WeekCaps,
	agent::{Quota, Window as Left},
	sample,
};
use astreo_ui::Appearance;
use chrono::NaiveDate;
use gpui::{App, Entity, Window};

use super::{Board, board, open_settings};
use crate::{Layer, Screen, SettingsPage, Workspace};

pub fn boards() -> Vec<Board> {
	vec![
		board("AjustesUso", usage),
		Board {
			data: sample::nothing_spent,
			day: NaiveDate::from_ymd_opt(2027, 1, 1),
			..board("VacioUso", usage)
		},
		Board {
			data: sample::all_at_work,
			..board("AjustesLimites", limits)
		},
		// These have no drawing.
		Board {
			appearance: Appearance::Light,
			..board("UsoClaro", |workspace, _, cx| {
				show(SettingsPage::Usage, workspace, cx, in_light);
			})
		},
		Board {
			appearance: Appearance::Light,
			data: sample::all_at_work,
			..board("LimitesClaro", |workspace, _, cx| {
				show(SettingsPage::Limits, workspace, cx, in_light);
			})
		},
		Board {
			size: (980., 620.),
			data: stopped,
			..board("UsoParado", |workspace, _, cx| {
				show(SettingsPage::Usage, workspace, cx, |settings| {
					settings.language = Language::En;
				});
			})
		},
		Board {
			data: alone,
			..board("UsoUno", usage)
		},
		Board {
			size: (980., 900.),
			data: stopped,
			..board("LimitesJuntos", |workspace, _, cx| {
				show(SettingsPage::Limits, workspace, cx, |settings| {
					let caps = &mut settings.caps;
					caps.set_week(
						Agent::Claude,
						WeekCaps {
							warn: 98,
							stop: 100,
						},
					);
					caps.set_week(Agent::Codex, WeekCaps { warn: 1, stop: 3 });
					caps.task_tokens = None;
					caps.same_failure = None;
					settings.tasks_at_once = TasksAtOnce(1);
				});
			})
		},
		Board {
			data: stopped,
			..board("TareaParada", |workspace, _, cx| {
				halted(
					workspace,
					Cap::Account {
						renews_at: stopped_until(workspace, cx),
						used_up: false,
					},
					cx,
				);
			})
		},
		board("TareaFallando", |workspace, _, cx| {
			let what = "npm test -- --watch=false src/receta".into();
			halted(workspace, Cap::Failures { what, times: 3 }, cx);
		}),
		board("TareaCara", |workspace, _, cx| {
			halted(workspace, Cap::Tokens { most: 5_000_000 }, cx);
		}),
		Board {
			size: (980., 620.),
			data: stopped,
			..board("NuevaParada", |workspace, _, cx| {
				let state = workspace.read(cx).state().clone();
				state.update(cx, |state, cx| state.open(Screen::Home, cx));
			})
		},
	]
}

fn usage(workspace: &Entity<Workspace>, _: &mut Window, cx: &mut App) {
	open_settings(SettingsPage::Usage, workspace, cx);
}

fn limits(workspace: &Entity<Workspace>, _: &mut Window, cx: &mut App) {
	open_settings(SettingsPage::Limits, workspace, cx);
}

/// A page with other settings than the ones of the drawings.
fn show(
	page: SettingsPage,
	workspace: &Entity<Workspace>,
	cx: &mut App,
	change: impl FnOnce(&mut Settings),
) {
	let state = workspace.read(cx).state().clone();
	state.update(cx, |state, cx| {
		state.change_settings(|settings| {
			*settings = sample::settings();
			change(settings);
		});
		state.show_layer(Some(Layer::Settings(page)), cx);
	});
}

fn in_light(settings: &mut Settings) {
	settings.appearance = astreo_engine::Appearance::Light;
}

/// Claude got to its stop, and of Codex only the window of 5 hours is known, since long ago.
fn stopped(now: SystemTime) -> Data {
	const HOUR: Duration = Duration::from_secs(3600);
	let window = |used, far: u32, ago: u32| {
		Some(Left {
			used,
			renews_at: Some(now + HOUR * far),
			seen_at: now - HOUR * ago,
		})
	};
	let account = |agent, hours, week, stopped| AccountUse {
		agent,
		quota: Quota { hours, week },
		stopped,
	};
	Data {
		accounts: [
			account(Agent::Claude, window(100., 2, 0), window(96.4, 80, 0), true),
			account(Agent::Codex, window(3.7, 1, 4), None, false),
		]
		.into(),
		..sample::data(now)
	}
}

/// Only Claude, without bots and with more projects than fit, one of a name that does not.
fn alone(now: SystemTime) -> Data {
	let mut data = sample::data(now);
	Arc::make_mut(&mut data.computer)
		.programs
		.retain(|program| program.agent == Agent::Claude);
	let accounts = data.accounts.iter().take(1).cloned();
	data.accounts = accounts.collect();
	data.world.bots.clear();
	let first = &mut data.world.projects[0];
	Arc::make_mut(first).name = "un-nombre-de-proyecto-que-no-cabe-de-ninguna-manera".into();
	data
}

fn stopped_until(workspace: &Entity<Workspace>, cx: &App) -> Option<SystemTime> {
	let state = workspace.read(cx).state().read(cx);
	let claude = state.accounts.iter().find(|it| it.agent == Agent::Claude);
	claude?.quota.week?.renews_at
}

fn halted(workspace: &Entity<Workspace>, cap: Cap, cx: &mut App) {
	let state = workspace.read(cx).state().clone();
	state.update(cx, |state, cx| {
		let desk = Desk {
			halt: Some(Halt::Cap(cap)),
			..Desk::clone(&state.desk(sample::PDF))
		};
		state.apply(Update::Desk(sample::PDF, Arc::new(desk)), cx);
	});
}
