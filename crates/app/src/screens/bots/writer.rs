//! What is under a conversation with a bot, also in the one where a harness is made.

use astreo_engine::{Agent, BotId, Role, Written, bots::BotCommand};
use astreo_ui::{
	ActiveTheme, HintAlign, HintSide, TextExt, agent_mark, mention_text, menu, menu_item, pill,
};
use gpui::{AnyElement, App, Div, Entity, div, prelude::*, px};

use crate::{AppState, bring::mention, look, screens::settings::model_name, text::bots as text};

/// What a bot thinks with, and what else it can think with. `now` is what it says it is using.
pub fn model(
	bot: BotId,
	now: Option<(Agent, String)>,
	state: &Entity<AppState>,
	cx: &App,
) -> Option<AnyElement> {
	let known = state.read(cx);
	let models = known.computer.models.clone();
	let of_all = known.settings.roles.bots.clone();
	let role = known.inside(bot).role.clone();
	let role = role.unwrap_or_else(|| of_all.clone());
	let mark = |agent| agent_mark(look::mark(agent), 13., false, cx).into_any_element();
	let (agent, name) = match now {
		Some(now) => now,
		None if models.is_empty() => return None,
		None => (role.agent, model_name(&role, &models)),
	};
	let pill = pill("model", name, Some(mark(agent)), cx).ml(px(-4.));
	if models.is_empty() {
		return Some(pill.into_any_element());
	}
	let items = models.into_iter().map(|model| {
		let chosen = model.agent == role.agent && model.id == role.model;
		let (agent, name) = (model.agent, model.name);
		let role = Role {
			agent,
			model: model.id,
			effort: role.effort,
		};
		// With the one of all the bots, it changes when that one does.
		let role = (role != of_all).then_some(role);
		let state = state.clone();
		menu_item(name, move |_, cx| {
			let role = role.clone();
			state.read(cx).send_bots(BotCommand::Think { bot, role });
		})
		.start(mark(agent))
		.chosen(chosen)
	});
	Some(
		menu("model-menu", text::thinks_with(cx), pill)
			.place(HintSide::Above, HintAlign::Left)
			.items(items)
			.into_any_element(),
	)
}

/// What the person said.
pub fn bubble(said: &Written, cx: &App) -> Div {
	// The boxes of what was brought need room between the lines.
	let (content, line) = if said.has_brought() {
		let words = mention_text(mention::pieces(said, cx), 14., 25.);
		(words.into_any_element(), 25.)
	} else {
		(mention::text_of(said).into_any_element(), 20.)
	};
	div().flex().justify_end().child(
		div()
			.min_w_0()
			.max_w(px(440.))
			.mt(px(8.))
			.mb(px(4.))
			.px(px(16.))
			.py(px(10.))
			.rounded(px(18.))
			.rounded_br(px(6.))
			.bg(cx.theme().bubble)
			.type_size(14., line)
			.text_pretty()
			.child(content),
	)
}
