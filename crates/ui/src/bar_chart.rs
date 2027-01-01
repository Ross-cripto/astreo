//! A bar for each day, with its figures while the pointer or the keyboard is on it.

use gpui::{
	AnyElement, App, Div, ElementId, FocusHandle, Hsla, IntoElement, KeyDownEvent, ParentElement,
	RenderOnce, Rgba, Role, SharedString, Window, deferred, div, prelude::*, px, relative,
};
use smallvec::SmallVec;

use crate::{ActiveTheme, TextExt, button::focus, float, hint::is_shown};

/// The room between two pieces of a bar.
const GAP: f32 = 2.;
/// The least a piece measures, so what is not zero is seen.
const LEAST: f32 = 2.;

#[derive(IntoElement)]
pub struct BarChart {
	id: &'static str,
	name: SharedString,
	height: f32,
	from: f32,
	to: f32,
	below: f32,
	share: f32,
	widest: f32,
	radius: f32,
	lines: Vec<(f32, SharedString)>,
	bars: Vec<ChartBar>,
	spread: Vec<SharedString>,
	children: SmallVec<[AnyElement; 2]>,
}

/// One bar: what it is made of and what it says.
#[derive(Clone, Debug, Default)]
pub struct ChartBar {
	/// All of it in words, for who does not see it.
	pub label: SharedString,
	/// Under the bar. Not every bar needs one.
	pub tick: Option<SharedString>,
	pub title: SharedString,
	pub total: Option<SharedString>,
	/// A figure and what it is, with its colour.
	pub figures: Vec<(Hsla, SharedString, SharedString)>,
	/// From zero up, one on the other.
	pub up: Vec<(f32, Hsla)>,
	/// From zero down.
	pub down: Option<(f32, Hsla)>,
}

/// A chart from 0 to 1, until [`BarChart::scale`] says other. Its children go over the middle.
pub fn bar_chart(id: &'static str, name: impl Into<SharedString>) -> BarChart {
	BarChart {
		id,
		name: name.into(),
		height: 208.,
		from: 0.,
		to: 1.,
		below: 0.,
		share: 0.64,
		widest: 24.,
		radius: 4.,
		lines: Vec::new(),
		bars: Vec::new(),
		spread: Vec::new(),
		children: SmallVec::new(),
	}
}

impl BarChart {
	/// Without what is written under it.
	pub fn height(mut self, height: f32) -> Self {
		self.height = height;
		self
	}

	/// The values at the bottom, with `below` pixels under it, and at the top.
	pub fn scale(mut self, from: f32, to: f32, below: f32) -> Self {
		(self.from, self.to, self.below) = (from, to, below);
		self
	}

	/// How much of its place a bar takes, the most it measures and how round it is.
	pub fn thickness(mut self, share: f32, widest: f32, radius: f32) -> Self {
		(self.share, self.widest, self.radius) = (share, widest, radius);
		self
	}

	/// A line across at a value, with its name at the left.
	pub fn line(mut self, value: f32, name: impl Into<SharedString>) -> Self {
		self.lines.push((value, name.into()));
		self
	}

	pub fn bars(mut self, bars: impl IntoIterator<Item = ChartBar>) -> Self {
		self.bars.extend(bars);
		self
	}

	/// Names from side to side under a chart that has no bars yet.
	pub fn spread(mut self, names: impl IntoIterator<Item = SharedString>) -> Self {
		self.spread.extend(names);
		self
	}
}

impl ParentElement for BarChart {
	fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
		self.children.extend(elements);
	}
}

/// The smallest round number that crosses `most` in no more than `steps` steps.
pub fn chart_step(most: f32, steps: u32) -> f32 {
	let wanted = most / steps as f32;
	if wanted <= 0. || !wanted.is_finite() {
		return 1.;
	}
	let unit = 10_f32.powf(wanted.log10().floor());
	[1., 2., 2.5, 5.]
		.into_iter()
		.map(|nice| nice * unit)
		// The last figures of a float must not ask for a step more.
		.find(|step| *step >= wanted * 0.9999)
		.unwrap_or(10. * unit)
}

