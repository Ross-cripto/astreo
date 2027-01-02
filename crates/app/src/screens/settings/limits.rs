//! How far each account and each task may go, and how many work at once.

use astreo_engine::{
	Agent, BotState, Caps, Command, RecentTask, TasksAtOnce, WeekCaps, places, project::Period,
};
use astreo_ui::{
	ActiveTheme, IconName, TextExt, agent_mark, chart_step, dashes, edge, focus, form_box,
	form_row, hint, icon, spot, switch, tile,
};
use gpui::{
	AnyElement, App, BoxShadow, Context, CursorStyle, Div, DragMoveEvent, ElementId, Empty, Entity,
	Hsla, KeyDownEvent, MouseButton, MouseDownEvent, MouseUpEvent, Render, Rgba, Role,
	SharedString, Stateful, Subscription, Window, accesskit::Toggled, div, pattern_slash,
	prelude::*, px, relative,
};

use super::{MARGIN, WIDTH, changes, page};
use crate::{
	AppState, Changed, look,
	text::{project, settings as words, usage as text},
};

pub(super) const BUILT: bool = true;

const MOST_FAILURES: u8 = 5;
const MOST_AT_ONCE: u8 = 8;
/// What the warning is at least before the stop, in hundredths.
const APART: u8 = 2;
/// The room of the page that is beside each track, and beside the plot of the tasks.
const BESIDE_TRACK: f32 = 146.;
const BESIDE_PLOT: f32 = 50.;
/// From the middle of a label to the middle of the next one.
const LABELS: f32 = 54.;
/// How far from its stick a handle is taken.
const REACH: f32 = 22.;

pub(super) struct LimitsPage {
	state: Entity<AppState>,
	/// How they are while a handle is dragged. What it passes over stops nothing: only where it is
	/// left is kept.
	moving: Option<Caps>,
	/// How far the mouse is from what the handle was at, noted as it is pressed: a drag only begins
	/// once the mouse has moved.
	grab: f32,
	_subscription: Subscription,
}

/// What is dragged, and moved with the keyboard.
#[derive(Clone, Copy, PartialEq)]
enum Handle {
	Warn(Agent),
	Stop(Agent),
	Tokens,
}

/// A handle where it is drawn. Every measure is in pixels of its track.
struct Grip {
	handle: Handle,
	at: f32,
	/// Where the middle of its label is.
	label_at: f32,
	/// How far it is taken at each side of its stick.
	reach: (f32, f32),
	stick: f32,
	icon: Option<IconName>,
	label: String,
	name: SharedString,
	/// Of the label and of the stick.
	inks: (Hsla, Hsla),
	value: f64,
	most: f64,
}

/// The numbers under the recent tasks: how far they go, and how much the cap moves each time.
#[derive(Clone, Copy)]
struct Scale {
	most: f32,
	snap: f32,
}

impl Scale {
	/// With room for the cap to go further than it is.
	fn new(caps: &Caps, recent: &[RecentTask]) -> Self {
		let biggest = recent.iter().map(|task| task.tokens).max().unwrap_or(0) as f32;
		let cap = caps.task_tokens.unwrap_or(0) as f32;
		let most = chart_step(biggest.max(cap * 1.2).max(1e7), 5) * 5.;
		Self {
			most,
			snap: chart_step(most, 20),
		}
	}

	/// The cap at a part of the scale. At its end there is none.
	fn at(self, part: f32) -> Option<u64> {
		let steps = (part * self.most / self.snap).round().max(1.);
		let tokens = steps * self.snap;
		(tokens < self.most).then_some(tokens as u64)
	}

	fn step(self, cap: Option<u64>, by: f32) -> Option<u64> {
		let steps = match cap {
			Some(cap) => cap as f32 / self.snap + by,
			None if by < 0. => self.most / self.snap + by,
			None => return None,
		};
		Some((steps.round().max(1.) * self.snap) as u64)
	}
}

fn warn_at(week: WeekCaps, at: i32) -> WeekCaps {
	let most = i32::from(week.stop - APART);
	WeekCaps {
		warn: at.clamp(1, most) as u8,
		..week
	}
}

/// At 100 it stops when the plan does.
fn stop_at(week: WeekCaps, at: i32) -> WeekCaps {
	let stop = at.clamp(i32::from(APART) + 1, 100) as u8;
	WeekCaps {
		stop,
		warn: week.warn.min(stop - APART),
	}
}

