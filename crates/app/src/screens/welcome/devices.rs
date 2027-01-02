//! Adding another computer: what has to be done in it, and whether it has come.

use std::{f32::consts::PI, rc::Rc, time::Duration};

use astreo_engine::{
	Agent, Command, DeviceId,
	link::{LinkCommand, Linking, Waiting, Way},
};
use astreo_ui::{
	ActiveTheme, ButtonKind, IconName, TextExt, button, edge, icon, icon_button, piece,
};
use gpui::{
	Animation, AnimationExt, AnyElement, App, Bounds, ClipboardItem, Context, Div, Entity,
	EventEmitter, PathBuilder, Pixels, Render, Role, SharedString, Subscription, Task, Window,
	canvas, div, fill, point, prelude::*, px, size, white,
};
use qrcodegen::{QrCode, QrCodeEcc};

use super::{
	motion::arrive,
	steps::{self, Order, arrives, copied_line, mark_tile, spinner},
};
use crate::{
	AppState, Changed,
	look::{agent_name, mark},
	text::{self, devices as words},
};

const COPIED_LASTS: Duration = Duration::from_millis(1600);
const MOVES: Duration = Duration::from_millis(350);
/// The side of the code for a camera.
const SQUARES: f32 = 125.;

/// How the other one comes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum By {
	/// A command in its terminal.
	Mac,
	/// A page that it opens.
	Other,
}

/// What is under the two boxes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Panel {
	Mac,
	Other,
	/// There is no code to give, and why.
	Trouble,
	/// Somebody came with the code, and the person says whether it is theirs.
	Newcomer,
	/// The agents that came with it.
	Agents(usize),
	/// As it was drawn: the app asks it in the device, which is where they are.
	#[cfg(feature = "sample")]
	Asks,
}

impl Panel {
	fn height(panel: Option<Self>) -> f32 {
		match panel {
			None => 0.,
			Some(Self::Mac) => 128.,
			Some(Self::Other) => 172.,
			Some(Self::Trouble | Self::Newcomer) => 76.,
			Some(_) => 92.,
		}
	}
}

/// The two boxes and what opens under them. Nobody can come any more when it goes away.
pub struct AddDevice {
	state: Entity<AppState>,
	/// The one the person chose.
	by: Option<By>,
	joined: Vec<(By, DeviceId)>,
	panel: Option<Panel>,
	/// What the panel was before, and how many times it changed.
	before: Option<Panel>,
	turns: usize,
	/// Which of the addresses of this computer is given.
	way: usize,
	copied: bool,
	forgets: Task<()>,
	_subscriptions: [Subscription; 2],
}

pub struct Joined;

impl EventEmitter<Joined> for AddDevice {}

