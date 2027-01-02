//! What holds in every project, and the way to what each one has of its own.

use std::cmp::Reverse;

use astreo_engine::{
	BotId, Project,
	bots::BotCommand,
	limits::{Guardrail, Scope},
};
use astreo_ui::{
	ActiveTheme, Field, FieldEvent, HintAlign, HintSide, IconName, TextExt, edge, field_area,
	form_box, icon, icon_button, section, tile,
};
use gpui::{
	AnyElement, App, Context, Div, Entity, Render, Role, SharedString, Stateful, Subscription,
	Window, div, prelude::*, px,
};

use super::{follow, page};
use crate::{
	AppState, Changed, Screen, look,
	screens::project::harness::{pieces::guardrail_icon, softer_card, unreadable},
	state::ProjectPage,
	text::{harness as text, settings as words, task},
};

pub(super) const BUILT: bool = true;

const ROW: f32 = 44.;

pub(super) struct HarnessPage {
	state: Entity<AppState>,
	field: Entity<Field>,
	_subscriptions: [Subscription; 3],
}

impl HarnessPage {
	pub(super) fn new(
		state: Entity<AppState>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let field = cx.new(|cx| {
			Field::new(window, cx)
				.placeholder(words::nowhere(cx))
				.type_size(14., 20.)
				.rows(1, 6)
				.enter_sends()
		});
		let subscriptions = [
			follow(&state, cx),
			cx.subscribe(&state, |_, _, event, cx| {
				if matches!(event, Changed::Harness) {
					cx.notify();
				}
			}),
			cx.subscribe_in(&field, window, |this, _, event, _, cx| {
				if matches!(event, FieldEvent::Sent) {
					this.say(cx);
				}
			}),
		];
		Self {
			state,
			field,
			_subscriptions: subscriptions,
		}
	}

	/// Ayudante is who makes guardrails, so it goes on in its conversation.
	fn say(&self, cx: &mut Context<Self>) {
		let said = self.field.read(cx).text().trim().to_owned();
		let Some(bot) = self.helper(cx).filter(|_| !said.is_empty()) else {
			return;
		};
		let text = words::about_all(&said, cx).into();
		self.state.update(cx, |state, cx| {
			state.send_bots(BotCommand::Say { bot, text });
			state.show_layer(None, cx);
			state.open(Screen::Bot(bot), cx);
		});
	}

	/// The bot that is there from the start.
	fn helper(&self, cx: &App) -> Option<BotId> {
		Some(self.state.read(cx).world.bots.first()?.id)
	}

	fn everywhere(&self, cx: &App) -> AnyElement {
		let state = self.state.read(cx);
		let harness = match &state.harnesses.everywhere {
			Ok(harness) => harness,
			Err(error) => {
				return unreadable(error, Scope::Everywhere, &self.state, cx)
					.py(px(24.))
					.into_any_element();
			}
		};
		let mut waiting = state.harnesses.softer.iter();
		let softer = waiting.find(|softer| {
			let mut sides = softer.old.iter().chain(&softer.new);
			sides.any(|side| side.scope == Scope::Everywhere)
		});
		let rows = harness.guardrails.iter().enumerate();
		div()
			.flex_none()
			.flex()
			.flex_col()
			.gap(px(14.))
			.children(softer.map(|softer| softer_card(softer, &self.state, cx)))
			.when(!harness.guardrails.is_empty(), |all| {
				let rows = rows.map(|(at, guardrail)| rule(at, guardrail, cx));
				all.child(section(words::in_all(cx)).child(form_box().rows(rows)))
			})
			.into_any_element()
	}

	fn projects(&self, cx: &App) -> Option<impl IntoElement + use<>> {
		let projects = &self.state.read(cx).world.projects;
		let harnesses = &self.state.read(cx).harnesses;
		let mut projects: Vec<_> = projects.iter().collect();
		// The ones with more of their own first, and before them what has to be repaired.
		projects.sort_by_key(|project| {
			Reverse(match harnesses.own.get(&project.id) {
				Some(Ok(own)) => own.len(),
				Some(Err(_)) => usize::MAX,
				None => 0,
			})
		});
		let rows = projects.into_iter().enumerate();
		let rows = rows.map(|(at, project)| self.project(at, project, cx));
		let rows: Vec<_> = rows.collect();
		(!rows.is_empty()).then(|| section(words::each_project(cx)).child(form_box().rows(rows)))
	}