/// Where the dots of some tasks go, each in one of three rows so they are not over each other. They
/// come from the least to the most, in parts of the width.
fn rows_of(parts: &[f32]) -> Vec<usize> {
	const ROOM: f32 = 0.035;
	let mut last = [f32::NEG_INFINITY; 3];
	let row = |part: &f32| {
		let free = last.iter().position(|last| part - last >= ROOM);
		let row = free.unwrap_or_else(|| {
			let least = last.iter().copied().fold(f32::INFINITY, f32::min);
			last.iter().position(|last| *last == least).unwrap_or(0)
		});
		last[row] = *part;
		row
	};
	parts.iter().map(row).collect()
}

/// What `filter: brightness()` does.
fn brighter(color: Hsla) -> Hsla {
	let Rgba { r, g, b, a } = color.into();
	let more = |part: f32| (part * 1.25).min(1.);
	Rgba {
		r: more(r),
		g: more(g),
		b: more(b),
		a,
	}
	.into()
}

impl LimitsPage {
	pub(super) fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
		// The recent tasks come with it, whatever the period is.
		state.read(cx).send(Command::OpenUsage(Period::Week));
		let subscription = cx.subscribe(&state, |this, _, event, cx| match event {
			Changed::Settings => {
				if !cx.has_active_drag() {
					this.moving = None;
				}
				cx.notify();
			}
			Changed::Usage | Changed::Computer | Changed::World => cx.notify(),
			_ => {}
		});
		Self {
			state,
			moving: None,
			grab: 0.,
			_subscription: subscription,
		}
	}

	fn caps<'a>(&'a self, cx: &'a App) -> &'a Caps {
		let kept = &self.state.read(cx).settings.caps;
		self.moving.as_ref().unwrap_or(kept)
	}

	fn recent(&self, cx: &App) -> Vec<RecentTask> {
		let usage = self.state.read(cx).usage(Period::Week);
		usage.map_or_else(Vec::new, |usage| usage.recent.clone())
	}

	/// It does not change while the cap is dragged over it.
	fn scale(&self, cx: &App) -> Scale {
		Scale::new(&self.state.read(cx).settings.caps, &self.recent(cx))
	}

	/// Puts what is dragged at a part of its track.
	fn drag(&mut self, handle: Handle, part: f32, cx: &mut Context<Self>) {
		let (scale, mut caps) = (self.scale(cx), self.caps(cx).clone());
		let hundredths = (part * 100.).round() as i32;
		match handle {
			Handle::Warn(agent) => caps.set_week(agent, warn_at(caps.week(agent), hundredths)),
			Handle::Stop(agent) => caps.set_week(agent, stop_at(caps.week(agent), hundredths)),
			Handle::Tokens => caps.task_tokens = scale.at(part),
		}
		self.moving = Some(caps);
		cx.notify();
	}

	fn drop(&mut self, cx: &mut Context<Self>) {
		let Some(caps) = &self.moving else {
			return;
		};
		let state = self.state.read(cx);
		if state.settings.caps == *caps {
			self.moving = None;
			cx.notify();
		} else {
			state.change_settings(|settings| settings.caps = caps.clone());
		}
	}

	fn key_down(&mut self, handle: Handle, event: &KeyDownEvent, cx: &mut Context<Self>) {
		enum Move {
			By(i32),
			First,
			Last,
		}
		let to = match event.keystroke.key.as_str() {
			"left" | "down" => Move::By(-1),
			"right" | "up" => Move::By(1),
			"pagedown" => Move::By(-10),
			"pageup" => Move::By(10),
			"home" => Move::First,
			"end" => Move::Last,
			_ => return,
		};
		cx.stop_propagation();
		let hundredths = |from: u8| match to {
			Move::By(by) => i32::from(from) + by,
			Move::First => 0,
			Move::Last => 100,
		};
		let mut caps = self.caps(cx).clone();
		match handle {
			Handle::Warn(agent) => {
				let week = caps.week(agent);
				caps.set_week(agent, warn_at(week, hundredths(week.warn)));
			}
			Handle::Stop(agent) => {
				let week = caps.week(agent);
				caps.set_week(agent, stop_at(week, hundredths(week.stop)));
			}
			Handle::Tokens => {
				let scale = Scale::new(&caps, &self.recent(cx));
				caps.task_tokens = match to {
					Move::By(by) => scale.step(caps.task_tokens, by as f32),
					Move::First => scale.at(0.),
					Move::Last => None,
				};
			}
		}
		// The next key can come before the engine has answered to this one.
		self.moving = Some(caps);
		self.drop(cx);
		cx.notify();
	}

	fn grip(&self, grip: Grip, window: &mut Window, cx: &mut Context<Self>) -> Div {
		const GRIP: &str = "grip";
		let theme = cx.theme();
		let handle = grip.handle;
		let id: ElementId = match handle {
			Handle::Warn(agent) => ("warns", agent as usize).into(),
			Handle::Stop(agent) => ("stops", agent as usize).into(),
			Handle::Tokens => "tokens".into(),
		};
		let keyboard = window.use_keyed_state(id.clone(), cx, |_, cx| cx.focus_handle());
		let keyboard = keyboard.read(cx).clone();
		let is_lit = keyboard.is_focused(window) && window.last_input_was_keyboard();
		let (ink, color) = grip.inks;
		let (left, right) = grip.reach;
		let label = div()
			.flex_none()
			.flex()
			.items_center()
			.gap(px(4.))
			.h(px(20.))
			.px(px(5.))
			.rounded(px(6.))
			.small()
			.weight(500.)
			.tabular()
			.whitespace_nowrap()
			.text_color(ink)
			.when(is_lit, |label| label.shadow(focus(theme.accent)))
			.children(grip.icon.map(|drawing| icon(drawing).size(11.).color(ink)))
			.child(grip.label.clone());
		// What is around it is of the card, as if it was cut.
		let around = BoxShadow::new(px(0.), px(0.), theme.card).spread_radius(px(2.));
		let stick = div()
			.absolute()
			.top(px(28.))
			.left(px(left - 2.))
			.w(px(4.))
			.h(px(grip.stick))
			.rounded(px(2.))
			.bg(if is_lit { brighter(color) } else { color })
			.group_hover(GRIP, move |style| style.bg(brighter(color)))
			.shadow(vec![around]);
		let slider = div()
			.id(id.clone())
			.role(Role::Slider)
			.aria_label(grip.name)
			.aria_value(grip.label)
			.aria_numeric_value(grip.value)
			.aria_min_numeric_value(0.)
			.aria_max_numeric_value(grip.most)
			.track_focus(&keyboard)
			.tab_index(0)
			.debug_selector(|| format!("{id}"))
			.group(GRIP)
			.w(px(left + right))
			.h(px(grip.stick + 34.))
			.cursor(CursorStyle::ResizeLeftRight)
			.on_key_down(cx.listener(move |this, event, _, cx| this.key_down(handle, event, cx)))
			.on_mouse_down(
				MouseButton::Left,
				cx.listener(move |this, event: &MouseDownEvent, _, _| {
					this.grab = f32::from(event.position.x) - grip.at;
				}),
			)
			.on_drag(handle, |_, _, _, cx| cx.new(|_| Empty))
			.child(
				div()
					.absolute()
					.top_0()
					.left(px(left + grip.label_at - grip.at))
					.w_0()
					.flex()
					.justify_center()
					.child(label),
			)
			.child(stick);
		let says = match handle {
			Handle::Warn(_) => text::warns(cx),
			_ => text::stops(cx),
		};
		div()
			.absolute()
			.top(px(-30.))
			.left(px(grip.at - left))
			.child(hint((id, "hint"), says).child(slider))
	}

	/// The place of some handles, which drag over it.
	fn track(&self, is_mine: impl Fn(Handle) -> bool + 'static, cx: &mut Context<Self>) -> Div {
		div().relative().on_drag_move(cx.listener(
			move |this, event: &DragMoveEvent<Handle>, window, cx| {
				let handle = *event.drag(cx);
				if !is_mine(handle) {
					return;
				}
				cx.set_active_drag_cursor_style(CursorStyle::ResizeLeftRight, window);
				let at = f32::from(event.event.position.x) - this.grab;
				let part = (at / f32::from(event.bounds.size.width)).clamp(0., 1.);
				this.drag(handle, part, cx);
			},
		))
	}

	fn week(
		&self,
		agent: Agent,
		width: f32,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> impl IntoElement + Styled + use<> {
		let WeekCaps { warn, stop } = self.caps(cx).week(agent);
		let state = self.state.read(cx);
		let account = state.accounts.iter().find(|it| it.agent == agent);
		let used = account
			.and_then(|account| account.quota.week)
			.map(|week| week.used);
		let theme = cx.theme();
		let at = |hundredths: u8| width * f32::from(hundredths) / 100.;
		let (warn_x, stop_x) = (at(warn), at(stop));
		let gap = stop_x - warn_x;
		// Near each other, their labels go apart, and not out of the box.
		let out = (LABELS - gap).max(0.) / 2.;
		let stop_label = (stop_x + out).min(width);
		let warn_label = (warn_x - out).min(stop_label - LABELS);
		let inner = REACH.min(gap / 2.);
		let name = look::agent_name(agent);
		let warns = Grip {
			handle: Handle::Warn(agent),
			at: warn_x,
			label_at: warn_label,
			reach: (REACH, inner),
			stick: 30.,
			icon: Some(IconName::Bell),
			label: text::percent(warn.into(), cx),
			name: text::warns_of(name, cx).into(),
			inks: (theme.warn_ink, theme.warn),
			value: warn.into(),
			most: 100.,
		};
		let stops = Grip {
			handle: Handle::Stop(agent),
			at: stop_x,
			label_at: stop_label,
			reach: (inner, REACH),
			stick: 30.,
			icon: Some(IconName::Pause),
			label: text::percent(stop.into(), cx),
			name: text::stops_of(name, cx).into(),
			inks: (theme.bad_ink, theme.bad),
			value: stop.into(),
			most: 100.,
		};
		let zone = |from: f32, to: f32| {
			div()
				.absolute()
				.top_0()
				.bottom_0()
				.left(px(from))
				.w(px(to - from))
				.when(to >= width, |zone| zone.rounded_r(px(6.)))
		};
		let spent = used.map(|used| {
			let (percent, is_new) = (text::percent(used, cx), used < 1.);
			div()
				.id(("spent", agent as usize))
				.role(Role::Meter)
				.aria_label(text::spent_this_week(&percent, cx))
				.absolute()
				.top_0()
				.bottom_0()
				.left_0()
				.w(relative(used.clamp(0., 100.) / 100.))
				.pl(px(10.))
				.flex()
				.items_center()
				.small()
				.weight(500.)
				.tabular()
				.whitespace_nowrap()
				.map(|piece| match is_new {
					true => piece.text_color(theme.text_3),
					false => piece
						.rounded_l(px(6.))
						.rounded_r(px(if used >= 100. { 6. } else { 2. }))
						.bg(theme.fill_3)
						.shadow(edge(theme.fill_3)),
				})
				.child(percent)
		});
		// The pattern measures in pixels of the screen.
		let wide = 4. * window.scale_factor();
		let stripes = pattern_slash(theme.bad_soft, wide, wide);
		let scale = div()
			.absolute()
			.inset_0()
			.rounded(px(6.))
			.overflow_hidden()
			.bg(theme.fill_2)
			.child(zone(warn_x, stop_x).bg(theme.warn_soft))
			.when(stop < 100, |scale| {
				scale
					.child(zone(stop_x, width).bg(theme.card))
					.child(zone(stop_x, width).bg(stripes))
			})
			.children(spent);
		let mine =
			move |handle| matches!(handle, Handle::Warn(it) | Handle::Stop(it) if it == agent);
		let mark = agent_mark(look::mark(agent), 16., false, cx);
		div()
			.flex_none()
			.flex()
			.items_end()
			.gap(px(18.))
			.h(px(84.))
			.pl(px(14.))
			.pr(px(30.))
			.pb(px(20.))
			.child(
				div()
					.flex_none()
					.flex()
					.items_center()
					.gap(px(9.))
					.w(px(84.))
					.h(px(26.))
					.child(mark)
					.child(name),
			)
			.child(
				self.track(mine, cx)
					.flex_none()
					.w(px(width))
					.h(px(26.))
					.child(scale)
					.child(self.grip(warns, window, cx))
					.child(self.grip(stops, window, cx)),
			)
	}

	fn tasks(&self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
		let (scale, cap) = (self.scale(cx), self.caps(cx).task_tokens);
		let mut recent = self.recent(cx);
		recent.sort_by_key(|task| task.tokens);
		let theme = cx.theme();
		let part = |tokens: u64| tokens as f32 / scale.most;
		let parts: Vec<_> = recent.iter().map(|task| part(task.tokens)).collect();
		let rows = rows_of(&parts);
		let dots = recent.into_iter().zip(parts).zip(rows);
		let dots: Vec<_> = dots
			.map(|((task, part), row)| {
				let is_past = cap.is_some_and(|cap| task.tokens >= cap);
				let ring = BoxShadow::new(px(0.), px(0.), theme.line_3).spread_radius(px(3.));
				let dot = div()
					.id(("dot", task.task.0 as usize))
					.size(px(11.))
					.rounded_full()
					.bg(if is_past { theme.bad } else { theme.text_2 })
					.hover(|style| style.shadow(vec![ring]));
				let tokens = text::count(task.tokens, cx);
				div()
					.absolute()
					.left(relative(part))
					.ml(px(-5.))
					.bottom(px(5. + 15. * row as f32))
					.child(
						hint(("task", task.task.0 as usize), task.title)
							.note(tokens)
							.child(dot),
					)
			})
			.collect();
		let at = cap.map_or(width, |cap| width * part(cap));
		let zone = cap.map(|_| {
			div()
				.absolute()
				.top_0()
				.bottom_0()
				.left(px(at))
				.right_0()
				.rounded_tr(px(6.))
				.bg(theme.bad_line)
		});
		let stops = Grip {
			handle: Handle::Tokens,
			at,
			// Its words are longer than the room at the end.
			label_at: if cap.is_some() { at } else { at - 6. },
			reach: (REACH, REACH),
			stick: 62.,
			icon: cap.map(|_| IconName::Pause),
			label: match cap {
				Some(cap) => project::round_tokens(cap as f32, cx),
				None => text::no_cap(cx).to_owned(),
			},
			name: text::task_stops(cx).into(),
			inks: match cap {
				Some(_) => (theme.bad_ink, theme.bad),
				None => (theme.text_2, theme.text_3),
			},
			value: cap.map_or(scale.most.into(), |cap| cap as f64),
			most: scale.most.into(),
		};
		let names = (0..=5_u8).map(|step| {
			let name = match step {
				0 => "0".to_owned(),
				_ => project::round_tokens(scale.most / 5. * f32::from(step), cx),
			};
			let place = div()
				.absolute()
				.top_0()
				.left(relative(f32::from(step) / 5.))
				.w_0()
				.flex();
			match step {
				0 => place.justify_start(),
				5 => place.justify_end(),
				_ => place.justify_center(),
			}
			.child(div().flex_none().child(name))
		});
		let names = div()
			.relative()
			.h(px(16.))
			.mt(px(6.))
			.type_size(12., 16.)
			.tabular()
			.whitespace_nowrap()
			.text_color(theme.text_3)
			.children(names);
		div()
			.flex_none()
			.pt(px(38.))
			.pr(px(30.))
			.pb(px(12.))
			.pl(px(20.))
			.child(
				self.track(|handle| handle == Handle::Tokens, cx)
					.h(px(63.))
					.border_b_1()
					.border_color(cx.theme().line_3)
					.children(dots)
					.children(zone)
					.child(self.grip(stops, window, cx)),
			)
			.child(names)
	}

	fn failures(&self, cx: &App) -> Div {
		let theme = cx.theme();
		let chosen = self.caps(cx).same_failure;
		let buttons = (1..=MOST_FAILURES).map(|times| {
			const TIMES: &str = "times";
			let is_in = chosen.is_some_and(|most| times <= most);
			// Once more on the one it is at takes the cap out.
			let next = (chosen != Some(times)).then_some(times);
			let choose = changes(&self.state, |settings, most| {
				settings.caps.same_failure = most;
			});
			let (fill, ink) = if is_in {
				(theme.bad_word, theme.text_1)
			} else {
				(gpui::transparent_black(), theme.text_3)
			};
			div()
				.id(("times", usize::from(times)))
				.role(Role::Button)
				.aria_label(text::times(times.into(), cx))
				.aria_toggled(toggled(is_in))
				.tab_index(0)
				.group(TIMES)
				.flex()
				.items_center()
				.justify_center()
				.size(px(28.))
				.rounded_full()
				.focus_visible(|style| style.shadow(focus(theme.accent)))
				.child(
					div()
						.flex()
						.items_center()
						.justify_center()
						.size(px(20.))
						.rounded_full()
						.bg(fill)
						.when(!is_in, |ring| ring.shadow(edge(theme.line_2)))
						.group_hover(TIMES, |style| style.shadow(edge(theme.text_3)))
						.child(icon(IconName::Close).size(10.).color(ink)),
				)
				.on_click(move |_, window, cx| choose(next, window, cx))
		});
		let none = chosen.is_none().then(|| {
			div()
				.mr(px(8.))
				.text_color(theme.text_3)
				.child(text::no_cap(cx))
		});
		div()
			.flex_none()
			.flex()
			.items_center()
			.h(px(47.))
			.pl(px(14.))
			.pr(px(10.))
			.relative()
			.child(spot(text::same_failure(cx)))
			.child(
				div()
					.flex_1()
					.min_w_0()
					.truncate()
					.child(text::same_failure(cx)),
			)
			.children(none)
			.child(
				div()
					.id("failures")
					.role(Role::Group)
					.aria_label(text::same_failure(cx))
					.flex()
					.children(buttons),
			)
	}

	/// The projects of the tasks that have a place now.
	fn working_tasks(&self, cx: &App) -> Vec<Occupant> {
		let state = self.state.read(cx);
		let running = places(&state.world, state.settings.tasks_at_once).running;
		let tasks = state
			.world
			.tasks()
			.filter(|task| running.contains(&task.id));
		let tasks = tasks.filter_map(|task| {
			let project = state.world.project(task.project)?;
			Some(Occupant {
				name: task.title.clone().into(),
				look: tile(look::tile(project.look), 20.).into_any_element(),
			})
		});
		tasks.collect()
	}

	fn working_bots(&self, cx: &App) -> Vec<Occupant> {
		let bots = self.state.read(cx).world.bots.iter();
		let mut working: Vec<_> = bots.filter(|bot| bot.state == BotState::Working).collect();
		working.sort_by_key(|bot| std::cmp::Reverse(bot.changed_at));
		let shown = working.into_iter().map(|bot| Occupant {
			name: bot.name.clone().into(),
			look: look::bot(bot, 20., true).into_any_element(),
		});
		shown.collect()
	}
}