impl AddDevice {
	pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
		let subscriptions = [
			cx.subscribe(&state, |this, _, event, cx| {
				if matches!(event, Changed::Linking | Changed::Computer) {
					this.follow(cx);
				}
			}),
			cx.on_release(|this, cx| {
				let state = this.state.read(cx);
				if state.linking.is_some() {
					state.send(Command::Link(LinkCommand::Stop));
				}
			}),
		];
		Self {
			state,
			by: None,
			joined: Vec::new(),
			panel: None,
			before: None,
			turns: 0,
			way: 0,
			copied: false,
			forgets: Task::ready(()),
			_subscriptions: subscriptions,
		}
	}

	/// As it was drawn, when one has just come.
	#[cfg(feature = "sample")]
	pub fn drawn(mut self) -> Self {
		self.joined.push((By::Mac, DeviceId(0)));
		self.panel = Some(Panel::Asks);
		self
	}

	pub fn any(&self) -> bool {
		!self.joined.is_empty()
	}

	fn has_joined(&self, by: By) -> bool {
		self.joined.iter().any(|(joined, _)| *joined == by)
	}

	fn linking<'a>(&self, cx: &'a App) -> Option<&'a Linking> {
		self.state.read(cx).linking.as_deref()
	}

	/// What the engine says of the code, or of the device that came.
	fn follow(&mut self, cx: &mut Context<Self>) {
		let Some(by) = self.by else {
			return;
		};
		let (joined, panel) = match self.linking(cx) {
			None | Some(Linking::Opening) => (None, None),
			Some(Linking::Waiting(_)) => match by {
				By::Mac => (None, Some(Panel::Mac)),
				By::Other => (None, Some(Panel::Other)),
			},
			Some(Linking::Asks { .. }) => (None, Some(Panel::Newcomer)),
			Some(Linking::Joined(device)) => (Some(*device), self.agents_of(*device, cx)),
			Some(Linking::Ended(_) | Linking::NoNetwork | Linking::Failed { .. }) => {
				(None, Some(Panel::Trouble))
			}
		};
		if let Some(device) = joined
			&& !self.joined.contains(&(by, device))
		{
			self.joined.push((by, device));
			cx.emit(Joined);
		}
		self.open(panel, cx);
	}

	fn agents_of(&self, device: DeviceId, cx: &App) -> Option<Panel> {
		let devices = &self.state.read(cx).computer.devices;
		let count = devices.iter().find(|it| it.id == device)?.agent_count;
		(count > 0).then_some(Panel::Agents(count))
	}

	fn open(&mut self, panel: Option<Panel>, cx: &mut Context<Self>) {
		if self.panel != panel {
			self.before = std::mem::replace(&mut self.panel, panel);
			self.turns += 1;
			self.copied = false;
		}
		cx.notify();
	}

	fn press(&mut self, by: By, cx: &mut Context<Self>) {
		self.by = Some(by);
		match self.linking(cx) {
			// The same code is good for both.
			Some(Linking::Opening | Linking::Waiting(_) | Linking::Asks { .. }) => self.follow(cx),
			_ => self.wait(cx),
		}
	}

	/// Asks for a new code.
	fn wait(&mut self, cx: &mut Context<Self>) {
		#[cfg(feature = "sample")]
		if crate::chrome::is_drawing(cx) || crate::sampled() {
			return self.state.update(cx, |state, cx| {
				let waiting = astreo_engine::sample::linking(state.now);
				state.apply(astreo_engine::Update::Linking(Some(waiting.into())), cx);
			});
		}
		let words = words::words(text::language(cx));
		let add = LinkCommand::Add(words);
		self.state.read(cx).send(Command::Link(add));
		cx.notify();
	}

	fn way<'a>(&self, waiting: &'a Waiting) -> Option<&'a Way> {
		waiting.ways.get(self.way % waiting.ways.len().max(1))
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

	fn device(&self, by: By, cx: &mut Context<Self>) -> AnyElement {
		let theme = cx.theme();
		let is_awaited = self.by == Some(by)
			&& matches!(
				self.linking(cx),
				Some(Linking::Opening | Linking::Waiting(_) | Linking::Asks { .. })
			);
		let has_joined = self.has_joined(by) && !is_awaited;
		let (drawing, label) = match (by, has_joined) {
			(By::Mac, false) => (IconName::Mac, words::a_mac(cx)),
			(By::Mac, true) => (IconName::Mac, words::your_mac(cx)),
			(By::Other, false) => (IconName::Devices, words::other_device(cx)),
			(By::Other, true) => (IconName::Devices, words::your_device(cx)),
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
		let badge = if has_joined {
			badge
				.bg(theme.ok_soft)
				.text_color(theme.ok_ink)
				.child(icon(IconName::Check).size(14.).stroke(1.8))
		} else if is_awaited {
			badge.child(spinner(("joins", by as usize), cx))
		} else {
			badge
				.bg(theme.fill_2)
				.child(icon(IconName::Plus).size(14.).stroke(1.5))
		};
		let (over, line, accent) = (theme.fill_1, theme.line_3, theme.accent);
		let frame = div()
			.id(("device", by as usize))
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
			.on_click(cx.listener(move |this, _, _, cx| this.press(by, cx)));
		let frame = if has_joined || is_awaited {
			frame.bg(theme.card).shadow(edge(theme.line_2))
		} else {
			frame.hover(move |style| style.bg(over)).child(
				canvas(
					|_, _, _| {},
					move |bounds, _, window, _| dashed(bounds, line, window),
				)
				.absolute()
				.inset_0(),
			)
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
				Panel::Mac => self.command(cx),
				Panel::Other => self.page(cx),
				Panel::Trouble => self.trouble(cx),
				Panel::Newcomer => self.newcomer(cx),
				Panel::Agents(count) => {
					let brought = match count {
						1 => words::brought_one(cx).to_owned(),
						_ => words::brought(count, cx),
					};
					let device = self.joined.last().map(|(_, device)| *device);
					let devices = &self.state.read(cx).computer.devices;
					let device = devices.iter().find(|it| Some(it.id) == device);
					let agents = device.map_or_else(Vec::new, |it| it.agents.clone());
					agents_card(&agents, brought, None, None, cx)
				}
				#[cfg(feature = "sample")]
				Panel::Asks => {
					let seen = [(Agent::Claude, 3), (Agent::Cursor, 2)];
					let buttons = div()
						.flex_none()
						.flex()
						.gap(px(6.))
						.child(
							button("no", words::no(cx))
								.kind(ButtonKind::Bare)
								.height(34.),
						)
						.child(
							button("bring", text::welcome::bring(cx))
								.kind(ButtonKind::Main)
								.height(34.)
								.padding(14.),
						);
					agents_card(
						&seen.map(|(agent, _)| agent),
						words::bring_its_agents(cx),
						seen_agents(&seen, cx),
						Some(buttons),
						cx,
					)
				}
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

	/// The code in another colour, and what goes before it. What goes after is only to be copied.
	fn with_code(line: &str, code: &str, cx: &App) -> Vec<astreo_ui::Piece> {
		let before = line.split_once(code).map_or(line, |(before, _)| before);
		vec![
			piece(before.to_owned()),
			piece(code.to_owned()).color(cx.theme().accent_ink),
		]
	}

	/// This computer may be in several networks, and the other in only one of them.
	fn other_way(&self, waiting: &Waiting, cx: &mut Context<Self>) -> Option<impl IntoElement> {
		(waiting.ways.len() > 1).then(|| {
			icon_button("other-way", IconName::Globe, words::another_network(cx))
				.size(24., 13.)
				.on_click(cx.listener(|this, _, _, cx| {
					this.way += 1;
					this.copied = false;
					cx.notify();
				}))
		})
	}

	fn command(&self, cx: &mut Context<Self>) -> Div {
		let Some(Linking::Waiting(waiting)) = self.linking(cx).cloned() else {
			return div();
		};
		let Some(way) = self.way(&waiting) else {
			return div();
		};
		// Who has to answer is a long key, which is copied and nobody reads.
		let shown = match way.mac.split_once("https://") {
			Some((_, address)) => format!("curl … {address}"),
			None => way.mac.clone(),
		};
		let mut line = vec![piece("$ ").color(cx.theme().text_3)];
		line.extend(Self::with_code(&shown, &waiting.code.to_string(), cx));
		let order = Order {
			title: words::paste_in_mac(cx).into(),
			line,
			copied: self.copied,
			copy: Self::copies(way.mac.clone(), cx),
		};
		let other = self
			.other_way(&waiting, cx)
			.map(|other| div().absolute().top(px(20.)).right(px(22.)).child(other));
		steps::order("copy-mac", order, cx)
			.relative()
			.children(other)
	}

	fn page(&self, cx: &mut Context<Self>) -> Div {
		let Some(Linking::Waiting(waiting)) = self.linking(cx).cloned() else {
			return div();
		};
		let Some(way) = self.way(&waiting) else {
			return div();
		};
		let shown = way.page.strip_prefix("http://").unwrap_or(&way.page);
		let code = waiting.code.to_string();
		// With a bar between them, a browser would send the code where everybody hears it.
		let pieces = Self::with_code(&format!("{shown} {code}"), &code, cx);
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
					.child(squares(&way.page)),
			)
			.child(
				div()
					.flex_1()
					.min_w_0()
					.child(
						div()
							.flex()
							.items_center()
							.justify_between()
							.type_size(15., 21.)
							.weight(550.)
							.child(words::point_the_camera(cx))
							.children(self.other_way(&waiting, cx)),
					)
					.child(copied_line(
						"copy-address",
						pieces,
						self.copied,
						Self::copies(way.invitation.clone(), cx),
						cx,
					)),
			)
	}

	fn newcomer(&self, cx: &mut Context<Self>) -> Div {
		let Some(Linking::Asks { name }) = self.linking(cx) else {
			return div();
		};
		let what = words::wants_in(name, cx);
		let says = |command: LinkCommand| {
			let state = self.state.clone();
			move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
				state.read(cx).send(Command::Link(command.clone()));
			}
		};
		div()
			.flex()
			.items_center()
			.gap(px(18.))
			.px(px(22.))
			.child(
				div()
					.id("newcomer")
					.role(Role::Alert)
					.flex_1()
					.min_w_0()
					.line_clamp(2)
					.type_size(15., 21.)
					.weight(550.)
					.child(what),
			)
			.child(
				div()
					.flex_none()
					.flex()
					.gap(px(6.))
					.child(
						button("not-in", words::no(cx))
							.kind(ButtonKind::Bare)
							.height(34.)
							.on_click(says(LinkCommand::Stop)),
					)
					.child(
						button("let-in", words::let_in(cx))
							.kind(ButtonKind::Main)
							.height(34.)
							.padding(14.)
							.on_click(says(LinkCommand::LetIn)),
					),
			)
	}

	fn trouble(&self, cx: &mut Context<Self>) -> Div {
		let (what, again, detail) = match self.linking(cx) {
			Some(Linking::Ended(end)) => (words::ended(*end, cx), words::another_code(cx), None),
			Some(Linking::NoNetwork) => (words::no_network(cx), words::look_again(cx), None),
			Some(Linking::Failed { detail }) => (
				words::not_open(cx),
				words::look_again(cx),
				Some(detail.clone()),
			),
			_ => return div(),
		};
		div()
			.flex()
			.items_center()
			.gap(px(18.))
			.px(px(22.))
			.child(
				div()
					.flex_1()
					.min_w_0()
					.child(div().type_size(15., 21.).weight(550.).child(what))
					.children(detail.map(|detail| {
						div().truncate().text_color(cx.theme().text_3).child(detail)
					})),
			)
			.child(
				button("again", again)
					.height(34.)
					.padding(14.)
					.on_click(cx.listener(|this, _, _, cx| this.wait(cx))),
			)
	}
}