struct Pointed {
	over: Option<usize>,
	/// Where the arrows left it.
	at: Option<usize>,
	focus: FocusHandle,
}

impl RenderOnce for BarChart {
	fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
		let theme = cx.theme();
		let pointed = window.use_keyed_state(self.id, cx, |_, cx| Pointed {
			over: None,
			at: None,
			focus: cx.focus_handle(),
		});
		let (over, at, handle) = {
			let pointed = pointed.read(cx);
			(pointed.over, pointed.at, pointed.focus.clone())
		};
		let on = over.or(at.filter(|_| handle.is_focused(window)));
		let count = self.bars.len();

		let unit = (self.height - self.below) / (self.to - self.from).max(f32::EPSILON);
		let zero = self.below + (-self.from * unit).round();
		let place = |value: f32| zero + (value * unit).round();
		let lines = self.lines.into_iter().map(|(value, name)| {
			let color = if value == 0. {
				theme.line_3
			} else {
				theme.line_1
			};
			let bottom = place(value);
			[
				div()
					.absolute()
					.left_0()
					.right_0()
					.bottom(px(bottom))
					.h(px(1.))
					.bg(color),
				div()
					.absolute()
					.left(px(-60.))
					.w(px(50.))
					.bottom(px(bottom - 8.))
					.flex()
					.justify_end()
					.tabular()
					.type_size(12., 16.)
					.whitespace_nowrap()
					.text_color(theme.text_3)
					.child(name),
			]
		});

		let (share, widest, radius) = (self.share, self.widest, self.radius);
		// With bars at both sides, the line of zero is seen between them.
		let apart = if self.from < 0. { 1. } else { 0. };
		let has_bars = count > 0;
		let hovered = pointed.clone();
		let bars = self.bars.into_iter().enumerate().map(|(ix, bar)| {
			let id = ElementId::from((self.id, ix));
			let shown = on == Some(ix) || is_shown(&id, cx);
			let mut top = zero + apart;
			let mut reach = zero;
			let last = bar.up.iter().rposition(|(value, _)| *value > 0.);
			let mut pieces: SmallVec<[Div; 4]> = SmallVec::new();
			for (piece, (value, color)) in bar.up.iter().enumerate() {
				if *value <= 0. {
					continue;
				}
				let whole = (value * unit).round();
				let under = !pieces.is_empty();
				let (gap, height) = if under {
					(GAP, (whole - GAP).max(LEAST))
				} else {
					(0., whole.max(LEAST))
				};
				pieces.push(
					div()
						.absolute()
						.left_0()
						.right_0()
						.bottom(px(top + gap))
						.h(px(height))
						.bg(lit(*color, shown))
						.when(last == Some(piece), |top| top.rounded_t(px(radius))),
				);
				top += gap + height;
				reach += whole;
			}
			if let Some((value, color)) = bar.down.filter(|(value, _)| *value > 0.) {
				let height = (value * unit).round().max(LEAST);
				pieces.push(
					div()
						.absolute()
						.left_0()
						.right_0()
						.bottom(px(zero - apart - height))
						.h(px(height))
						.bg(lit(color, shown))
						.rounded_b(px(radius)),
				);
			}
			let tip = shown.then(|| {
				let place = div().absolute().flex().w_0().bottom(px(reach + 8.));
				let place = if ix < 3 {
					place.left_0().justify_start()
				} else if ix + 4 > count {
					place.right_0().justify_end()
				} else {
					place.left_1_2().justify_center()
				};
				let figures = bar.figures.into_iter().map(|(color, value, name)| {
					div()
						.flex()
						.items_center()
						.gap(px(8.))
						.child(
							div()
								.flex_none()
								.w(px(10.))
								.h(px(2.))
								.rounded(px(1.))
								.bg(color),
						)
						.child(div().tabular().weight(600.).child(value))
						.child(div().text_color(theme.text_2).child(name))
				});
				let tip = float(cx)
					.flex_none()
					.flex()
					.flex_col()
					.gap(px(5.))
					.pt(px(9.))
					.px(px(12.))
					.pb(px(10.))
					.rounded(px(9.))
					.sans()
					.type_size(13., 16.)
					.weight(400.)
					.whitespace_nowrap()
					.text_color(theme.text_1)
					.child(
						div()
							.text_size(px(12.))
							.text_color(theme.text_2)
							.child(bar.title),
					)
					.children(
						bar.total
							.map(|total| div().type_size(15., 19.).weight(600.).child(total)),
					)
					.children(figures);
				deferred(place.child(tip)).with_priority(1)
			});
			let pointed = hovered.clone();
			div()
				.id(id)
				.role(Role::Image)
				.aria_label(bar.label)
				.relative()
				.flex_1()
				.min_w_0()
				.h_full()
				.on_hover(move |is_over, _, cx| {
					pointed.update(cx, |pointed, cx| {
						if *is_over {
							pointed.over = Some(ix);
						} else if pointed.over == Some(ix) {
							pointed.over = None;
						}
						cx.notify();
					});
				})
				.child(
					div().absolute().inset_0().flex().justify_center().child(
						div()
							.relative()
							.h_full()
							.w(relative(share))
							.max_w(px(widest))
							.children(pieces),
					),
				)
				.children(bar.tick.map(|tick| {
					div()
						.absolute()
						.top_full()
						.mt(px(7.))
						.left_1_2()
						.w_0()
						.flex()
						.justify_center()
						.child(name_below(tick, theme.text_3))
				}))
				.children(tip)
		});
		let bars = div()
			.id(self.id)
			.role(Role::Group)
			.aria_label(self.name)
			.absolute()
			.inset_0()
			.flex()
			.when(has_bars, |chart| {
				chart
					.track_focus(&handle)
					.tab_index(0)
					.rounded(px(4.))
					.focus_visible(|style| style.shadow(focus(theme.accent)))
					.on_key_down(move |event: &KeyDownEvent, _, cx| {
						let to = match (event.keystroke.key.as_str(), at) {
							("left", None) | ("end", _) => count - 1,
							("right", None) | ("home", _) => 0,
							("left", Some(at)) => at.saturating_sub(1),
							("right", Some(at)) => (at + 1).min(count - 1),
							_ => return,
						};
						cx.stop_propagation();
						pointed.update(cx, |pointed, cx| {
							pointed.at = Some(to);
							cx.notify();
						});
					})
			})
			.children(bars);