/// Who has one of the places now.
struct Occupant {
	name: SharedString,
	look: AnyElement,
}

fn toggled(on: bool) -> Toggled {
	if on { Toggled::True } else { Toggled::False }
}

/// A group under its name, with what it is at the other end.
fn group(name: &'static str, note: Option<String>, body: impl IntoElement, cx: &App) -> Div {
	div()
		.flex_none()
		.child(
			div()
				.relative()
				.flex()
				.items_center()
				.min_h(px(18.))
				.mx(px(2.))
				.mb(px(7.))
				.child(spot(name).inset(-4.))
				.child(div().type_size(13., 16.).weight(600.).child(name))
				.children(note.map(|note| {
					div()
						.ml_auto()
						.small()
						.tabular()
						.text_color(cx.theme().text_2)
						.child(note)
				})),
		)
		.child(body)
}

/// How many work at once, each with its place, and who has them now.
fn at_once(
	name: &'static str,
	most: u8,
	occupants: Vec<Occupant>,
	choose: impl Fn(u8, &mut Window, &mut App) + 'static,
	cx: &App,
) -> Div {
	let theme = cx.theme();
	let choose = std::rc::Rc::new(choose);
	let mut occupants = occupants.into_iter();
	let places = (1..=MOST_AT_ONCE).map(|count| {
		let is_in = count <= most;
		let choose = choose.clone();
		let place = |place: Stateful<Div>| {
			place
				.role(Role::Button)
				.aria_label(text::at_once(count.into(), cx))
				.aria_toggled(toggled(is_in))
				.tab_index(0)
				.relative()
				.flex_none()
				.flex()
				.items_center()
				.justify_center()
				.size(px(32.))
				.rounded(px(9.))
				.map(|place| match is_in {
					true => place.bg(theme.fill_2).shadow(edge(theme.line_3)),
					false => place
						.opacity(0.55)
						.child(div().absolute().inset_0().child(dashes(9., theme.line_2))),
				})
				.hover(|style| style.opacity(1.).shadow(edge(theme.text_3)))
				.focus_visible(|style| style.opacity(1.).shadow(focus(theme.accent)))
				.on_click(move |_, window, cx| choose(count, window, cx))
		};
		let place = place(div().id((name, usize::from(count))));
		match occupants.next().filter(|_| is_in) {
			Some(Occupant { name: who, look }) => hint((name, 100 + usize::from(count)), who)
				.child(place.child(look))
				.into_any_element(),
			None => place.into_any_element(),
		}
	});
	let places: Vec<_> = places.collect();
	let places = div()
		.id(name)
		.role(Role::Group)
		.aria_label(name)
		.flex()
		.justify_between()
		// In a narrow window they come closer, always in one line.
		.max_w(px(340.))
		.p(px(14.))
		.children(places);
	group(name, Some(most.to_string()), form_box().row(places), cx)
		.flex_1()
		.min_w_0()
}

