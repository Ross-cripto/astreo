//! The face of a bot and its name, where the person chooses them.

use std::rc::Rc;

use astreo_engine::{
	Bot, BotId, BotShape,
	bots::{BotCommand, Face},
};
use astreo_ui::{
	ActiveTheme, BotColor, BotMood, Field, FieldEvent, HintAlign, HintSide, IconName, TextExt, bot,
	card, icon_button,
};
use gpui::{
	App, Context, Div, Entity, Focusable, Render, Role, SharedString, Stateful, Subscription,
	Window, div, prelude::*, px, rgb,
};

use super::{inner_line, ring};
use crate::{AppState, Changed, look, text::bots as text};

const SHAPES: [BotShape; 8] = [
	BotShape::Ball,
	BotShape::Hexagon,
	BotShape::Drop,
	BotShape::Cloud,
	BotShape::Capsule,
	BotShape::Peak,
	BotShape::Box,
	BotShape::Egg,
];

/// The colours of a bot to choose from, each with the quieter one it has where it fills a flat
/// shape.
const COLORS: [(u32, u32); 8] = [
	(0xededed, 0xededed),
	(0xee5f9f, 0xe2689f),
	(0xe8824a, 0xe8824a),
	(0xe3ab2f, 0xcfa63a),
	(0x45b07f, 0x45b07f),
	(0x38a3ea, 0x3f9fd8),
	(0xbb5fd6, 0xb866cb),
	(0x858b99, 0x858b99),
];

/// The colour of a bot for a flat shape, such as its name over a page.
pub(super) fn flat(color: u32) -> u32 {
	let known = COLORS.iter().find(|(bot, _)| *bot == color);
	known.map_or(color, |(_, flat)| *flat)
}

/// A bot that is being made: how it will look, before its conversation.
pub(super) struct Maker {
	bot: BotId,
	state: Entity<AppState>,
	name: Entity<Field>,
	renames: bool,
	_subscriptions: [Subscription; 2],
}

impl Maker {
	pub(super) fn new(
		bot: BotId,
		state: Entity<AppState>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let name = cx.new(|cx| {
			Field::new(window, cx)
				.placeholder(text::name(cx))
				.type_size(20., 26.)
				.centered()
		});
		let subscriptions = [
			cx.subscribe(&state, |this: &mut Self, _, event, cx| match event {
				Changed::World => cx.notify(),
				Changed::Settings => {
					let says = text::name(cx);
					this.name
						.update(cx, |field, cx| field.set_placeholder(says, cx));
					cx.notify();
				}
				_ => {}
			}),
			cx.subscribe(&name, |this, _, event, cx| match event {
				FieldEvent::Sent | FieldEvent::Blurred => this.rename(cx),
				FieldEvent::Cancelled => {
					this.renames = false;
					cx.notify();
				}
				_ => {}
			}),
		];
		Self {
			bot,
			state,
			name,
			renames: false,
			_subscriptions: subscriptions,
		}
	}

	fn rename(&mut self, cx: &mut Context<Self>) {
		if std::mem::take(&mut self.renames) {
			change(&self.state, self.bot, self.name.read(cx).text(), None, cx);
			cx.notify();
		}
	}

	fn name(&self, bot: &Bot, cx: &mut Context<Self>) -> Div {
		let row = div()
			.flex()
			.items_center()
			.justify_center()
			.mt(px(6.))
			.mb(px(14.))
			.max_w_full()
			.type_size(20., 26.)
			.weight(600.);
		if self.renames {
			return row.child(
				div()
					.w(px(260.))
					.px(px(10.))
					.rounded(px(8.))
					.bg(cx.theme().fill_1)
					.child(self.name.clone()),
			);
		}
		let name = bot.name.clone();
		row.gap(px(4.))
			.pl(px(28.))
			.child(div().min_w_0().truncate().child(bot.name.clone()))
			.child(
				icon_button("rename", IconName::Pencil, text::change_name(cx))
					.size(24., 13.)
					.radius(6.)
					.hint(HintSide::Below, HintAlign::Center)
					.on_click(cx.listener(move |this, _, window, cx| {
						this.renames = true;
						this.name.update(cx, |field, cx| {
							field.set_text(&name, window, cx);
							field.select_all(window, cx);
							field.focus_handle(cx).focus(window, cx);
						});
						cx.notify();
					})),
			)
	}
}

