//! The harness at a glance: the steps of every task and the first of its guardrails and agents.

use astreo_engine::limits::{Guardrail, Harness, Reviewer, Stage};
use astreo_ui::{ActiveTheme, BotColor, IconName, TextExt, bot, hint, icon};
use gpui::{
	AnyElement, App, Context, Div, Entity, IntoElement, PathBuilder, Role, Stateful, Window,
	canvas, div, point, prelude::*, px,
};

use super::{
	HarnessScreen, Page,
	pieces::{edge, guardrail_icon, new_dot, note, row, row_end, row_start, rows, summary},
};
use crate::{
	AppState, Screen, look,
	marks::{self, Mark},
	state::Side,
	text::{agents, common, harness as text},
};

/// How many show before the way in to all.
const FEW: usize = 3;

impl HarnessScreen {
	pub(super) fn front(
		&self,
		harness: &Harness,
		width: f32,
		cx: &mut Context<Self>,
	) -> Stateful<Div> {
		let count = harness.guardrails.len();
		let guardrails = harness
			.first(FEW)
			.into_iter()
			.map(|guardrail| self.first_row(guardrail, cx))
			.collect::<Vec<_>>();
		let all = (count > FEW).then(|| {
			see_all("all-guardrails", count, cx)
				.on_click(cx.listener(|this, _, _, cx| this.go(Page::All, cx)))
		});
		let reviewers = harness.reviewers.len();
		let agents = (reviewers > 0).then(|| {
			let state = self.state.clone();
			let all = (reviewers > FEW).then(|| {
				see_all("all-agents", reviewers, cx)
					.on_click(move |_, _, cx| open_agents(&state, cx))
			});
			let few = harness.reviewers.iter().take(FEW).enumerate();
			let few = few.map(|(at, reviewer)| self.agent_row(at, reviewer, cx));
			section(text::agents(cx), all, few.collect::<Vec<_>>(), cx)
		});
		div()
			.id("harness-front")
			.size_full()
			.overflow_y_scroll()
			.track_scroll(&self.front_scroll)
			.child(steps(harness.rounds, width, cx))
			.when(count > 0, |page| {
				let mark = marks::mark(Mark::Guardrails, 0, cx);
				// Without the room that the section leaves around.
				let mark = mark.map(|mark| {
					div()
						.absolute()
						.top_0()
						.left(px(20.))
						.right(px(20.))
						.bottom(px(26.))
						.child(mark)
				});
				let section = section(text::guardrails(cx), all, guardrails, cx);
				page.child(section.relative().children(mark))
			})
			.children(agents)
	}

	fn first_row(&self, guardrail: &Guardrail, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let name = text::name(guardrail, cx);
		let page = Page::Kind {
			area: guardrail.area,
			from: Some(guardrail.id.clone()),
		};
		div().child(
			row(("guardrail", hash(&guardrail.id.0)), name.clone(), cx)
				.child(row_start(
					icon(guardrail_icon(guardrail))
						.size(16.)
						.color(theme.text_3),
				))
				.child(div().min_w_0().truncate().child(name))
				.when(guardrail.new, |row| row.child(new_dot(cx)))
				.child(row_end().children(summary(guardrail, cx)).child(next(cx)))
				.on_click(cx.listener(move |this, _, _, cx| this.go(page.clone(), cx))),
		)
	}

	fn agent_row(&self, at: usize, reviewer: &Reviewer, cx: &App) -> Div {
		let app = self.state.read(cx);
		let ran = reviewer
			.last_ran
			.map(|at| note(common::ago(at, app.now, cx), cx));
		let state = self.state.clone();
		let name = agents::named(&reviewer.name, reviewer.included, cx);
		div().child(
			row(("agent", at), name.clone(), cx)
				.child(row_start(bot(
					("reviewer", at),
					look::bot_shape(reviewer.shape),
					BotColor(reviewer.color),
					22.,
				)))
				.child(div().min_w_0().truncate().child(name))
				.child(row_end().children(ran).child(next(cx)))
				.on_click(move |_, _, cx| open_agents(&state, cx)),
		)
	}
}

/// A name for an element out of any text.
pub(super) fn hash(text: &str) -> u64 {
	use std::hash::{DefaultHasher, Hash, Hasher};
	let mut hasher = DefaultHasher::new();
	text.hash(&mut hasher);
	hasher.finish()
}

fn open_agents(state: &Entity<AppState>, cx: &mut App) {
	state.update(cx, |state, cx| {
		state.show_side(Side::Bots, cx);
		state.open(Screen::Agents, cx);
	});
}

fn next(cx: &App) -> impl IntoElement + use<> {
	icon(IconName::ChevronRight)
		.size(12.)
		.color(cx.theme().text_3)
}