/// A box as `form_box`, which lets out what is over its edge: the labels and the hints.
fn open_box(cx: &App) -> Div {
	let theme = cx.theme();
	div()
		.flex()
		.flex_col()
		.rounded(px(10.))
		.bg(theme.card)
		.shadow(edge(theme.line_1))
}

pub(super) fn settings(state: &Entity<AppState>, cx: &App) -> Vec<SharedString> {
	let state = state.read(cx);
	let mut names = Vec::new();
	if !agents(state).is_empty() {
		names.extend([text::the_week(cx), text::goes_on(cx)]);
	}
	names.extend([
		text::each_task(cx),
		text::same_failure(cx),
		text::tasks_at_once(cx),
	]);
	if !state.world.bots.is_empty() {
		names.push(text::bots_at_once(cx));
	}
	names.into_iter().map(Into::into).collect()
}

/// The installed ones that have an account with a week.
fn agents(state: &AppState) -> Vec<Agent> {
	let programs = state.computer.programs.iter().map(|program| program.agent);
	programs.filter(|agent| *agent != Agent::Cursor).collect()
}

impl Render for LimitsPage {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let dialog = (window.viewport_size().width - px(MARGIN * 2.)).min(px(WIDTH));
		// Without the menu and the margins of the page.
		let width = f32::from(dialog) - 220. - 88.;
		let line = cx.theme().line_1;
		let weeks: Vec<_> = agents(self.state.read(cx))
			.into_iter()
			.enumerate()
			.map(|(ix, agent)| {
				self.week(agent, width - BESIDE_TRACK, window, cx)
					.when(ix > 0, |row| row.border_t_1().border_color(line))
			})
			.collect();
		let caps = self.caps(cx).clone();
		let week = (!weeks.is_empty()).then(|| {
			let name = text::goes_on(cx);
			let goes_on = changes(&self.state, |settings, on| settings.caps.goes_on = on);
			let goes_on = switch("goes-on", name, caps.goes_on, goes_on);
			let row = form_row(name)
				.border_t_1()
				.border_color(line)
				.child(goes_on);
			let weeks = open_box(cx).children(weeks).child(row);
			group(text::the_week(cx), None, weeks, cx)
		});
		let tasks = open_box(cx)
			.child(self.tasks(width - BESIDE_PLOT, window, cx))
			.child(self.failures(cx).border_t_1().border_color(line));
		let state = self.state.read(cx);
		let TasksAtOnce(most) = state.settings.tasks_at_once;
		let has_bots = !state.world.bots.is_empty();
		let places = div()
			.flex_none()
			.flex()
			.gap(px(16.))
			.child(at_once(
				text::tasks_at_once(cx),
				most,
				self.working_tasks(cx),
				changes(&self.state, |settings, most| {
					settings.tasks_at_once = TasksAtOnce(most);
				}),
				cx,
			))
			.children(has_bots.then(|| {
				let choose = changes(&self.state, |settings, most| {
					settings.caps.bots_at_once = most;
				});
				let working = self.working_bots(cx);
				at_once(
					text::bots_at_once(cx),
					caps.bots_at_once,
					working,
					choose,
					cx,
				)
			}));
		div()
			// Wherever it is left.
			.on_mouse_up(
				MouseButton::Left,
				cx.listener(|this, _: &MouseUpEvent, _, cx| this.drop(cx)),
			)
			.on_mouse_up_out(
				MouseButton::Left,
				cx.listener(|this, _: &MouseUpEvent, _, cx| this.drop(cx)),
			)
			.child(
				page(words::limits(cx))
					.children(week)
					.child(group(text::each_task(cx), None, tasks, cx))
					.child(places),
			)
	}
}

