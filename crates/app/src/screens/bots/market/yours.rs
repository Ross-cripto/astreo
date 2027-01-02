//! The agents the person already had, and the question before reading them.

use std::sync::Arc;

use astreo_engine::{Agent, AgentRequest, Agents, Command, Found, Machine, Side, compare};
use astreo_ui::{
	ActiveTheme, ButtonKind, IconName, TextExt, agent_mark, button, card, icon, segmented, tile,
};
use gpui::{
	AnyElement, App, Context, Div, KeyDownEvent, Role, SharedString, Stateful, Window, div,
	prelude::*, px, white,
};

use super::{MOST_LINES, MarketScreen, column, file_box, instructions, matches, scroll};
use crate::{
	look,
	screens::bots::agents::machine_name,
	state::Screen,
	text::{agents as words, plain},
};

impl MarketScreen {
	/// Asks before reading the agents of the other tools.
	fn permission(
		&mut self,
		agents: &Agents,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> AnyElement {
		if !self.asked {
			self.asked = true;
			self.focus.focus(window, cx);
		}
		let theme = cx.theme();
		let chosen: Vec<Agent> = agents
			.installed
			.iter()
			.map(|installed| installed.tool)
			.filter(|tool| !self.left_out.contains(tool))
			.collect();
		let rows = agents.installed.iter().enumerate().map(|(n, installed)| {
			let tool = installed.tool;
			let on = !self.left_out.contains(&tool);
			div()
				.id(("source", n))
				.role(Role::Switch)
				.aria_label(tool.program())
				.tab_index(0)
				.flex()
				.items_center()
				.gap(px(14.))
				.h(px(74.))
				.pl(px(16.))
				.pr(px(18.))
				.when(n > 0, |row| row.border_t_1().border_color(theme.line_1))
				.on_click(cx.listener(move |screen, _, _, cx| {
					match screen.left_out.iter().position(|&left| left == tool) {
						Some(at) => {
							screen.left_out.remove(at);
						}
						None => screen.left_out.push(tool),
					}
					cx.notify();
				}))
				.child(
					div()
						.size(px(40.))
						.flex_none()
						.flex()
						.items_center()
						.justify_center()
						.rounded(px(11.))
						.bg(theme.fill_2)
						.child(agent_mark(look::mark(tool), 20., !on, cx)),
				)
				.child(
					div()
						.flex_1()
						.min_w_0()
						.child(div().type_size(15., 20.).weight(550.).child(tool.program()))
						.child(
							div()
								.truncate()
								.mono()
								.type_size(12.5, 18.)
								.text_color(theme.text_3)
								.child(installed.folder.clone()),
						),
				)
				.child(
					div()
						.w(px(30.))
						.h(px(18.))
						.flex_none()
						.flex()
						.items_center()
						.px(px(2.))
						.rounded_full()
						.bg(if on { theme.accent_fill } else { theme.fill_3 })
						.when(on, |switch| switch.justify_end())
						.child(div().size(px(14.)).rounded_full().bg(white())),
				)
		});
		let not_now = self.go(Screen::Agents);
		let bring = {
			let (state, chosen) = (self.state.clone(), chosen.clone());
			move |cx: &mut App| {
				if !chosen.is_empty() {
					state
						.read(cx)
						.send(Command::Agents(AgentRequest::Allow(chosen.clone())));
				}
			}
		};
		let (enter, focus) = (bring.clone(), self.focus.clone());
		scroll("permission")
			.track_focus(&self.focus)
			.on_key_down(move |event: &KeyDownEvent, window, cx| {
				// On a switch or on «not now» it is for them, and not a yes.
				if event.keystroke.key == "enter" && focus.is_focused(window) {
					enter(cx);
				}
			})
			.flex()
			.flex_col()
			.items_center()
			.child(
				column(560.)
					.my_auto()
					.flex_none()
					.flex()
					.flex_col()
					.items_center()
					.py(px(32.))
					.child(astreo_ui::bot(
						"helper",
						astreo_ui::BotShape::Ball,
						astreo_ui::BotColor::LAVENDER,
						52.,
					))
					.child(
						div()
							.mt(px(18.))
							.text_center()
							.type_size(28., 34.)
							.weight(600.)
							.letter_spacing(-0.02)
							.child(words::bring_them_question(cx)),
					)
					.child(
						div()
							.mt(px(6.))
							.type_size(15., 21.)
							.text_color(theme.text_2)
							.child(words::only_read(cx)),
					)
					.child(
						card(cx)
							.mt(px(26.))
							.w_full()
							.rounded(px(16.))
							.children(rows),
					)
					.child(
						div()
							.mt(px(30.))
							.flex()
							.gap(px(10.))
							.child(
								button("not-now", words::not_now(cx))
									.kind(ButtonKind::Bare)
									.height(40.)
									.on_click(move |_, _, cx| not_now(cx)),
							)
							.child(
								button("bring", words::bring_them(cx))
									.kind(ButtonKind::Main)
									.height(40.)
									.key("↵")
									.on_click(move |_, _, cx| bring(cx)),
							),
					),
			)
			.into_any_element()
	}

	pub(super) fn yours(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
		let agents = self.state.read(cx).agents.clone();
		if !agents.installed.is_empty() && agents.installed.iter().all(|i| !i.allowed) {
			return self.permission(&agents, window, cx);
		}
		self.asked = false;
		let search = self.search_box(words::by_name(cx), false, cx);
		let theme = cx.theme();
		let has = |machine| agents.found.iter().any(|found| found.machine == machine);
		let filter = (has(Machine::Mac) && has(Machine::Pc)).then(|| {
			let screen = cx.entity();
			div().w(px(168.)).flex_none().mr(px(-9.)).child(segmented(
				"machine",
				words::which_machine(cx),
				[
					(None, words::everywhere(cx).into(), None),
					(Some(Machine::Mac), "Mac".into(), None),
					(Some(Machine::Pc), "PC".into(), None),
				],
				self.machine,
				move |machine, _, cx| {
					screen.update(cx, |screen, cx| {
						screen.machine = machine;
						cx.notify();
					})
				},
				cx,
			))
		});

		// One agent may be in several places: it is listed where it was first found.
		let mut agents_by_name: Vec<(String, Vec<Arc<Found>>)> = Vec::new();
		let mut ordered: Vec<&Arc<Found>> = agents.found.iter().collect();
		ordered.sort_by_key(|found| (found.project.as_ref().map(|p| p.0), found.tool as usize));
		for found in ordered {
			let name = plain(&found.name);
			match agents_by_name.iter_mut().find(|known| known.0 == name) {
				Some((_, places)) => places.push(found.clone()),
				None => agents_by_name.push((name, vec![found.clone()])),
			}
		}
		agents_by_name.retain(|(_, places)| {
			places.iter().any(|found| {
				self.machine.is_none_or(|machine| found.machine == machine)
					&& matches(&self.query, &[&found.name, &found.summary])
			})
		});

		let mut groups: Vec<(String, Vec<(usize, &Vec<Arc<Found>>)>)> = Vec::new();
		for (n, (_, places)) in agents_by_name.iter().enumerate() {
			let folder = &places[0].folder;
			match groups.iter_mut().find(|group| group.0 == *folder) {
				Some((_, rows)) => rows.push((n, places)),
				None => groups.push((folder.clone(), vec![(n, places)])),
			}
		}
		let sections: Vec<AnyElement> = groups
			.iter()
			.map(|(folder, rows)| {
				let first = &rows[0].1[0];
				let (picture, title) = match &first.project {
					Some((_, name, look)) => (
						tile(look::tile(*look), 18.).into_any_element(),
						name.clone(),
					),
					None => (
						agent_mark(look::mark(first.tool), 16., false, cx).into_any_element(),
						first.tool.program().to_owned(),
					),
				};
				let count = rows.len().to_string();
				let rows: Vec<AnyElement> = rows
					.iter()
					.enumerate()
					.map(|(at, (n, places))| self.row(*n, places, at == 0, cx))
					.collect();
				div()
					.mt(px(15.))
					.child(
						group_header(picture, title, folder, theme).child(
							div()
								.ml_auto()
								.text_color(theme.text_3)
								.tabular()
								.child(count),
						),
					)
					.child(card(cx).rounded(px(14.)).overflow_hidden().children(rows))
					.into_any_element()
			})
			.collect();

		// Tools that appeared after the person answered, or were left out.
		let closed = agents
			.installed
			.iter()
			.filter(|installed| !installed.allowed)
			.map(|installed| {
				let mut allowed: Vec<Agent> = agents
					.installed
					.iter()
					.filter(|known| known.allowed)
					.map(|known| known.tool)
					.collect();
				allowed.push(installed.tool);
				let state = self.state.clone();
				group_header(
					agent_mark(look::mark(installed.tool), 16., false, cx).into_any_element(),
					installed.tool.program().to_owned(),
					&installed.folder,
					theme,
				)
				.mt(px(15.))
				.child(
					div().ml_auto().child(
						button(
							("bring-one", installed.tool as usize),
							words::bring_them(cx),
						)
						.on_click(move |_, _, cx| {
							state
								.read(cx)
								.send(Command::Agents(AgentRequest::Allow(allowed.clone())));
						}),
					),
				)
			});

		let note: Option<SharedString> = if agents.installed.is_empty() {
			(!agents.looking).then(|| words::no_tools(cx).into())
		} else if !sections.is_empty() {
			None
		} else if agents.looking {
			Some(words::looking(cx).into())
		} else if !agents.found.is_empty() {
			Some(words::nothing_matches(cx).into())
		} else {
			Some(words::none_there(cx).into())
		};
		let unread = (agents.skipped > 0).then(|| {
			div()
				.mt(px(15.))
				.px(px(2.))
				.text_color(theme.text_3)
				.child(words::files_unread(agents.skipped, cx))
		});
		scroll("yours")
			.pt(px(22.))
			.pb(px(24.))
			.child(
				column(928.)
					.child(search.children(filter))
					.children(sections)
					.children(closed)
					.children(note.map(|note| {
						div()
							.mt(px(26.))
							.px(px(2.))
							.text_color(theme.text_3)
							.child(note)
					}))
					.children(unread),
			)
			.into_any_element()
	}

	fn row(&self, n: usize, places: &[Arc<Found>], first: bool, cx: &Context<Self>) -> AnyElement {
		let theme = cx.theme();
		let now = self.state.read(cx).now;
		let found = &places[0];
		let used = places.iter().any(|found| found.in_use);
		let name = plain(&found.name);
		let open = self.expanded.as_ref().is_some_and(|e| plain(e) == name);
		let newest = places
			.iter()
			.max_by_key(|found| found.modified)
			.unwrap_or(found);
		let state = self.state.clone();
		let path = newest.path.clone();
		let add = move |cx: &mut App| {
			state
				.read(cx)
				.send(Command::Agents(AgentRequest::AddFound(path.clone())));
		};
		let date = |found: &Found| {
			div()
				.w(px(48.))
				.flex_none()
				.flex()
				.justify_end()
				.whitespace_nowrap()
				.text_px(12.)
				.text_color(theme.text_3)
				.children(found.modified.map(|at| words::changed(at, now, cx)))
		};
		let machine = |found: &Found| {
			div()
				.w(px(56.))
				.flex_none()
				.child(machine_name(found.machine, cx))
		};
		let act = div().w(px(66.)).flex_none().flex().justify_end();
		let act = if used {
			act.items_center()
				.gap(px(5.))
				.whitespace_nowrap()
				.text_px(12.)
				.text_color(theme.text_3)
				.child(icon(IconName::Check).size(12.))
				.child(words::in_use(cx))
		} else if open {
			act
		} else {
			let add = add.clone();
			act.child(
				button(("use", n), words::use_it(cx)).on_click(move |_, _, cx| {
					cx.stop_propagation();
					add(cx);
				}),
			)
		};
		let title = found.name.clone();
		let line = div()
			.id(("found", n))
			.role(Role::Button)
			.aria_label(SharedString::from(found.name.clone()))
			.aria_expanded(open)
			.tab_index(0)
			.flex()
			.items_center()
			.gap(px(13.))
			.h(px(46.))
			.pl(px(16.))
			.pr(px(12.))
			.on_click(cx.listener(move |screen, _, _, cx| screen.expand(&title, cx)))
			.child(look::face(("found-face", n), found.face, 30.))
			.child(
				div()
					.max_w(px(260.))
					.truncate()
					.type_size(14., 20.)
					.weight(600.)
					.child(found.name.clone()),
			)
			.child(
				div()
					.flex_1()
					.min_w_0()
					.truncate()
					.text_color(theme.text_2)
					.child(found.summary.clone()),
			)
			.when(!open, |line| line.child(machine(found)).child(date(found)))
			.when(!open, |line| line.child(act));

		let body = open.then(|| {
			let several = places.len() > 1;
			let lines = places.iter().map(|found| {
				div()
					.flex()
					.items_center()
					.gap(px(9.))
					.h(px(30.))
					.child(agent_mark(look::mark(found.tool), 13., false, cx))
					.child(
						div()
							.flex_1()
							.min_w_0()
							.truncate()
							.mono()
							.text_px(12.5)
							.child(found.shown.clone()),
					)
					.child(machine(found))
					.child(date(found).ml(px(4.)).mr(px(75.)))
			});
			let use_one = (!used).then(|| {
				let label = if several {
					words::use_newest(cx)
				} else {
					words::use_it(cx)
				};
				button("use-open", label)
					.kind(ButtonKind::Main)
					.height(28.)
					.on_click(move |_, _, cx| add(cx))
			});
			let toggle = |differences: bool| {
				cx.listener(move |screen, _, _, cx| {
					let was = if differences {
						screen.differences
					} else {
						screen.instructions
					};
					screen.differences = differences && !was;
					screen.instructions = !differences && !was;
					cx.notify();
				})
			};
			div()
				.pl(px(59.))
				.pr(px(16.))
				.pb(px(14.))
				.when(several, |body| {
					body.child(
						div()
							.type_size(12., 18.)
							.text_color(theme.text_3)
							.child(words::in_places(places.len(), cx)),
					)
				})
				.children(lines)
				.child(
					div()
						.flex()
						.flex_wrap()
						.gap(px(8.))
						.mt(px(12.))
						.children(use_one)
						.when(several, |buttons| {
							buttons.child(
								button("differences", words::see_differences(cx))
									.height(28.)
									.on_click(toggle(true)),
							)
						})
						.child(
							button("instructions", words::read_instructions(cx))
								.height(28.)
								.on_click(toggle(false)),
						),
				)
				.when(self.instructions, |body| {
					body.child(div().mt(px(10.)).child(instructions(&newest.manual, cx)))
				})
				.when(self.differences && several, |body| {
					body.child(div().mt(px(10.)).child(differences(places, cx)))
				})
		});
		div()
			.when(!first, |row| row.border_t_1().border_color(theme.line_1))
			.when(open, |row| row.bg(theme.fill_1))
			.child(line)
			.children(body)
			.into_any_element()
	}
}

fn group_header(picture: AnyElement, title: String, folder: &str, theme: &astreo_ui::Theme) -> Div {
	div()
		.flex()
		.items_center()
		.gap(px(9.))
		.h(px(32.))
		.px(px(2.))
		.child(picture)
		.child(
			div()
				.type_size(14., 20.)
				.weight(600.)
				.whitespace_nowrap()
				.child(title),
		)
		.child(
			div()
				.min_w_0()
				.truncate()
				.mono()
				.text_px(12.5)
				.text_color(theme.text_3)
				.child(folder.to_owned()),
		)
}

/// What changes from the oldest place to the newest.
fn differences(places: &[Arc<Found>], cx: &App) -> Stateful<Div> {
	let theme = cx.theme();
	let mut by_age: Vec<&Arc<Found>> = places.iter().collect();
	by_age.sort_by_key(|found| found.modified);
	let (old, new) = (by_age[0], by_age[by_age.len() - 1]);
	let whole = |found: &Found| {
		let manual = &found.manual;
		[
			found.summary.as_str(),
			&manual
				.model
				.as_deref()
				.map_or(String::new(), |model| words::asks_for_model(model, cx)),
			&manual.tools.as_ref().map_or(String::new(), |tools| {
				words::asks_to_use(&tools.join(", "), cx)
			}),
			&manual.instructions,
		]
		.join("\n")
	};
	let (before, after) = (whole(old), whole(new));
	let compared = compare(&before, &after);
	if compared.iter().all(|(side, _)| *side == Side::Both) {
		return file_box("differences-box", cx)
			.text_color(theme.text_3)
			.child(words::same_in_both(cx));
	}
	let lines = compared.into_iter().take(MOST_LINES).map(|(side, line)| {
		let (sign, ground) = match side {
			Side::Both => (" ", None),
			Side::Before => ("−", Some(theme.bad_line)),
			Side::After => ("+", Some(theme.ok_line)),
		};
		div()
			.flex()
			.gap(px(8.))
			.when_some(ground, |row, ground| row.bg(ground))
			.child(div().flex_none().w(px(8.)).child(sign))
			.child(div().min_w_0().child(line.to_owned()))
	});
	file_box("differences-box", cx).children(lines)
}

#[cfg(test)]
mod tests {
	use std::time::{Duration, Instant};

