//! How busy this computer is, what is installed in it and the room the tasks take.

use std::time::Duration;

use astreo_engine::{Command, Computer, Copies, Load, ProgramTrouble, Settings, TaskState};
use astreo_ui::{
	ActiveTheme, BotColor, BotShape, ButtonKind, HintAlign, HintSide, IconName, TextExt,
	agent_mark, bot, button, dot, form_box, form_row, icon_button, menu, menu_item, meter, section,
	spot, switch,
};
use gpui::{
	AnyElement, App, Context, Div, Entity, Render, Role, SharedString, Subscription, Task, Window,
	div, prelude::*, px,
};

use super::{changes, follow, page, sends};
use crate::{
	AppState, chrome,
	look::mark,
	text::settings::{self as words, Counted},
	updates,
};

const MEASURE: Duration = Duration::from_secs(2);

/// How the page of the computer that has the projects is called.
pub(super) fn name(state: &AppState, cx: &App) -> SharedString {
	match &state.there {
		Some(there) if !there.here => there.name.clone().into(),
		_ => words::computer(cx).into(),
	}
}

pub(super) struct ComputerPage {
	state: Entity<AppState>,
	_subscription: Subscription,
	/// Only while the page is open: measuring also takes its part of the computer.
	_measuring: Task<()>,
}

impl ComputerPage {
	pub(super) fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
		let weak = state.downgrade();
		let measuring = cx.spawn(async move |_, cx| {
			let send = |command: fn() -> Command, cx: &mut gpui::AsyncApp| {
				weak.update(cx, |state, _| state.send(command())).is_ok()
			};
			send(|| Command::LookAtComputer, cx);
			send(|| Command::MeasureCopies, cx);
			while send(|| Command::MeasureComputer, cx) {
				cx.background_executor().timer(MEASURE).await;
			}
		});
		Self {
			_subscription: follow(&state, cx),
			state,
			_measuring: measuring,
		}
	}

	/// Opening again stops what works, so then it asks.
	fn restart(&self, cx: &App) -> AnyElement {
		let working = self
			.state
			.read(cx)
			.world
			.tasks()
			.filter(|task| matches!(task.state, TaskState::Working { .. }))
			.count();
		let name = words::restart(cx);
		let face = icon_button("restart", IconName::Reload, name)
			.radius(6.)
			.hint(HintSide::Below, HintAlign::Right);
		if working == 0 || chrome::is_drawing(cx) {
			return face
				.on_click(|_, _, cx| updates::restart(cx))
				.into_any_element();
		}
		menu("confirm-restart", name, face)
			.roomy()
			.width(0.)
			.place(HintSide::Below, HintAlign::Right)
			.item(
				menu_item(words::stop_and_restart(working, cx), |_, cx| {
					updates::restart(cx)
				})
				.danger(),
			)
			.into_any_element()
	}
}

fn load(load: &Load, cx: &App) -> Div {
	let theme = cx.theme();
	let cell = |name: &'static str, value: String, part: f32, first: bool| {
		div()
			.id(name)
			.role(Role::Image)
			.aria_label(format!("{name}: {value}"))
			.flex_1()
			.min_w_0()
			.pt(px(14.))
			.px(px(16.))
			.pb(px(16.))
			.when(!first, |cell| cell.border_l_1().border_color(theme.line_1))
			.child(
				div()
					.flex()
					.items_baseline()
					.gap(px(8.))
					.type_size(13., 18.)
					.child(
						div()
							.flex_1()
							.min_w_0()
							.truncate()
							.text_color(theme.text_2)
							.child(name),
					)
					.child(div().flex_none().weight(500.).tabular().child(value)),
			)
			.child(meter(part, cx).mt(px(8.)))
	};
	let (memory, disk) = (load.memory, load.disk);
	div()
		.flex()
		.child(cell(
			words::processor(cx),
			format!("{:.0} %", load.processor * 100.),
			load.processor,
			true,
		))
		.child(cell(
			words::memory(cx),
			words::part_of(memory.used, memory.total, Counted::Memory, cx),
			memory.part(),
			false,
		))
		.child(cell(
			words::disk(cx),
			words::part_of(disk.used, disk.total, Counted::Disk, cx),
			disk.part(),
			false,
		))
}