impl Render for Maker {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let Some(bot) = self.state.read(cx).world.bot(self.bot).cloned() else {
			return div().into_any_element();
		};
		let theme = cx.theme();
		let (state, id) = (self.state.clone(), self.bot);
		let choose = move |face, _: &mut Window, cx: &mut App| give_face(&state, id, face, cx);
		let (colors, shapes) = choices(face_of(&bot), 40., choose, cx);
		div()
			.id("maker")
			.role(Role::Group)
			.aria_label(text::its_face(cx))
			.flex()
			.flex_col()
			.items_center()
			.mb(px(14.))
			.child(look::bot(&bot, 92., true).mood(BotMood::Calm))
			.child(self.name(&bot, cx))
			.child(
				card(cx)
					.rounded(px(14.))
					.max_w_full()
					.flex()
					.flex_wrap()
					.items_center()
					.justify_center()
					.min_h(px(52.))
					.pl(px(16.))
					.pr(px(8.))
					.child(colors.gap(px(12.)))
					.child(
						div()
							.w(px(1.))
							.h(px(24.))
							.ml(px(16.))
							.mr(px(8.))
							.bg(theme.line_2),
					)
					.child(shapes),
			)
			.into_any_element()
	}
}

pub(super) fn face_of(bot: &Bot) -> Face {
	Face {
		shape: bot.shape,
		color: bot.color,
	}
}

pub(super) fn give_face(state: &Entity<AppState>, bot: BotId, face: Face, cx: &App) {
	state.read(cx).send_bots(BotCommand::Change {
		bot,
		name: None,
		purpose: None,
		face: Some(face),
	});
}

/// Gives a bot what the person wrote. Without a name it keeps the one it had.
pub(super) fn change(
	state: &Entity<AppState>,
	bot: BotId,
	name: String,
	purpose: Option<String>,
	cx: &App,
) {
	let name = name.trim();
	state.read(cx).send_bots(BotCommand::Change {
		bot,
		name: (!name.is_empty()).then(|| name.to_owned()),
		purpose: purpose.map(|purpose| purpose.trim().to_owned()),
		face: None,
	});
}

/// The colours and the shapes to choose from, each in its row. `cell` is the side of a shape.
pub(super) fn choices(
	face: Face,
	cell: f32,
	choose: impl Fn(Face, &mut Window, &mut App) + 'static,
	cx: &App,
) -> (Stateful<Div>, Stateful<Div>) {
	let theme = cx.theme();
	let choose = Rc::new(choose);
	let choice = |id: (&'static str, usize), name: SharedString, on: bool, face: Face| {
		let choose = choose.clone();
		div()
			.id(id)
			.role(Role::RadioButton)
			.aria_label(name)
			.aria_selected(on)
			.tab_index(0)
			.flex_none()
			.on_click(move |_, window, cx| choose(face, window, cx))
	};
	let colors = COLORS
		.into_iter()
		.enumerate()
		.map(|(index, (color, flat))| {
			let on = color == face.color;
			let name = text::color_name(index, cx).into();
			choice(("color", index), name, on, Face { color, ..face })
				.size(px(20.))
				.rounded_full()
				.bg(rgb(flat))
				// The lightest one would be lost on a light ground.
				.when(!theme.is_dark && !on, |swatch| {
					swatch.shadow(inner_line(theme.line_2, 1.))
				})
				.when(on, |swatch| {
					swatch.shadow(vec![ring(theme.accent, 4.), ring(theme.card, 2.)])
				})
				.focus_visible(|style| {
					style.shadow(vec![ring(theme.text_1, 4.), ring(theme.card, 2.)])
				})
		});
	let shapes = SHAPES.into_iter().enumerate().map(|(index, shape)| {
		let on = shape == face.shape;
		let name = text::shape_name(shape, cx).into();
		choice(("shape", index), name, on, Face { shape, ..face })
			.size(px(cell))
			.rounded(px(10.))
			.flex()
			.items_center()
			.justify_center()
			.when(!on, |cell| cell.hover(|style| style.bg(theme.fill_1)))
			.when(on, |cell| {
				cell.bg(theme.fill_2).shadow(inner_line(theme.accent, 1.5))
			})
			.focus_visible(|style| style.shadow(inner_line(theme.text_1, 2.)))
			.child(bot(
				"face",
				look::bot_shape(shape),
				BotColor(face.color),
				26.,
			))
	});
	let group = |id: &'static str, name: &'static str| {
		div()
			.id(id)
			.role(Role::RadioGroup)
			.aria_label(name)
			.flex_none()
			.flex()
	};
	(
		group("colors", text::color(cx)).children(colors),
		group("shapes", text::shape(cx)).children(shapes),
	)
}