#[cfg(test)]
mod tests {
	use std::time::{Duration, Instant, SystemTime};

	use astreo_engine::{Engine, sample};
	use gpui::{Modifiers, Pixels, Point, TestAppContext, VisualTestContext, point, size};

	use super::*;
	use crate::{Layer, SettingsPage, Workspace};

	fn open(cx: &mut TestAppContext) -> (Entity<AppState>, &mut VisualTestContext) {
		// The engine answers from its own thread.
		cx.executor().allow_parking();
		let state = cx.update(|cx| {
			crate::prepare(cx);
			let started = Engine::start(sample::data(SystemTime::now()));
			crate::start(started, cx)
		});
		let (_, cx) = cx.add_window_view(|window, cx| Workspace::new(state.clone(), window, cx));
		cx.simulate_resize(size(px(1440.), px(900.)));
		until(cx, |cx| {
			state.read_with(cx, |state, _| !state.accounts.is_empty())
		});
		let page = Layer::Settings(SettingsPage::Limits);
		state.update(cx, |state, cx| state.show_layer(Some(page), cx));
		until(cx, |cx| {
			state.read_with(cx, |state, _| state.usage(Period::Week).is_some())
		});
		(state, cx)
	}

	fn until(cx: &mut VisualTestContext, is_so: impl Fn(&mut VisualTestContext) -> bool) {
		let start = Instant::now();
		loop {
			cx.run_until_parked();
			if is_so(cx) {
				return;
			}
			let waited = start.elapsed();
			assert!(waited < Duration::from_secs(5), "it never happened");
			std::thread::sleep(Duration::from_millis(2));
		}
	}