fn installed(
	state: &Entity<AppState>,
	computer: &Computer,
	settings: &Settings,
	cx: &App,
) -> impl IntoElement + use<> {
	let theme = cx.theme();
	let row = |picture: AnyElement, name: SharedString, says: SharedString, color, first: bool| {
		div()
			.flex()
			.items_center()
			.gap(px(11.))
			.h(px(if first { 42. } else { 43. }))
			.px(px(14.))
			.child(
				div()
					.flex_none()
					.flex()
					.justify_center()
					.w(px(20.))
					.child(picture),
			)
			.child(div().flex_1().min_w_0().truncate().child(name))
			.child(
				div()
					.flex_none()
					.small()
					.tabular()
					.text_color(color)
					.child(says),
			)
	};
	let astreo = row(
		bot("astreo", BotShape::Ball, BotColor::LAVENDER, 18.).into_any_element(),
		"Astreo".into(),
		computer.version.clone().into(),
		theme.text_3,
		true,
	);
	let programs = computer.programs.iter().map(|program| {
		let (says, color) = match &program.trouble {
			None => (
				program.version.clone().unwrap_or_default().into(),
				theme.text_3,
			),
			Some(ProgramTrouble::TooOld { needed }) => {
				(words::needs(needed, cx).into(), theme.warn_ink)
			}
			Some(ProgramTrouble::Broken) => (words::does_not_answer(cx).into(), theme.bad_ink),
		};
		let picture = agent_mark(mark(program.agent), 16., false, cx).into_any_element();
		row(picture, program.agent.program().into(), says, color, false)
	});
	let alone = computer.updates_itself.then(|| {
		let name = words::update_alone(cx);
		form_row(name).child(switch(
			"update-alone",
			name,
			settings.update_alone,
			changes(state, |settings, on| settings.update_alone = on),
		))
	});
	section(words::installed(cx)).child(form_box().row(astreo).rows(programs).rows(alone))
}

fn copies(state: &Entity<AppState>, copies: Copies, cx: &App) -> impl IntoElement + use<> {
	let theme = cx.theme();
	let says = |text: SharedString| {
		div()
			.flex_none()
			.small()
			.tabular()
			.text_color(theme.text_3)
			.child(text)
	};
	let size = |count| says(words::bytes(count, Counted::Disk, cx).into());
	// What does not come back with a task is told before.
	let face = button("delete-copies", words::delete(cx))
		.kind(ButtonKind::Flat)
		.height(26.);
	let delete = menu("confirm-delete-copies", words::delete(cx), face)
		.roomy()
		.width(0.)
		.place(HintSide::Below, HintAlign::Right)
		.item(
			menu_item(
				words::delete_closed(cx),
				sends(state, || Command::DeleteClosedCopies),
			)
			.danger(),
		);
	let closed = div()
		.flex_none()
		.flex()
		.items_center()
		.gap(px(12.))
		.map(|closed| {
			if copies.deleting {
				closed.child(says(words::deleting(cx).into()))
			} else {
				closed
					.child(size(copies.closed))
					.when(copies.closed > 0, |closed| closed.child(delete))
			}
		});
	section(words::copies(cx)).child(
		form_box()
			.row(form_row(words::open_ones(cx)).child(size(copies.open)))
			.row(form_row(words::closed_ones(cx)).child(closed)),
	)
}

fn power(
	state: &Entity<AppState>,
	starts: Option<bool>,
	settings: &Settings,
	cx: &App,
) -> impl IntoElement + use<> {
	let starts = starts.map(|on| {
		let (name, state) = (words::start_with_computer(cx), state.clone());
		form_row(name).child(switch("starts", name, on, move |on, _, cx| {
			state.read(cx).send(Command::StartWithComputer(on));
		}))
	});
	let name = words::keep_awake(cx);
	let awake = form_row(name).child(switch(
		"keep-awake",
		name,
		settings.keep_awake,
		changes(state, |settings, on| settings.keep_awake = on),
	));
	section(words::power(cx)).child(form_box().rows(starts.into_iter().chain([awake])))
}

pub(super) fn settings(state: &Entity<AppState>, cx: &App) -> Vec<SharedString> {
	let state = state.read(cx);
	let computer = &state.computer;
	let mut names = vec![words::installed(cx)];
	// It is this app that opens again, and not the one of the computer in sight.
	if !state.is_device() {
		names.push(words::restart(cx));
	}
	if computer.updates_itself {
		names.push(words::update_alone(cx));
	}
	if computer.copies.is_some() {
		names.push(words::copies(cx));
	}
	if computer.starts.is_some() {
		names.push(words::start_with_computer(cx));
	}
	names.push(words::keep_awake(cx));
	names.into_iter().map(SharedString::from).collect()
}

impl Render for ComputerPage {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme();
		let state = self.state.read(cx);
		let (computer, settings) = (state.computer.clone(), state.settings.clone());
		page(name(state, cx))
			.mark(dot(theme.ok, 8.))
			.when(!state.is_device(), |page| {
				page.action(
					div()
						.relative()
						.mr(px(2.))
						.child(spot(words::restart(cx)).inset(-4.))
						.child(self.restart(cx)),
				)
			})
			.children(
				computer
					.load
					.map(|measured| form_box().row(load(&measured, cx))),
			)
			.child(installed(&self.state, &computer, &settings, cx))
			.children(computer.copies.map(|held| copies(&self.state, held, cx)))
			.child(power(&self.state, computer.starts, &settings, cx))
	}
}
