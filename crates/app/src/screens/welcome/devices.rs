//! Adding another computer or a phone. Only with the sample: Astreo does not reach other devices
//! yet, so the welcome does not stop here.

use std::{f32::consts::PI, rc::Rc, time::Duration};

use astreo_engine::{Agent, sample};
use astreo_ui::{ActiveTheme, ButtonKind, IconName, TextExt, button, edge, icon, piece};
use gpui::{
	Animation, AnimationExt, AnyElement, App, Bounds, ClipboardItem, Context, Div, EventEmitter,
	PathBuilder, Pixels, Render, Role, Task, Window, canvas, div, fill, point, prelude::*, px,
	size, white,
};

use super::{
	motion::arrive,
	steps::{self, Order, Place, arrives, copied_line, mark_tile, spinner, step, step_button},
};
use crate::{look::mark, text::welcome as text};

/// How long the sample takes to say that a device joined.
const JOINS: Duration = Duration::from_millis(4200);
const COPIED_LASTS: Duration = Duration::from_millis(1600);
const MOVES: Duration = Duration::from_millis(350);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Device {
	Mac,
	Other,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Joining {
	Not,
	Waits,
	Joined,
}

/// What is under the two boxes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Panel {
	Mac,
	Agents,
	Other,
}

impl Panel {
	fn height(panel: Option<Self>) -> f32 {
		match panel {
			None => 0.,
			Some(Self::Agents) => 92.,
			Some(Self::Mac) => 128.,
			Some(Self::Other) => 172.,
		}
	}
}

pub struct Devices {
	mac: Joining,
	other: Joining,
	panel: Option<Panel>,
	/// What the panel was before, and how many times it changed.
	before: Option<Panel>,
	turns: usize,
	brought: bool,
	copied: bool,
	forgets: Task<()>,
	joins: [Task<()>; 2],
}

/// The person goes on to the next step.
pub struct GoOn;

impl EventEmitter<GoOn> for Devices {}

impl Devices {
	/// With `mac`, one has just joined.
	pub fn new(mac: bool) -> Self {
		Self {
			mac: if mac { Joining::Joined } else { Joining::Not },
			other: Joining::Not,
			panel: mac.then_some(Panel::Agents),
			before: None,
			turns: 0,
			brought: false,
			copied: false,
			forgets: Task::ready(()),
			joins: [Task::ready(()), Task::ready(())],
		}
	}

	pub fn any(&self) -> bool {
		[self.mac, self.other].contains(&Joining::Joined)
	}

	fn of(&mut self, device: Device) -> &mut Joining {
		match device {
			Device::Mac => &mut self.mac,
			Device::Other => &mut self.other,
		}
	}

	fn open(&mut self, panel: Option<Panel>, cx: &mut Context<Self>) {
		if self.panel != panel {
			self.before = std::mem::replace(&mut self.panel, panel);
			self.turns += 1;
			self.copied = false;
		}
		cx.notify();
	}

	fn press(&mut self, device: Device, cx: &mut Context<Self>) {
		let (asks, then) = match device {
			Device::Mac => (Panel::Mac, Some(Panel::Agents)),
			Device::Other => (Panel::Other, None),
		};
		match self.of(device) {
			Joining::Joined => self.open(then, cx),
			Joining::Waits => self.open(Some(asks), cx),
			joining => {
				*joining = Joining::Waits;
				self.open(Some(asks), cx);
				self.joins[device as usize] = cx.spawn(async move |this, cx| {
					cx.background_executor().timer(JOINS).await;
					_ = this.update(cx, |this, cx| {
						*this.of(device) = Joining::Joined;
						let panel = if this.panel == Some(asks) {
							then
						} else {
							this.panel
						};
						this.open(panel, cx);
					});
				});
			}
		}
	}

	fn copy(&mut self, line: String, cx: &mut Context<Self>) {
		cx.write_to_clipboard(ClipboardItem::new_string(line));
		self.copied = true;
		self.forgets = cx.spawn(async move |this, cx| {
			cx.background_executor().timer(COPIED_LASTS).await;
			_ = this.update(cx, |this, cx| {
				this.copied = false;
				cx.notify();
			});
		});
		cx.notify();
	}

	fn copies(line: String, cx: &Context<Self>) -> Rc<dyn Fn(&mut Window, &mut App)> {
		let this = cx.entity();
		Rc::new(move |_, cx| this.update(cx, |this, cx| this.copy(line.clone(), cx)))
	}