fn see_all(id: &'static str, count: usize, cx: &App) -> Stateful<Div> {
	let theme = cx.theme();
	let name = text::see_all(count, cx);
	div()
		.id(id)
		.role(Role::Button)
		.aria_label(name.clone())
		.tab_index(0)
		.ml_auto()
		.mr(px(-8.))
		.flex()
		.items_center()
		.gap(px(6.))
		.h(px(28.))
		.px(px(8.))
		.rounded(px(7.))
		.text_color(theme.text_2)
		.hover(|style| style.bg(theme.fill_1))
		.focus_visible(|style| style.shadow(edge(theme.accent, 2.)))
		.child(name)
		.child(icon(IconName::ChevronRight).size(11.))
}

fn section(
	name: &'static str,
	all: Option<Stateful<Div>>,
	few: impl IntoIterator<Item = Div>,
	cx: &App,
) -> Div {
	div()
		.px(px(20.))
		.pb(px(26.))
		.child(
			div()
				.flex()
				.items_center()
				.h(px(32.))
				.mb(px(8.))
				.child(
					div()
						.id(name)
						.role(Role::Heading)
						.type_size(15., 22.)
						.weight(600.)
						.child(name),
				)
				.children(all),
		)
		.child(rows(few, cx))
}

fn stage_icon(stage: Stage) -> IconName {
	match stage {
		Stage::Plan => IconName::Tasks,
		Stage::Write => IconName::Pencil,
		Stage::Check => IconName::Terminal,
		Stage::Review => IconName::Eye,
		Stage::Audit => IconName::Audit,
	}
}

/// The steps of a task in a row, with the way back of a review that finds something.
fn steps(rounds: u8, width: f32, cx: &App) -> Div {
	let theme = cx.theme();
	let step = ((width - 40.) / Stage::ALL.len() as f32).floor().min(88.);
	let place = |stage: Stage| {
		let at = Stage::ALL.iter().position(|known| *known == stage);
		step * (at.unwrap_or_default() as f32 + 0.5)
	};
	let (from, to) = (place(Stage::BACK_TO), place(Stage::Review));
	let back = (rounds > 0).then(|| {
		let line = div()
			.absolute()
			.left(px(from))
			.w(px(to - from))
			.top(px(12.))
			.h(px(20.))
			.border_t_1()
			.border_l_1()
			.border_r_1()
			.border_color(theme.line_3)
			.rounded_t(px(10.));
		let badge = div()
			.flex()
			.items_center()
			.justify_center()
			.w(px(30.))
			.h(px(20.))
			.rounded(px(10.))
			.bg(theme.raised)
			.shadow(edge(theme.line_2, 1.))
			.type_size(12., 16.)
			.weight(500.)
			.tabular()
			.child(format!("{rounds}×"));
		[
			line.into_any_element(),
			arrow_head(cx)
				.left(px(from - 5.))
				.top(px(28.))
				.into_any_element(),
			div()
				.absolute()
				.left(px((from + to) / 2. - 15.))
				.top(px(2.))
				.child(hint("rounds", text::rounds(rounds.into(), cx)).child(badge))
				.into_any_element(),
		]
	});
	let last = Stage::ALL.len() - 1;
	let stages = Stage::ALL.iter().enumerate().map(|(at, stage)| {
		div()
			.relative()
			.w(px(step))
			.flex()
			.flex_col()
			.items_center()
			.child(
				div()
					.flex()
					.items_center()
					.justify_center()
					.size(px(38.))
					.mb(px(8.))
					.rounded_full()
					.bg(theme.fill_2)
					.child(icon(stage_icon(*stage)).size(16.)),
			)
			.child(div().whitespace_nowrap().child(text::stage(*stage, cx)))
			.when(at < last, |stage| {
				stage.child(
					div()
						.absolute()
						.left(px(step / 2. + 24.))
						.top(px(19.))
						.w(px(step - 48.))
						.h(px(1.))
						.bg(theme.line_3),
				)
			})
	});
	div().pt(px(22.)).pb(px(30.)).flex().justify_center().child(
		div()
			.relative()
			.pt(px(34.))
			.children(back.into_iter().flatten().collect::<Vec<AnyElement>>())
			.child(div().flex().children(stages)),
	)
}

/// The end of the way back, over the step where the work goes again.
fn arrow_head(cx: &App) -> Div {
	let color = cx.theme().text_2;
	div().absolute().w(px(10.)).h(px(7.)).child(
		canvas(
			|_, _, _| (),
			move |bounds, _, window: &mut Window, _| {
				let at = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
				let mut path = PathBuilder::stroke(px(1.5));
				path.move_to(at(0.58, 0.97));
				path.line_to(at(5., 5.39));
				path.line_to(at(9.42, 0.97));
				if let Ok(path) = path.build() {
					window.paint_path(path, color);
				}
			},
		)
		.size_full(),
	)
}
