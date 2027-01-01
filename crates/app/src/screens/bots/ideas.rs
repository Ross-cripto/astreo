//! What a bot could do, for who has none yet: four of them side by side and one more that is
//! whatever the person says.

use std::time::{Duration, Instant};

use astreo_engine::{BotShape, bots::Face};
use astreo_ui::{ActiveTheme, BotColor, IconName, TextExt, bot, curve, icon};
use gpui::{
	AnyElement, App, Context, Entity, FocusHandle, Render, Role, SharedString, Window, div,
	prelude::*, px,
};

use crate::{AppState, look, text::bots as text};

pub struct Ideas {
	state: Entity<AppState>,
	opened: Instant,
	/// The one the pointer or the keyboard is on. It stays when they leave.
	chosen: usize,
	before: Option<usize>,
	chosen_at: Instant,
	focus: [FocusHandle; COUNT],
}

const COUNT: usize = 5;
/// The side of a bot, and of the chosen one, which also rises.
const ART: f32 = 120.;
const CHOSEN: f32 = 1.07;
const RISE: f32 = 10.;

const FACES: [Face; COUNT - 1] = [
	Face {
		shape: BotShape::Hexagon,
		color: 0xee5f9f,
	},
	Face {
		shape: BotShape::Peak,
		color: 0xe3ab2f,
	},
	Face {
		shape: BotShape::Cloud,
		color: 0xbb5fd6,
	},
	Face {
		shape: BotShape::Drop,
		color: 0x38a3ea,
	},
];
/// The widest each can look to a side without an eye leaving its body.
const LEFT: [f32; COUNT - 1] = [-1.6, -1.6, -4.3, -4.3];
const RIGHT: [f32; COUNT - 1] = [1.6, 0.9, 1.6, 1.6];

struct Idea {
	name: &'static str,
	/// What the person would ask for. The last one asks for nothing.
	words: Option<&'static str>,
}

fn ideas(cx: &App) -> [Idea; COUNT] {
	[
		(text::watch_name(cx), Some(text::watch_says(cx))),
		(text::compass_name(cx), Some(text::compass_says(cx))),
		(text::teller_name(cx), Some(text::teller_says(cx))),
		(text::scout_name(cx), Some(text::scout_says(cx))),
		(text::other(cx), None),
	]
	.map(|(name, words)| Idea { name, words })
}

fn said(idea: &Idea, cx: &App) -> SharedString {
	match idea.words {
		Some(words) => text::quoted(words, cx).into(),
		None => text::other_says(cx).into(),
	}
}

/// What share of a movement has passed.
fn share(since: Instant, delay: f32, lasts: f32) -> f32 {
	((since.elapsed().as_secs_f32() - delay) / lasts).clamp(0., 1.)
}