	fn device(&self, device: Device, cx: &mut Context<Self>) -> AnyElement {
		let theme = cx.theme();
		let (joining, drawing, label) = match (device, self.mac, self.other) {
			(Device::Mac, Joining::Joined, _) => (self.mac, IconName::Mac, text::your_mac(cx)),
			(Device::Mac, ..) => (self.mac, IconName::Mac, text::a_mac(cx)),
			(Device::Other, _, Joining::Joined) => {
				(self.other, IconName::Devices, text::your_device(cx))
			}
			(Device::Other, ..) => (self.other, IconName::Devices, text::other_device(cx)),
		};
		let badge = div()
			.absolute()
			.top(px(12.))
			.right(px(12.))
			.size(px(24.))
			.flex()
			.items_center()
			.justify_center()
			.rounded_full();
		let badge = match joining {
			Joining::Not => badge
				.bg(theme.fill_2)
				.child(icon(IconName::Plus).size(14.).stroke(1.5)),
			Joining::Waits => badge.child(spinner(("joins", device as usize), cx)),
			Joining::Joined => badge
				.bg(theme.ok_soft)
				.text_color(theme.ok_ink)
				.child(icon(IconName::Check).size(14.).stroke(1.8)),
		};
		let (over, line, accent) = (theme.fill_1, theme.line_3, theme.accent);
		let frame = div()
			.id(("device", device as usize))
			.role(Role::Button)
			.aria_label(label)
			.tab_index(0)
			.relative()
			.flex_1()
			.h(px(152.))
			.rounded(px(16.))
			.flex()
			.flex_col()
			.items_center()
			.justify_center()
			.gap(px(12.))
			.focus_visible(move |style| style.shadow(edge(accent)))
			.on_click(cx.listener(move |this, _, _, cx| this.press(device, cx)));
		let frame = if joining == Joining::Not {
			frame.hover(move |style| style.bg(over)).child(
				canvas(
					|_, _, _| {},
					move |bounds, _, window, _| dashed(bounds, line, window),
				)
				.absolute()
				.inset_0(),
			)
		} else {
			frame.bg(theme.card).shadow(edge(theme.line_2))
		};
		frame
			.child(badge)
			.child(icon(drawing).size(46.).stroke(0.85).color(theme.text_2))
			.child(div().type_size(15., 20.).weight(550.).child(label))
			.into_any_element()
	}

	fn panel(&self, cx: &mut Context<Self>) -> AnyElement {
		let panel = self.panel.map(|panel| {
			let inside = match panel {
				Panel::Mac => {
					let line = format!("{}{}", sample::MAC_LINE, sample::MAC_CODE);
					let line_ = vec![
						piece("$ ").color(cx.theme().text_3),
						piece(sample::MAC_LINE),
						piece(sample::MAC_CODE).color(cx.theme().accent_ink),
					];
					let order = Order {
						title: text::paste_in_mac(cx).into(),
						line: line_,
						copied: self.copied,
						copy: Self::copies(line, cx),
					};
					steps::order("copy-mac", order, cx)
				}
				Panel::Agents => self.agents(cx),
				Panel::Other => self.other_device(cx),
			};
			arrives(("inside", self.turns), inside.h_full())
		});
		let (from, to) = (Panel::height(self.before), Panel::height(self.panel));
		let place = |panel: Div, height: f32, gap: f32| panel.h(px(height)).mt(px(gap));
		let gap = |height: f32| if height > 0. { 12. } else { 0. };
		let frame = div()
			.flex_none()
			.rounded(px(16.))
			.overflow_hidden()
			.when(self.panel.is_some(), |frame| {
				let theme = cx.theme();
				frame.bg(theme.card).shadow(edge(theme.line_1))
			})
			.children(panel);
		if self.turns == 0 {
			return place(frame, to, gap(to)).into_any_element();
		}
		frame
			.with_animation(
				("panel", self.turns),
				Animation::new(MOVES).with_easing(arrive),
				move |frame, at| {
					let between = |from: f32, to: f32| from + (to - from) * at;
					place(frame, between(from, to), between(gap(from), gap(to)))
				},
			)
			.into_any_element()
	}

	fn agents(&self, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let card_color = theme.card;
		let quiet = theme.text_2;
		let line = || div().type_size(17., 23.).weight(600.);
		let words = if self.brought {
			div().child(line().child(text::brought(sample::MAC_AGENTS, cx)))
		} else {
			div()
				.child(
					line()
						.letter_spacing(-0.01)
						.child(text::bring_its_agents(cx)),
				)
				.child(
					div()
						.mt(px(2.))
						.type_size(14., 20.)
						.text_color(quiet)
						.child(text::seen_agents(
							sample::MAC_AGENTS,
							"Claude Code",
							"Cursor",
							cx,
						)),
				)
		};
		let buttons = (!self.brought).then(|| {
			div()
				.flex_none()
				.flex()
				.gap(px(6.))
				.child(
					button("no", text::no(cx))
						.kind(ButtonKind::Bare)
						.height(34.)
						.on_click(cx.listener(|this, _, _, cx| this.open(None, cx))),
				)
				.child(
					button("bring", text::bring(cx))
						.kind(ButtonKind::Main)
						.height(34.)
						.padding(14.)
						.on_click(cx.listener(|this, _, _, cx| {
							this.brought = true;
							cx.notify();
						})),
				)
		});
		div()
			.flex()
			.items_center()
			.gap(px(18.))
			.px(px(22.))
			.child(
				div()
					.flex_none()
					.flex()
					.child(mark_tile(mark(Agent::Claude), 44., cx))
					.child(
						div()
							.ml(px(-10.))
							.rounded(px(11.))
							.bg(card_color)
							.shadow(vec![
								gpui::BoxShadow::new(px(0.), px(0.), card_color)
									.spread_radius(px(3.)),
							])
							.child(mark_tile(mark(Agent::Cursor), 44., cx)),
					),
			)
			.child(words.flex_1().min_w_0())
			.children(buttons)
	}