	/// On the label of a handle, over its stick.
	fn handle(id: &'static str, cx: &mut VisualTestContext) -> Point<Pixels> {
		let bounds = cx.debug_bounds(id).expect("the handle is drawn");
		point(bounds.center().x, bounds.top() + px(10.))
	}

	fn drag(from: Point<Pixels>, by: f32, cx: &mut VisualTestContext) {
		let none = Modifiers::none();
		cx.simulate_mouse_down(from, MouseButton::Left, none);
		for part in [0.2, 0.6, 1.] {
			let at = point(from.x + px(by * part), from.y);
			cx.simulate_mouse_move(at, MouseButton::Left, none);
		}
	}

	fn release(at: Point<Pixels>, cx: &mut VisualTestContext) {
		cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
	}

	#[gpui::test]
	fn what_a_handle_passes_over_is_not_kept_and_where_it_is_left_is(cx: &mut TestAppContext) {
		let (state, cx) = open(cx);
		let week = |cx: &mut VisualTestContext| {
			state.read_with(cx, |state, _| state.settings.caps.week(Agent::Claude))
		};
		// A hundredth of the track, in this window.
		let hundredth = (732. - BESIDE_TRACK) / 100.;
		let from = handle("stops-0", cx);
		drag(from, -45. * hundredth, cx);
		cx.run_until_parked();
		assert_eq!(week(cx), WeekCaps { warn: 80, stop: 95 });
		release(point(from.x - px(45. * hundredth), from.y), cx);
		until(cx, |cx| week(cx) == WeekCaps { warn: 48, stop: 50 });
		// Out of the window it goes as far as there is.
		let from = handle("stops-0", cx);
		drag(from, 2000., cx);
		release(point(from.x + px(2000.), from.y), cx);
		until(cx, |cx| {
			week(cx)
				== WeekCaps {
					warn: 48,
					stop: 100,
				}
		});
	}