impl Ideas {
	pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
		let focus = std::array::from_fn(|_| cx.focus_handle());
		for (index, handle) in focus.iter().enumerate() {
			cx.on_focus(handle, window, move |this, _, cx| this.choose(index, cx))
				.detach();
		}
		let now = Instant::now();
		Self {
			state,
			opened: now,
			chosen: 0,
			before: None,
			chosen_at: now - Duration::from_secs(1),
			focus,
		}
	}

	fn choose(&mut self, index: usize, cx: &mut Context<Self>) {
		if self.chosen != index {
			self.before = Some(self.chosen);
			(self.chosen, self.chosen_at) = (index, Instant::now());
			cx.notify();
		}
	}

	/// A bot with that name and face, and its first words left written for the person to send.
	fn make(&self, index: usize, cx: &mut Context<Self>) {
		let idea = &ideas(cx)[index];
		let name = match idea.words {
			Some(_) => idea.name,
			None => text::new_bot(cx),
		};
		let hello = text::new_bot_hello(cx);
		self.state.update(cx, |state, _| {
			state.make_bot(
				name.into(),
				hello.into(),
				FACES.get(index).copied(),
				idea.words.map(Into::into),
			);
		});
	}

	fn idea(&self, index: usize, idea: &Idea, cx: &mut Context<Self>) -> AnyElement {
		let still = cx.reduce_motion();
		let moved = |lasts| match still {
			true => 1.,
			false => share(self.chosen_at, 0., lasts),
		};
		let chosen = self.chosen == index;
		let left = self.before == Some(index);
		// How much of «chosen» it has: it goes a bit too far when it rises.
		let amount = |share: f32| match (chosen, left) {
			(true, _) => share,
			(false, true) => 1. - share,
			(false, false) => 0.,
		};
		let raised = amount(curve([0.3, 1.5, 0.5, 1.], moved(0.38)));
		let lit = amount(curve([0., 0., 0.58, 1.], moved(0.2)));
		let grown = 1. + (CHOSEN - 1.) * raised;
		// When the screen opens they come up one after another.
		let entered = match still {
			true => 1.,
			false => curve(
				[0.16, 1., 0.3, 1.],
				share(self.opened, 0.06 * index as f32, 0.6),
			),
		};
		let size = ART * grown * (0.82 + 0.18 * entered);
		let side = (ART - size) / 2.;
		let up = RISE * raised - 18. * (1. - entered);
		let theme = cx.theme();
		let art = match FACES.get(index) {
			Some(face) => {
				let (shape, color) = (look::bot_shape(face.shape), BotColor(face.color));
				let from = self.before.map_or(0., |before| gaze(index, before));
				let to = gaze(index, self.chosen);
				let turned = curve([0.16, 1., 0.3, 1.], moved(0.3));
				let x = from + (to - from) * turned;
				let y = if x == 0. { 0. } else { -0.6 };
				let settled = moved(0.38) >= 1. && entered >= 1.;
				let drawn = if settled { size } else { ART };
				bot(("idea-bot", index), shape, color, drawn)
					.looking(x, y)
					.flowing(chosen)
					.stretched(size)
					.into_any_element()
			}
			None => {
				let scale = size / ART;
				div()
					.size(px(size))
					.p(px(8. * scale))
					.child(
						div()
							.size(px(105. * scale))
							.flex()
							.items_center()
							.justify_center()
							.rounded_full()
							.border(px(1.5))
							.border_dashed()
							.border_color(theme.text_3)
							.child(icon(IconName::Plus).size(32. * scale).stroke(1.1)),
					)
					.into_any_element()
			}
		};
		let name = if lit > 0.5 {
			theme.text_1
		} else {
			theme.text_2
		};
		div()
			.id(("idea", index))
			.role(Role::Button)
			.aria_label(format!("{}: {}", idea.name, said(idea, cx)))
			.track_focus(&self.focus[index])
			.tab_index(0)
			.w(px(146.))
			.flex_shrink(1.)
			.min_w(px(0.))
			.flex()
			.flex_col()
			.items_center()
			.pt(px(14.))
			.pb(px(10.))
			.rounded(px(16.))
			.opacity(entered)
			.focus_visible(|style| style.bg(theme.fill_1))
			.child(
				div().relative().size(px(ART)).child(
					div()
						.absolute()
						.left(px(side))
						.top(px(ART - size - up))
						.opacity(0.6 + 0.4 * lit)
						.child(art),
				),
			)
			.child(
				div()
					.mt(px(14.))
					.type_size(14., 20.)
					.weight(500.)
					.text_color(name)
					.child(idea.name),
			)
			.on_hover(cx.listener(move |this, over: &bool, _, cx| {
				if *over {
					this.choose(index, cx);
				}
			}))
			.on_click(cx.listener(move |this, _, _, cx| this.make(index, cx)))
			.into_any_element()
	}

	/// What the chosen one would be told, coming in as the one before goes.
	fn words(&self, ideas: &[Idea; COUNT], cx: &App) -> impl IntoElement {
		let still = cx.reduce_motion();
		let line = |index: usize, seen: f32| {
			div()
				.absolute()
				.left_0()
				.right_0()
				.top(px(5. * (1. - seen)))
				.opacity(seen)
				.text_center()
				.type_size(24., 32.)
				.weight(500.)
				.letter_spacing(-0.012)
				.text_balance()
				.child(said(&ideas[index], cx))
		};
		let gone = self
			.before
			.filter(|_| !still)
			.map(|before| (before, 1. - share(self.chosen_at, 0., 0.12)))
			.filter(|(_, seen)| *seen > 0.);
		let come = match still {
			true => 1.,
			false => curve([0.16, 1., 0.3, 1.], share(self.chosen_at, 0.06, 0.35)),
		};
		div()
			.relative()
			.h(px(64.))
			.mt(px(18.))
			.children(gone.map(|(before, seen)| line(before, seen)))
			.child(line(self.chosen, come))
	}
}

/// How far a bot looks to the side where the chosen one is.
fn gaze(index: usize, chosen: usize) -> f32 {
	match index.cmp(&chosen) {
		std::cmp::Ordering::Less => RIGHT[index],
		std::cmp::Ordering::Equal => 0.,
		std::cmp::Ordering::Greater => LEFT[index],
	}
}

impl Render for Ideas {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let moving = share(self.opened, 0., 0.9) < 1. || share(self.chosen_at, 0., 0.45) < 1.;
		if moving && !cx.reduce_motion() {
			window.request_animation_frame();
		}
		let ideas = ideas(cx);
		let bots: Vec<_> = ideas
			.iter()
			.enumerate()
			.map(|(index, idea)| self.idea(index, idea, cx))
			.collect();
		div()
			.id("ideas")
			.size_full()
			.overflow_y_scroll()
			.flex()
			.items_center()
			.justify_center()
			.px(px(32.))
			.pb(px(40.))
			.child(
				div()
					.w_full()
					.max_w(px(840.))
					.child(
						div()
							.text_center()
							.type_size(28., 36.)
							.weight(600.)
							.letter_spacing(-0.02)
							.text_balance()
							.child(text::what_do_you_want(cx)),
					)
					.child(div().flex().justify_center().mt(px(44.)).children(bots))
					.child(self.words(&ideas, cx)),
			)
	}
}
