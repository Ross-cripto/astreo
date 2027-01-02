//! Working with the projects of another computer: the address and the code of the other one, the
//! yes of the person, and then whether the agents of this one go there too.

use astreo_engine::{
	Agent, Command, default_database,
	link::{Invitation, LinkCommand, PairFailure, join},
	read_own_agents, see_own_agents,
};
use astreo_ui::{
	ActiveTheme, ButtonKind, Field, FieldEvent, IconName, TextExt, button, field_area, float, icon,
};
use gpui::{
	Context, Div, Entity, FocusHandle, Focusable, Render, Role, SharedString, Stateful,
	Subscription, Task, Window, div, prelude::*, px,
};

use super::welcome::devices::{agents_card, seen_agents};
use crate::{
	AppState, Changed, change_engine, chrome,
	state::Layer,
	text::{devices as text, welcome},
};

const WIDTH: f32 = 380.;

/// The same box for all that is asked here.
fn dialog(
	id: &'static str,
	label: &'static str,
	focus: &FocusHandle,
	cx: &gpui::App,
) -> Stateful<Div> {
	float(cx)
		.id(id)
		.role(Role::Dialog)
		.aria_label(label)
		.track_focus(focus)
		.w(px(WIDTH))
		.rounded(px(14.))
		.flex()
		.flex_col()
		.p(px(22.))
}

fn close(state: &Entity<AppState>, cx: &mut gpui::App) {
	state.update(cx, |state, cx| state.show_layer(None, cx));
}

enum Step {
	/// The person writes the address and the code.
	Writes,
	/// Something outside opened Astreo with them, or the person wrote them: nothing is done before
	/// the yes.
	Asks(Invitation),
	Joins(Invitation),
}

pub struct Joining {
	state: Entity<AppState>,
	focus: FocusHandle,
	field: Entity<Field>,
	step: Step,
	/// What was written is not an address and a code.
	is_wrong: bool,
	failure: Option<PairFailure>,
	joins: Task<()>,
	_subscriptions: [Subscription; 2],
}