	use astreo_engine::{Data, Engine, sample};
	use gpui::{KeyUpEvent, Keystroke, TestAppContext};

	use super::*;
	use crate::state::MarketPage;

	#[gpui::test]
	fn the_enter_of_a_switch_is_not_a_yes(cx: &mut TestAppContext) {
		cx.executor().allow_parking();
		let data = Data {
			agents: sample::agents::newcomer(),
			..Data::default()
		};
		let state = cx.update(|cx| {
			crate::prepare(cx);
			crate::start(Engine::start(data), cx)
		});
		let of_window = state.clone();
		let (market, cx) = cx.add_window_view(|window, cx| {
			MarketScreen::new(MarketPage::Yours, of_window, window, cx)
		});
		let start = Instant::now();
		let allowed = |cx: &mut gpui::VisualTestContext| {
			cx.run_until_parked();
			state.read_with(cx, |state, _| {
				let installed = state.agents.installed.iter();
				installed.map(|it| it.allowed).collect::<Vec<_>>()
			})
		};
		while allowed(cx).is_empty() {
			assert!(start.elapsed() < Duration::from_secs(5), "nothing came");
			std::thread::sleep(Duration::from_millis(2));
		}
		cx.update(|window, cx| window.focus_next(cx));
		cx.simulate_keystrokes("enter");
		let keystroke = Keystroke::parse("enter").unwrap();
		cx.simulate_event(KeyUpEvent { keystroke });
		market.read_with(cx, |market, _| assert_eq!(market.left_out.len(), 1));

		market.update_in(cx, |market, window, cx| market.focus.focus(window, cx));
		cx.simulate_keystrokes("enter");
		while !allowed(cx).contains(&true) {
			assert!(start.elapsed() < Duration::from_secs(5), "no yes came");
			std::thread::sleep(Duration::from_millis(2));
		}
		assert_eq!(allowed(cx), [false, true]);
	}
}
