//! Whether to bring the specialists the person had already made for their agents.

use astreo_engine::{Agent, AgentRequest, Agents, Command, Welcome, Writer};
use astreo_ui::{ButtonKind, TextExt};
use gpui::{AnyElement, App, Context, div, prelude::*};

use super::{
	WelcomeScreen,
	steps::{self, Place, arrives, row, rows, step, step_button, switch},
	writers::{has_own, named},
};
use crate::{
	Screen,
	look::mark,
	state::{MarketPage, Side},
	text::welcome as text,
};

/// What the person has said about them.
#[derive(Default)]
pub struct Permission {
	/// The ones switched off.
	refused: Vec<Agent>,
	given: bool,
}

enum Stage {
	Asks,
	Reads,
	Read(usize),
}

fn folder(agent: Agent) -> &'static str {
	match agent {
		Agent::Claude => "~/.claude/agents",
		Agent::Codex => "~/.codex/agents",
		Agent::Cursor => "~/.cursor/agents",
	}
}

impl Permission {
	fn allows(&self, agent: Agent) -> bool {
		!self.refused.contains(&agent)
	}

	fn stage(&self, sources: &[Writer], agents: &Agents) -> Stage {
		if !self.given {
			return Stage::Asks;
		}
		let allowed =
			|agent| self.allows(agent) && sources.iter().any(|writer| writer.agent == agent);
		let installed = &agents.installed;
		let heard = installed.iter().all(|it| it.allowed || !allowed(it.tool));
		if !agents.ready || agents.looking || !heard {
			return Stage::Reads;
		}
		let tools = sources.iter().map(|writer| writer.agent);
		Stage::Read(tools.map(|agent| self.count(agent, agents)).sum())
	}

	/// How many of its specialists were brought. The ones of a project are not the person's.
	fn count(&self, agent: Agent, agents: &Agents) -> usize {
		let found = agents.found.iter();
		found
			.filter(|found| found.tool == agent && found.project.is_none() && self.allows(agent))
			.count()
	}
}

impl WelcomeScreen {
	/// The agents that have specialists to bring.
	pub(super) fn sources(&self, cx: &App) -> Vec<Writer> {
		let writers = self.state.read(cx).writers.iter();
		writers.filter(|writer| has_own(writer)).cloned().collect()
	}

	pub(super) fn own_agents(
		&self,
		permission: &Permission,
		place: Place,
		window: &mut gpui::Window,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let sources = self.sources(cx);
		let agents = self.state.read(cx).agents.clone();
		let stage = permission.stage(&sources, &agents);
		let reads = matches!(stage, Stage::Reads);
		let mut list = rows(cx);
		for (at, writer) in sources.iter().enumerate() {
			let agent = writer.agent;
			let (name, _) = named(agent);
			let end = match stage {
				Stage::Read(_) => {
					let count = div()
						.type_size(15., 20.)
						.weight(600.)
						.tabular()
						.child(permission.count(agent, &agents).to_string());
					arrives(("count", at), count)
				}
				_ => {
					let on = permission.allows(agent);
					let screen = cx.entity();
					let change = move |on, _: &mut gpui::Window, cx: &mut App| {
						screen.update(cx, |this, cx| this.allow(agent, on, cx));
					};
					let name = text::bring_those_of(name, cx);
					let switch = switch(("switch", at), name, on, change, window, cx);
					div()
						.when(reads, |end| end.opacity(0.45))
						.child(switch)
						.into_any_element()
				}
			};
			list = list.child(row(at == 0, mark(agent), name, folder(agent), end, cx));
		}
		let (question, buttons) = match stage {
			Stage::Asks | Stage::Reads => {
				let question =
					steps::question(text::bring_agents(cx), Some(text::only_read(cx)), cx);
				let not_now = step_button("not-now", text::not_now(cx), ButtonKind::Bare)
					.on_click(cx.listener(|this, _, window, cx| this.go_on(window, cx)));
				let bring = step_button("bring", text::bring(cx), ButtonKind::Main)
					.on_click(cx.listener(|this, _, _, cx| this.bring_agents(cx)));
				let bring = div().when(reads, |bring| bring.opacity(0.45)).child(bring);
				let buttons = steps::buttons()
					.when(!reads, |buttons| buttons.child(not_now))
					.child(bring);
				(question.into_any_element(), buttons)
			}
			Stage::Read(count) => {
				let title = match count {
					0 => text::no_agents(cx).to_owned(),
					1 => text::one_agent(cx).to_owned(),
					_ => text::agents(count, cx),
				};
				let go_on = step_button("go-on", text::go_on(cx), ButtonKind::Main)
					.on_click(cx.listener(|this, _, window, cx| this.go_on(window, cx)));
				let question = arrives("found", steps::question(title, None, cx));
				let see = (count > 0).then(|| {
					step_button("see", text::see_them(cx), ButtonKind::Bare)
						.on_click(cx.listener(|this, _, _, cx| this.see_agents(cx)))
				});
				(question, steps::buttons().children(see).child(go_on))
			}
		};
		step(None, question, list, steps::foot(place, buttons, cx), cx).into_any_element()
	}

	fn allow(&mut self, agent: Agent, on: bool, cx: &mut Context<Self>) {
		let Some(permission) = self.permission() else {
			return;
		};
		if permission.given {
			return;
		}
		permission.refused.retain(|refused| *refused != agent);
		if !on {
			permission.refused.push(agent);
		}
		cx.notify();
	}

	/// What Enter does here: first bring them, then go on.
	pub(super) fn bring_agents(&mut self, cx: &mut Context<Self>) {
		let sources = self.sources(cx);
		let Some(permission) = self.permission() else {
			return;
		};
		if std::mem::replace(&mut permission.given, true) {
			return;
		}
		let allowed = sources
			.iter()
			.map(|writer| writer.agent)
			.filter(|&agent| permission.allows(agent))
			.collect();
		self.state
			.read(cx)
			.send(Command::Agents(AgentRequest::Allow(allowed)));
		cx.notify();
	}

	pub(super) fn has_brought(&self, permission: &Permission, cx: &App) -> bool {
		let stage = permission.stage(&self.sources(cx), &self.state.read(cx).agents);
		matches!(stage, Stage::Read(_))
	}

	/// They are in another screen. What is left of the welcome waits for the next time.
	fn see_agents(&mut self, cx: &mut Context<Self>) {
		self.state.update(cx, |state, cx| {
			state.change_settings(|settings| settings.welcome = Welcome::Tour);
			state.show_side(Side::Bots, cx);
			state.open(Screen::Market(MarketPage::Yours), cx);
		});
	}
}