		let has_names = !self.spread.is_empty();
		let has_children = !self.children.is_empty();
		div()
			.relative()
			.flex_none()
			.h(px(self.height))
			.children(lines.flatten())
			.child(bars)
			.when(has_names, |chart| {
				chart.child(
					div()
						.absolute()
						.left_0()
						.right_0()
						.top_full()
						.mt(px(9.))
						.flex()
						.justify_between()
						.children(
							self.spread
								.into_iter()
								.map(|name| name_below(name, theme.text_3)),
						),
				)
			})
			.when(has_children, |chart| {
				chart.child(
					div()
						.absolute()
						.inset_0()
						.flex()
						.flex_col()
						.items_center()
						.justify_center()
						.gap(px(14.))
						.children(self.children),
				)
			})
	}
}

fn name_below(name: SharedString, color: Hsla) -> Div {
	div()
		.flex_none()
		.type_size(12., 16.)
		.whitespace_nowrap()
		.text_color(color)
		.child(name)
}

/// A bar is brighter while its figures show.
fn lit(color: Hsla, on: bool) -> Hsla {
	if !on {
		return color;
	}
	let Rgba { r, g, b, a } = color.into();
	let more = |channel: f32| (channel * 1.18).min(1.);
	Rgba {
		r: more(r),
		g: more(g),
		b: more(b),
		a,
	}
	.into()
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn steps_are_round_and_few() {
		assert_eq!(chart_step(4_000_000., 5), 1_000_000.);
		assert_eq!(chart_step(5_000_000., 5), 1_000_000.);
		assert_eq!(chart_step(5_100_000., 5), 2_000_000.);
		assert_eq!(chart_step(82., 2), 50.);
		assert_eq!(chart_step(1., 5), 0.2);
		assert_eq!(chart_step(0., 5), 1.);
	}
}