	#[gpui::test]
	fn the_keyboard_moves_what_it_is_on(cx: &mut TestAppContext) {
		let (state, cx) = open(cx);
		let caps = |cx: &mut VisualTestContext| {
			state.read_with(cx, |state, _| state.settings.caps.clone())
		};
		let at = handle("warns-0", cx);
		cx.simulate_click(at, Modifiers::none());
		// Faster than the engine answers.
		cx.simulate_keystrokes("left left left pagedown");
		until(cx, |cx| caps(cx).week(Agent::Claude).warn == 67);
		let at = handle("tokens", cx);
		cx.simulate_click(at, Modifiers::none());
		cx.simulate_keystrokes("right");
		until(cx, |cx| caps(cx).task_tokens == Some(5_500_000));
		cx.simulate_keystrokes("end");
		until(cx, |cx| caps(cx).task_tokens.is_none());
		// The first step back is under all it can be.
		cx.simulate_keystrokes("left");
		until(cx, |cx| caps(cx).task_tokens == Some(9_500_000));
		assert_eq!(caps(cx).week(Agent::Codex), WeekCaps { warn: 80, stop: 95 });
	}

	#[test]
	fn the_warning_is_always_before_the_stop() {
		let week = WeekCaps { warn: 80, stop: 95 };
		assert_eq!(warn_at(week, 99), WeekCaps { warn: 93, stop: 95 });
		assert_eq!(warn_at(week, -4), WeekCaps { warn: 1, stop: 95 });
		assert_eq!(stop_at(week, 60), WeekCaps { warn: 58, stop: 60 });
		assert_eq!(stop_at(week, 0), WeekCaps { warn: 1, stop: 3 });
		assert_eq!(
			stop_at(week, 130),
			WeekCaps {
				warn: 80,
				stop: 100
			}
		);
	}

	#[test]
	fn the_cap_of_a_task_goes_by_round_steps_and_ends_with_none() {
		let caps = Caps::default();
		let scale = Scale::new(&caps, &[]);
		assert_eq!(scale.most, 1e7);
		assert_eq!(scale.at(0.), Some(500_000));
		assert_eq!(scale.at(0.52), Some(5_000_000));
		assert_eq!(scale.at(1.), None);
		assert_eq!(scale.step(Some(5_000_000), 1.), Some(5_500_000));
		assert_eq!(scale.step(Some(500_000), -1.), Some(500_000));
		assert_eq!(scale.step(None, 1.), None);
		assert_eq!(scale.step(None, -1.), Some(9_500_000));
		// There is always somewhere further to take it.
		let mut far = caps.clone();
		far.task_tokens = Some(9_500_000);
		assert!(Scale::new(&far, &[]).most > 1e7);
	}

	#[test]
	fn dots_that_are_close_go_in_other_rows() {
		assert_eq!(rows_of(&[0.05, 0.07, 0.08, 0.09, 0.4]), [0, 1, 2, 0, 0]);
		assert_eq!(rows_of(&[0.1, 0.1, 0.1, 0.1]), [0, 1, 2, 0]);
	}
}