	fn other_device(&self, cx: &mut Context<Self>) -> Div {
		let line = format!("{}{}", sample::ADDRESS, sample::DEVICE_CODE);
		let pieces = vec![
			piece(sample::ADDRESS),
			piece(sample::DEVICE_CODE).color(cx.theme().accent_ink),
		];
		div()
			.flex()
			.items_center()
			.gap(px(22.))
			.px(px(22.))
			.child(
				div()
					.flex_none()
					.p(px(10.))
					.rounded(px(12.))
					.bg(white())
					.child(squares(&sample::DEVICE_SQUARES, 5.)),
			)
			.child(
				div()
					.flex_1()
					.min_w_0()
					.child(
						div()
							.type_size(15., 21.)
							.weight(550.)
							.child(text::point_the_camera(cx)),
					)
					.child(copied_line(
						"copy-address",
						pieces,
						self.copied,
						Self::copies(line, cx),
						cx,
					)),
			)
	}
}

/// The square code a camera reads.
fn squares(rows: &'static [u32; 25], side: f32) -> impl IntoElement {
	let count = rows.len();
	canvas(
		|_, _, _| {},
		move |bounds, _, window, _| {
			for (y, row) in rows.iter().enumerate() {
				for x in (0..count).filter(|x| row >> (count - 1 - x) & 1 == 1) {
					let at = bounds.origin + point(px(x as f32 * side), px(y as f32 * side));
					let square = Bounds::new(at, size(px(side), px(side)));
					window.paint_quad(fill(square, gpui::rgb(0x09090b)));
				}
			}
		},
	)
	.size(px(count as f32 * side))
}

/// A line of dashes along the edge, as many as fit whole, from the first corner on.
fn dashed(bounds: Bounds<Pixels>, color: gpui::Hsla, window: &mut Window) {
	const RADIUS: f32 = 15.5;
	const DASH: f32 = 3.;
	const GAP: f32 = 2.;
	let (width, height) = (
		f32::from(bounds.size.width) - 1.,
		f32::from(bounds.size.height) - 1.,
	);
	let long = 2. * (width + height - 4. * RADIUS) + 2. * PI * RADIUS;
	let gap = long / (long / (DASH + GAP)).round() - DASH;
	let at = |x: f32, y: f32| bounds.origin + point(px(0.5 + x), px(0.5 + y));
	let corner = point(px(RADIUS), px(RADIUS));
	let mut path = PathBuilder::stroke(px(1.)).dash_array(&[px(DASH), px(gap)]);
	path.move_to(at(RADIUS, 0.));
	for (line, arc) in [
		((width - RADIUS, 0.), (width, RADIUS)),
		((width, height - RADIUS), (width - RADIUS, height)),
		((RADIUS, height), (0., height - RADIUS)),
		((0., RADIUS), (RADIUS, 0.)),
	] {
		path.line_to(at(line.0, line.1));
		path.arc_to(corner, px(0.), false, true, at(arc.0, arc.1));
	}
	if let Ok(path) = path.build() {
		window.paint_path(path, color);
	}
}

impl Render for Devices {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let (id, label, kind) = if self.any() {
			("go-on", text::go_on(cx), ButtonKind::Main)
		} else {
			("not-now", text::not_now(cx), ButtonKind::Flat)
		};
		let go_on = step_button(id, label, kind).on_click(cx.listener(|_, _, _, cx| cx.emit(GoOn)));
		let body = div()
			.child(
				div()
					.flex()
					.gap(px(12.))
					.child(self.device(Device::Mac, cx))
					.child(self.device(Device::Other, cx)),
			)
			.child(self.panel(cx));
		// It hangs from a fixed place, so what opens under the boxes does not move them.
		let top = (f32::from(window.viewport_size().height) / 2. - 240.).max(40.);
		step(
			Some(top),
			steps::question(text::add_device(cx), None, cx),
			body,
			steps::foot(Place { at: 3, of: 3 }, go_on, cx),
			cx,
		)
	}
}