impl Render for AddDevice {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		div()
			.child(
				div()
					.flex()
					.gap(px(12.))
					.child(self.device(By::Mac, cx))
					.child(self.device(By::Other, cx)),
			)
			.child(self.panel(cx))
	}
}

/// How many agents there are and of which programs, if there are any.
pub fn seen_agents(seen: &[(Agent, usize)], cx: &App) -> Option<String> {
	let count = seen.iter().map(|(_, count)| count).sum();
	match seen {
		[] => None,
		[(one, _)] => Some(words::seen_in_one(count, agent_name(*one), cx)),
		[(one, _), (other, _), ..] => Some(words::seen_agents(
			count,
			agent_name(*one),
			agent_name(*other),
			cx,
		)),
	}
}

/// The programs some agents are of, and what is said or asked of them.
pub fn agents_card(
	agents: &[Agent],
	title: impl Into<SharedString>,
	detail: Option<String>,
	buttons: Option<Div>,
	cx: &App,
) -> Div {
	let theme = cx.theme();
	let card_color = theme.card;
	let tiles = agents.iter().take(2).enumerate().map(|(at, agent)| {
		let tile = mark_tile(mark(*agent), 44., cx);
		if at == 0 {
			return tile;
		}
		div()
			.ml(px(-10.))
			.rounded(px(11.))
			.bg(card_color)
			.shadow(vec![
				gpui::BoxShadow::new(px(0.), px(0.), card_color).spread_radius(px(3.)),
			])
			.child(tile)
	});
	let has_detail = detail.is_some();
	div()
		.flex()
		.items_center()
		.gap(px(18.))
		.px(px(22.))
		.child(div().flex_none().flex().children(tiles))
		.child(
			div()
				.flex_1()
				.min_w_0()
				.child(
					div()
						.type_size(17., 23.)
						.weight(600.)
						.when(has_detail, |title| title.letter_spacing(-0.01))
						.child(title.into()),
				)
				.children(detail.map(|detail| {
					div()
						.mt(px(2.))
						.type_size(14., 20.)
						.text_color(theme.text_2)
						.child(detail)
				})),
		)
		.children(buttons)
}

/// An address as the square code that a camera reads. Capitals take less, and are the same one.
fn qr_code(address: &str) -> Option<QrCode> {
	// What does not fit in one is not an address of a computer.
	QrCode::encode_text(&address.to_uppercase(), QrCodeEcc::Low).ok()
}

fn squares(address: &str) -> impl IntoElement + use<> {
	let code = qr_code(address);
	canvas(
		|_, _, _| {},
		move |bounds, _, window, _| {
			let Some(code) = &code else {
				return;
			};
			let count = code.size();
			// Each one covers whole points of the screen, or there would be lines between them.
			let points = (SQUARES * window.scale_factor() / count as f32).floor();
			let side = points / window.scale_factor();
			let margin = (SQUARES - side * count as f32) / 2.;
			for y in 0..count {
				for x in (0..count).filter(|x| code.get_module(*x, y)) {
					let at = point(px(margin + x as f32 * side), px(margin + y as f32 * side));
					let square = Bounds::new(bounds.origin + at, size(px(side), px(side)));
					window.paint_quad(fill(square, gpui::rgb(0x09090b)));
				}
			}
		},
	)
	.size(px(SQUARES))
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