impl Joining {
	pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
		let field = cx.new(|cx| {
			Field::new(window, cx)
				.label(text::address_and_code(cx))
				.placeholder("192.168.1.20:46916 482-916")
				.enter_sends()
		});
		let subscriptions = [
			cx.subscribe_in(&field, window, |this, _, event, window, cx| match event {
				FieldEvent::Changed => {
					this.is_wrong = false;
					cx.notify();
				}
				FieldEvent::Sent => this.read(window, cx),
				FieldEvent::Cancelled => close(&this.state, cx),
				_ => {}
			}),
			cx.subscribe_in(&state, window, |this, _, event, window, cx| {
				if *event == Changed::Invitation {
					this.hear(window, cx);
				}
			}),
		];
		let mut this = Self {
			state,
			focus: cx.focus_handle(),
			field,
			step: Step::Writes,
			is_wrong: false,
			failure: None,
			joins: Task::ready(()),
			_subscriptions: subscriptions,
		};
		this.hear(window, cx);
		this
	}

	/// Takes the address that Astreo was opened with, if there is one.
	fn hear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let invitation = self.state.update(cx, |state, _| state.invitation.take());
		if let Some(invitation) = invitation {
			self.ask(invitation, window, cx);
		}
	}

	fn ask(&mut self, invitation: Invitation, window: &mut Window, cx: &mut Context<Self>) {
		self.step = Step::Asks(invitation);
		self.failure = None;
		self.joins = Task::ready(());
		window.focus(&self.focus, cx);
		cx.notify();
	}

	fn read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		match self.field.read(cx).text().parse() {
			Ok(invitation) => self.ask(invitation, window, cx),
			Err(()) => {
				self.is_wrong = true;
				cx.notify();
			}
		}
	}

	fn join(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let Step::Asks(invitation) = &self.step else {
			return;
		};
		// The drawings have no computer behind, and must not touch the one of who looks at them.
		if chrome::is_drawing(cx) || crate::sampled() {
			return;
		}
		let invitation = *invitation;
		self.step = Step::Joins(invitation);
		self.failure = None;
		// It ends with the box, and then nobody waits here any more.
		let (wanted, is_wanted) = async_channel::bounded(1);
		let joined = cx.background_spawn(async move {
			let database = default_database().ok_or(PairFailure::Disk)?;
			let folder = database.parent().ok_or(PairFailure::Disk)?;
			join(folder, &invitation, &is_wanted).map(drop)
		});
		self.joins = cx.spawn_in(window, async move |this, cx| {
			let joined = joined.await;
			drop(wanted);
			this.update_in(cx, |this, window, cx| match joined {
				Ok(()) => change_engine(&this.state, Some(Layer::TakeAgents), window, cx),
				Err(failure) => {
					this.step = Step::Asks(invitation);
					this.failure = Some(failure);
					cx.notify();
				}
			})
			.ok();
		});
		cx.notify();
	}

	fn writes(&self, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		div()
			.flex()
			.flex_col()
			.child(
				field_area(&self.field, cx)
					.px(px(11.))
					.py(px(8.))
					.rounded(px(9.))
					.bg(theme.fill_2)
					.mono()
					.child(self.field.clone()),
			)
			.children(self.is_wrong.then(|| problem(text::not_an_address(cx), cx)))
			.child(
				buttons().child(self.no(cx)).child(
					button("go-on", welcome::go_on(cx))
						.kind(ButtonKind::Main)
						.disabled(self.field.read(cx).is_empty())
						.on_click(cx.listener(|this, _, window, cx| this.read(window, cx))),
				),
			)
	}

	fn asks(&self, invitation: &Invitation, joins: bool, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let working = self.state.read(cx).works_here();
		let what = match joins && invitation.is_asked_there() {
			true => text::say_yes_there(cx),
			false => text::same_code(cx),
		};
		let use_it = if joins {
			button("use-it", text::connecting(cx)).disabled(true)
		} else {
			button("use-it", text::use_it(cx))
				.on_click(cx.listener(|this, _, window, cx| this.join(window, cx)))
		};
		div()
			.flex()
			.flex_col()
			.child(
				div()
					.flex()
					.items_baseline()
					.justify_between()
					.px(px(14.))
					.py(px(11.))
					.rounded(px(10.))
					.bg(theme.fill_1)
					.mono()
					.text_color(theme.text_2)
					.child(invitation.address.to_string())
					.child(
						div()
							.type_size(17., 22.)
							.weight(600.)
							.text_color(theme.accent_ink)
							.child(invitation.code.to_string()),
					),
			)
			.child(div().mt(px(10.)).text_color(theme.text_2).child(what))
			.children(working.then(|| problem(text::stops_here(cx), cx)))
			.children((self.failure).map(|failure| problem(text::why_not(failure, cx), cx)))
			.child(
				buttons()
					.child(self.no(cx))
					.child(use_it.kind(ButtonKind::Main)),
			)
	}

	fn no(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
		button("not-now", text::not_now(cx))
			.on_click(cx.listener(|this, _, _, cx| close(&this.state, cx)))
	}
}

fn buttons() -> Div {
	div().mt(px(18.)).flex().justify_end().gap(px(8.))
}

fn problem(what: impl Into<SharedString>, cx: &gpui::App) -> Stateful<Div> {
	div()
		.id("problem")
		.role(Role::Alert)
		.mt(px(10.))
		.text_color(cx.theme().warn_ink)
		.child(what.into())
}

impl Focusable for Joining {
	fn focus_handle(&self, cx: &gpui::App) -> FocusHandle {
		match self.step {
			Step::Writes => self.field.focus_handle(cx),
			_ => self.focus.clone(),
		}
	}
}

impl Render for Joining {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let title = match self.step {
			Step::Writes => text::use_another(cx),
			_ => text::use_this_one(cx),
		};
		let inside = match &self.step {
			Step::Writes => self.writes(cx),
			Step::Asks(invitation) => self.asks(invitation, false, cx),
			Step::Joins(invitation) => self.asks(invitation, true, cx),
		};
		dialog("joining", title, &self.focus, cx)
			.child(icon(IconName::Mac).size(30.).stroke(0.95))
			.child(
				div()
					.mt(px(12.))
					.mb(px(14.))
					.type_size(17., 23.)
					.weight(600.)
					.child(title),
			)
			.child(inside)
	}
}