	fn project(&self, at: usize, project: &Project, cx: &App) -> Stateful<Div> {
		let theme = cx.theme();
		let own = self.state.read(cx).harnesses.own.get(&project.id);
		let says = match own {
			Some(Ok(own)) if !own.is_empty() => Some(words::more_rules(own.len(), cx)),
			Some(Err(_)) => Some(words::cannot_read(cx).to_owned()),
			_ => None,
		};
		let is_damaged = matches!(own, Some(Err(_)));
		let label = match &says {
			Some(says) => format!("{}, {says}", project.name),
			None => project.name.clone(),
		};
		let (state, id) = (self.state.clone(), project.id);
		div()
			.id(("project", usize::try_from(id.0).unwrap_or_default()))
			.role(Role::Link)
			.aria_label(label)
			.tab_index(0)
			.flex()
			.items_center()
			.gap(px(11.))
			.h(px(height(at)))
			.pl(px(13.))
			.pr(px(12.))
			.hover(|style| style.bg(theme.fill_1))
			// As round as the box, which would cut the corners of the first and the last.
			.focus_visible(|style| style.rounded(px(10.)).shadow(edge(theme.accent)))
			.child(tile(look::tile(project.look), 20.))
			.child(
				div()
					.flex_1()
					.min_w_0()
					.truncate()
					.child(project.name.clone()),
			)
			.child(
				div()
					.flex_none()
					.flex()
					.items_center()
					.gap(px(12.))
					.tabular()
					.text_color(if is_damaged {
						theme.warn_ink
					} else {
						theme.text_2
					})
					.children(says)
					.child(icon(IconName::ChevronRight).size(12.).color(theme.text_3)),
			)
			.on_click(move |_, _, cx| {
				state.update(cx, |state, cx| {
					state.show_layer(None, cx);
					state.open(Screen::Project(id, ProjectPage::Harness), cx);
				});
			})
	}

	/// There only when there is who reads it.
	fn writer(&self, cx: &mut Context<Self>) -> Option<Div> {
		let theme = cx.theme();
		let bot = self.state.read(cx).world.bots.first()?;
		let label = words::write_to(&bot.name, cx);
		Some(
			field_area(&self.field, cx)
				.flex()
				.items_center()
				.gap(px(11.))
				.min_h(px(48.))
				.pl(px(13.))
				.pr(px(8.))
				.rounded(px(14.))
				.bg(theme.raised)
				.shadow(edge(theme.line_2))
				.child(look::bot(bot, 22., true))
				.child(
					div()
						.id("write-to-helper")
						.role(Role::Group)
						.aria_label(label)
						.flex_1()
						.min_w_0()
						.py(px(8.))
						.child(self.field.clone()),
				)
				.child(
					icon_button("send", IconName::Enter, task::send(cx))
						.size(30., 14.)
						.radius(15.)
						.background(theme.fill_3)
						.color(theme.text_1)
						.hint(HintSide::Above, HintAlign::Right)
						.on_click(cx.listener(|this, _, _, cx| this.say(cx))),
				),
		)
	}
}

/// Of a row with the line over it, which the first does not have.
fn height(at: usize) -> f32 {
	if at == 0 { ROW } else { ROW + 1. }
}

fn rule(at: usize, guardrail: &Guardrail, cx: &App) -> Div {
	let theme = cx.theme();
	let name = SharedString::from(text::name(guardrail, cx));
	div()
		.flex()
		.items_center()
		.gap(px(12.))
		.h(px(height(at)))
		.px(px(14.))
		.child(
			icon(guardrail_icon(guardrail))
				.size(15.)
				.color(theme.text_3),
		)
		.child(div().flex_1().min_w_0().truncate().child(name))
}

impl Render for HarnessPage {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let writer = self.writer(cx);
		let all = page(words::harness(cx))
			.gap(26.)
			.child(self.everywhere(cx))
			.children(self.projects(cx));
		match writer {
			Some(writer) => all.end(writer),
			None => all,
		}
	}
}