enum Agents {
	/// Each program, and how many there are of it.
	Seen(Vec<(Agent, usize)>),
	Going(Vec<(Agent, usize)>),
	/// The other computer has them.
	There(Vec<(Agent, usize)>),
}

fn count(agents: &[(Agent, usize)]) -> usize {
	agents.iter().map(|(_, count)| count).sum()
}

/// The agents that the person has in this computer, for the other one. They are only read after
/// the yes.
pub struct TakeAgents {
	state: Entity<AppState>,
	focus: FocusHandle,
	agents: Agents,
	/// How many were read and said.
	sent: usize,
	looks: Task<()>,
	_subscription: Subscription,
}

impl TakeAgents {
	pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
		let seen = cx.background_spawn(async { see_own_agents() });
		let looks = cx.spawn(async move |this, cx| {
			let seen = seen.await;
			this.update(cx, |this, cx| {
				if seen.is_empty() {
					return close(&this.state, cx);
				}
				this.agents = Agents::Seen(seen);
				cx.notify();
			})
			.ok();
		});
		Self {
			focus: cx.focus_handle(),
			agents: Agents::Seen(Vec::new()),
			sent: 0,
			looks,
			_subscription: cx.subscribe(&state, |this, state, event, cx| {
				if *event == Changed::Computer {
					this.see_arrived(&state, cx);
				}
			}),
			state,
		}
	}

	fn see_arrived(&mut self, state: &Entity<AppState>, cx: &mut Context<Self>) {
		let Agents::Going(going) = &self.agents else {
			return;
		};
		let devices = &state.read(cx).computer.devices;
		if self.sent > 0 && devices.iter().any(|it| it.agent_count == self.sent) {
			self.agents = Agents::There(going.clone());
			cx.notify();
		}
	}

	fn take(&mut self, cx: &mut Context<Self>) {
		let Agents::Seen(seen) = &self.agents else {
			return;
		};
		let seen = seen.clone();
		let agents: Vec<Agent> = seen.iter().map(|(agent, _)| *agent).collect();
		self.agents = Agents::Going(seen);
		let found = cx.background_spawn(async move { read_own_agents(&agents) });
		self.looks = cx.spawn(async move |this, cx| {
			let found = found.await;
			this.update(cx, |this, cx| {
				this.sent = found.len();
				// None of them could be read after all.
				if found.is_empty() {
					return close(&this.state, cx);
				}
				let state = this.state.read(cx);
				state.send(Command::Link(LinkCommand::Bring(found)));
			})
			.ok();
		});
		cx.notify();
	}
}

impl Focusable for TakeAgents {
	fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
		self.focus.clone()
	}
}

impl Render for TakeAgents {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let (Agents::Seen(agents) | Agents::Going(agents) | Agents::There(agents)) = &self.agents;
		if agents.is_empty() {
			return div().track_focus(&self.focus).into_any_element();
		}
		let counts = agents;
		let programs: Vec<Agent> = counts.iter().map(|(agent, _)| *agent).collect();
		let label = text::take_agents(cx);
		let leave = |id, label| {
			button(id, label).on_click(cx.listener(|this, _, _, cx| close(&this.state, cx)))
		};
		let (title, detail, foot) = match &self.agents {
			Agents::There(agents) => {
				let name = (self.state.read(cx).there.as_ref())
					.map_or_else(String::new, |there| there.name.clone());
				let taken = match count(agents) {
					1 => text::taken_one(&name, cx),
					count => text::taken(count, &name, cx),
				};
				let done = leave("done", text::done(cx)).kind(ButtonKind::Main);
				(taken, None, buttons().child(done))
			}
			agents => {
				let take = match agents {
					Agents::Going(_) => button("take", text::taking(cx)).disabled(true),
					_ => button("take", text::take(cx))
						.on_click(cx.listener(|this, _, _, cx| this.take(cx))),
				};
				let foot = buttons()
					.child(leave("no", text::no(cx)))
					.child(take.kind(ButtonKind::Main));
				(label.to_owned(), seen_agents(counts, cx), foot)
			}
		};
		let card = div()
			.child(agents_card(&programs, title, detail, None, cx).px(px(0.)))
			.child(foot);
		dialog("take-agents", label, &self.focus, cx)
			.child(card)
			.into_any_element()
	}
}
