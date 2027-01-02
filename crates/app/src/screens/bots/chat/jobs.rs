//! What a bot does by itself, and when. Here the person changes it without asking the bot.

use std::rc::Rc;

use astreo_engine::{
	BotId, JobId,
	bots::{BotCommand, Day, Hour, Job, JobChange, Measure, NewJob, Run, Schedule, Tells, View},
};
use astreo_ui::{
	ActiveTheme, ButtonKind, Field, FieldEvent, HintAlign, HintSide, IconName, Menu, TextExt,
	arrow, button, field_area, icon, icon_button, menu_item, segmented, select, switch,
};
use gpui::{
	App, Context, Div, ElementId, Entity, Focusable, Render, Role, Stateful, Subscription, Window,
	div, prelude::*, px, rems,
};

use super::{
	inner_line,
	week::{Given, Week},
};
use crate::{AppState, Changed, text::bots as text};

pub(super) struct Jobs {
	bot: BotId,
	state: Entity<AppState>,
	open: Option<JobId>,
	/// What the open task does, in the words the bot gets.
	what: Entity<Field>,
	/// The person asked to remove the open task, and has to say so once more.
	removing: bool,
	/// Where the person writes what a new task does.
	new: Entity<Field>,
	adding: bool,
	/// When the new task is to be done.
	new_when: Schedule,
	/// It stands where the tasks would be while there are none.
	week: Entity<Week>,
	/// The tasks there were when one was added, to open the new one when it comes.
	before: Option<Vec<JobId>>,
	_subscriptions: [Subscription; 4],
}

impl Jobs {
	pub(super) fn new(
		bot: BotId,
		state: Entity<AppState>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let what = cx.new(|cx| {
			Field::new(window, cx)
				.placeholder(text::what_to_do(cx))
				.type_size(13., 20.)
				.rows(2, 8)
		});
		let new = cx.new(|cx| {
			Field::new(window, cx)
				.placeholder(text::what_to_do(cx))
				.type_size(13., 20.)
				.rows(1, 4)
				.enter_sends()
		});
		let week = cx.new(|_| Week::new(bot, state.clone()));
		let subscriptions = [
			cx.subscribe_in(&week, window, |this, _, Given(when), window, cx| {
				this.start_adding(*when, window, cx);
			}),
			cx.subscribe_in(
				&state,
				window,
				move |this, _, event, window, cx| match event {
					Changed::Bot(id) if *id == bot => this.follow(window, cx),
					Changed::Time => cx.notify(),
					Changed::Settings => {
						for field in [&this.what, &this.new] {
							let says = text::what_to_do(cx);
							field.update(cx, |field, cx| field.set_placeholder(says, cx));
						}
						cx.notify();
					}
					_ => {}
				},
			),
			cx.subscribe_in(&what, window, |this, _, event, window, cx| match event {
				FieldEvent::Changed => this.write_what(cx),
				// Left empty, it is as it was.
				FieldEvent::Blurred => this.show_what(window, cx),
				_ => {}
			}),
			cx.subscribe_in(&new, window, |this, _, event, window, cx| match event {
				FieldEvent::Sent => this.add(window, cx),
				FieldEvent::Cancelled => this.stop_adding(window, cx),
				FieldEvent::Blurred if this.new.read(cx).is_empty() => {
					this.stop_adding(window, cx);
				}
				_ => {}
			}),
		];
		Self {
			bot,
			state,
			open: None,
			what,
			removing: false,
			new,
			adding: false,
			new_when: Schedule::OnDemand,
			week,
			before: None,
			_subscriptions: subscriptions,
		}
	}

	pub(super) fn toggle(&mut self, job: JobId, window: &mut Window, cx: &mut Context<Self>) {
		self.open = (self.open != Some(job)).then_some(job);
		self.removing = false;
		self.show_what(window, cx);
		cx.notify();
	}

	fn opened(&self, cx: &App) -> Option<std::sync::Arc<Job>> {
		let inside = self.state.read(cx).inside(self.bot);
		let open = self.open?;
		inside.jobs.iter().find(|job| job.id == open).cloned()
	}

	fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let inside = self.state.read(cx).inside(self.bot);
		if let Some(before) = &self.before {
			let new = inside.jobs.iter().find(|job| !before.contains(&job.id));
			if let Some(new) = new {
				(self.open, self.before) = (Some(new.id), None);
				self.show_what(window, cx);
			}
		}
		if !self.what.read(cx).focus_handle(cx).is_focused(window) {
			self.show_what(window, cx);
		}
		cx.notify();
	}

	fn show_what(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let what = self
			.opened(cx)
			.map_or_else(String::new, |job| job.what.clone());
		self.what.update(cx, |field, cx| {
			if field.text() != what {
				field.set_text(&what, window, cx);
			}
		});
	}

	fn write_what(&mut self, cx: &mut Context<Self>) {
		let what = self.what.read(cx).text();
		let Some(job) = self.opened(cx) else {
			return;
		};
		if !what.trim().is_empty() && what != job.what {
			self.change(job.id, JobChange::What(what), cx);
		}
	}

	fn change(&self, job: JobId, change: JobChange, cx: &App) {
		let bot = self.bot;
		self.state
			.read(cx)
			.send_bots(BotCommand::ChangeJob { bot, job, change });
	}

	fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let what = self.new.read(cx).text().trim().to_owned();
		if what.is_empty() {
			return;
		}
		let state = self.state.read(cx);
		let jobs = state
			.inside(self.bot)
			.jobs
			.iter()
			.map(|job| job.id)
			.collect();
		state.send_bots(BotCommand::AddJob {
			bot: self.bot,
			job: NewJob {
				name: name_from(&what),
				what,
				when: self.new_when,
				view: View::Sentence,
				tells: Tells::Always,
				runs: Vec::new(),
			},
		});
		self.before = Some(jobs);
		self.stop_adding(window, cx);
	}

	fn start_adding(&mut self, when: Schedule, window: &mut Window, cx: &mut Context<Self>) {
		(self.adding, self.new_when) = (true, when);
		self.new
			.update(cx, |field, cx| field.focus_handle(cx).focus(window, cx));
		cx.notify();
	}

	fn stop_adding(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		self.adding = false;
		self.new.update(cx, |field, cx| field.clear(window, cx));
		cx.notify();
	}

	fn job(&self, job: &Job, cx: &mut Context<Self>) -> Stateful<Div> {
		let theme = cx.theme();
		let id = job.id;
		let open = self.open == Some(id);
		let view = view_name(job.view, cx);
		let (name_color, quiet) = if job.on {
			(theme.text_1, theme.text_3)
		} else {
			(theme.text_3, theme.text_3)
		};
		let summary = div()
			.id("summary")
			.role(Role::Button)
			.aria_expanded(open)
			.tab_index(0)
			.flex()
			.items_center()
			.gap(px(10.))
			.min_h(px(54.))
			.pl(px(11.))
			.pr(px(60.))
			.focus_visible(|style| style.shadow(inner_line(theme.accent, 2.)))
			.child(
				div()
					.flex_none()
					.text_color(theme.text_3)
					.child(arrow("arrow", open, 12.)),
			)
			.child(
				div()
					.flex_1()
					.min_w_0()
					.child(
						div()
							.truncate()
							.type_size(13., 18.)
							.weight(550.)
							.text_color(name_color)
							.child(job.name.clone()),
					)
					.child(
						div()
							.truncate()
							.type_size(12., 17.)
							.text_color(quiet)
							.child(text::schedule(job.when, cx)),
					),
			)
			.child(
				div()
					.flex_none()
					.type_size(12., 16.)
					.text_color(theme.text_3)
					.child(view),
			)
			.on_click(cx.listener(move |this, _, window, cx| this.toggle(id, window, cx)));
		let this = cx.entity().downgrade();
		let on = switch("on", job.name.clone(), job.on, move |on, _, cx| {
			// It is over the row, which opens with a click.
			cx.stop_propagation();
			this.update(cx, |this, cx| this.change(id, JobChange::On(on), cx))
				.ok();
		});
		div()
			.id(("job", id.0 as u64))
			.relative()
			.border_t_1()
			.border_color(theme.line_1)
			.child(summary)
			.when(open, |row| row.child(self.inside(job, cx)))
			.child(div().absolute().top(px(18.)).right(px(16.)).child(on))
	}

	/// What the person can change of a task, and the last times it was done.
	fn inside(&self, job: &Job, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let id = job.id;
		let now = self.state.read(cx).now;
		let row = |name: &'static str, control: gpui::AnyElement| {
			div()
				.flex()
				.items_center()
				.gap(px(12.))
				.min_h(px(38.))
				.child(
					div()
						.flex_none()
						.w(rems(84. / 16.))
						.text_color(theme.text_3)
						.child(name),
				)
				.child(div().ml_auto().min_w_0().flex().child(control))
		};
		let weak = cx.entity().downgrade();
		let changes = Rc::new(move |change: JobChange, cx: &mut App| {
			weak.update(cx, |this, cx| this.change(id, change, cx)).ok();
		});
		let (when, shows, tells) = (changes.clone(), changes.clone(), changes);
		let when = schedule_menu(
			"when",
			job.when,
			move |schedule, _, cx| when(JobChange::When(schedule), cx),
			cx,
		);
		let views = [View::Chart, View::Card, View::Sentence];
		let views = views.map(|view| (view, view_name(view, cx).into(), None));
		let shows = segmented(
			"view",
			text::how_it_shows(cx),
			views,
			job.view,
			move |view, _, cx| shows(JobChange::View(view), cx),
			cx,
		);
		let choices = tells_choices(job).into_iter().map(|choice| {
			let tells = tells.clone();
			menu_item(tells_name(&choice, cx), {
				let choice = choice.clone();
				move |_, cx| tells(JobChange::Tells(choice.clone()), cx)
			})
			.chosen(choice == job.tells)
		});
		let tells_me =
			select("tells", text::tells_me(cx), tells_name(&job.tells, cx), cx).items(choices);
		let runs: Vec<_> = job
			.runs
			.iter()
			.take(3)
			.map(|run| times(run, now, cx))
			.collect();
		let remove = if self.removing {
			div()
				.flex()
				.gap(px(6.))
				.child(
					button("remove-sure", text::remove_job_sure(cx))
						.kind(ButtonKind::Danger)
						.height(28.)
						.on_click(cx.listener(move |this, _, _, cx| {
							let bot = this.bot;
							this.state
								.read(cx)
								.send_bots(BotCommand::RemoveJob { bot, job: id });
							(this.open, this.removing) = (None, false);
							cx.notify();
						})),
				)
				.child(
					icon_button("keep-it", IconName::Close, text::keep_it(cx))
						.size(28., 13.)
						.hint(HintSide::Above, HintAlign::Center)
						.on_click(cx.listener(|this, _, _, cx| {
							this.removing = false;
							cx.notify();
						})),
				)
		} else {
			div().child(
				button("remove", text::remove(cx))
					.kind(ButtonKind::Bare)
					.height(28.)
					.on_click(cx.listener(|this, _, _, cx| {
						this.removing = true;
						cx.notify();
					})),
			)
		};
		div()
			.pt(px(2.))
			.pr(px(16.))
			.pb(px(16.))
			.pl(px(33.))
			.child(
				writing(&self.what, cx)
					.min_h(px(58.))
					.child(self.what.clone()),
			)
			.child(
				div()
					.mt(px(8.))
					.child(row(text::when(cx), when.into_any_element()))
					.child(row(text::shows_it_in(cx), shows.into_any_element()))
					.child(row(text::tells_me(cx), tells_me.into_any_element())),
			)
			.when(!runs.is_empty(), |inside| {
				inside
					.child(
						div()
							.mt(px(10.))
							.mb(px(2.))
							.type_size(12., 16.)
							.text_color(theme.text_3)
							.child(text::last_times(cx)),
					)
					.children(runs)
			})
			.child(
				div()
					.flex()
					.gap(px(6.))
					.mt(px(10.))
					.child(button("do-now", text::do_job_now(cx)).height(28.).on_click(
						cx.listener(move |this, _, _, cx| {
							let bot = this.bot;
							this.state
								.read(cx)
								.send_bots(BotCommand::RunJob { bot, job: id });
						}),
					))
					.child(remove),
			)
	}
}

impl Render for Jobs {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme();
		let state = self.state.read(cx);
		let name = state.world.bot(self.bot).map(|bot| bot.name.clone());
		let inside = state.inside(self.bot);
		let jobs: Vec<_> = inside.jobs.iter().map(|job| self.job(job, cx)).collect();
		let empty = jobs.is_empty() && !self.adding;
		let head = div()
			.flex()
			.items_center()
			.gap(px(10.))
			.h(px(44.))
			.pl(px(16.))
			.pr(px(10.))
			.child(
				div()
					.min_w_0()
					.truncate()
					.weight(600.)
					.child(text::jobs_of(name.as_deref().unwrap_or_default(), cx)),
			)
			.when(!empty, |head| {
				head.child(
					div().flex_none().ml_auto().child(
						button("add", text::add(cx))
							.kind(ButtonKind::Bare)
							.height(24.)
							.on_click(cx.listener(|this, _, window, cx| {
								this.start_adding(Schedule::OnDemand, window, cx);
							})),
					),
				)
			});
		if empty {
			return div()
				.id("jobs")
				.size_full()
				.flex()
				.flex_col()
				.child(head.flex_none())
				.child(div().flex_1().min_h_0().child(self.week.clone()));
		}
		let when = (self.new_when != Schedule::OnDemand).then(|| {
			div()
				.mt(px(8.))
				.type_size(12., 16.)
				.text_color(theme.text_2)
				.child(text::schedule(self.new_when, cx))
		});
		div()
			.id("jobs")
			.size_full()
			.overflow_y_scroll()
			.child(head)
			.when(self.adding, |all| {
				all.child(
					div()
						.px(px(16.))
						.pb(px(14.))
						.child(writing(&self.new, cx).child(self.new.clone()))
						.children(when),
				)
			})
			.when(!jobs.is_empty(), |all| {
				all.child(div().border_b_1().border_color(theme.line_1).children(jobs))
			})
	}
}

/// The box of a field in the panel.
pub(super) fn writing(field: &Entity<Field>, cx: &App) -> Div {
	let theme = cx.theme();
	field_area(field, cx)
		.py(px(8.))
		.px(px(11.))
		.rounded(px(8.))
		.bg(theme.fill_1)
		.shadow(inner_line(theme.line_2, 1.))
}

/// One of the last times a task was done.
fn times(run: &Run, now: std::time::SystemTime, cx: &App) -> Div {
	let theme = cx.theme();
	let (glyph, color) = if run.good {
		(IconName::Check, theme.ok)
	} else {
		(IconName::Close, theme.bad)
	};
	let result = match &run.value {
		Some(value) => text::exact(value, cx),
		None if run.good => text::done(cx).to_owned(),
		None => text::failed(cx).to_owned(),
	};
	div()
		.flex()
		.items_center()
		.gap(px(9.))
		.min_h(px(28.))
		.text_color(theme.text_2)
		.child(icon(glyph).size(13.).color(color))
		.child(text::day_and_time(run.at, now, false, cx))
		.child(div().ml_auto().tabular().child(result))
}

fn view_name(view: View, cx: &App) -> &'static str {
	match view {
		View::Chart => text::view_chart(cx),
		View::Card => text::view_card(cx),
		View::Sentence => text::view_sentence(cx),
	}
}

fn tells_name(tells: &Tells, cx: &App) -> String {
	match tells {
		Tells::Always => text::tells_always(cx).to_owned(),
		Tells::Failing => text::tells_failing(cx).to_owned(),
		Tells::Over(limit) => text::tells_over(&text::measure(limit, cx), cx),
	}
}

/// When it can call the person. The limits are round numbers over what it usually gives.
fn tells_choices(job: &Job) -> Vec<Tells> {
	let values = job
		.runs
		.iter()
		.take(14)
		.filter_map(|run| run.value.as_ref());
	let highest = values.max_by(|a, b| a.amount.total_cmp(&b.amount));
	let mut limits: Vec<Measure> = highest
		.into_iter()
		.flat_map(|highest| {
			[1., 1.5, 3.].map(|times| Measure {
				amount: round_over(highest.amount * times),
				unit: highest.unit.clone(),
			})
		})
		.collect();
	if let Tells::Over(limit) = &job.tells {
		limits.push(limit.clone());
	}
	limits.sort_by(|a, b| a.amount.total_cmp(&b.amount));
	limits.dedup();
	let limits = limits.into_iter().map(Tells::Over);
	[Tells::Always, Tells::Failing]
		.into_iter()
		.chain(limits)
		.collect()
}

/// The first round number that is not under `amount`: 2.6 gives 3, and 38 gives 40.
fn round_over(amount: f64) -> f64 {
	if !amount.is_finite() || amount <= 0. {
		return 1.;
	}
	let scale = 10_f64.powf(amount.log10().floor());
	let steps = [1., 1.5, 2., 3., 4., 5., 6., 8., 10.];
	let step = steps.into_iter().find(|step| step * scale >= amount);
	step.unwrap_or(10.) * scale
}

/// The times a task can have. Any other is for the person to ask the bot, and then it is here too.
pub(super) fn schedule_menu(
	id: impl Into<ElementId>,
	chosen: Schedule,
	choose: impl Fn(Schedule, &mut Window, &mut App) + 'static,
	cx: &App,
) -> Menu {
	let choose = Rc::new(choose);
	let items = schedules(chosen).into_iter().map(|schedule| {
		let choose = choose.clone();
		menu_item(text::schedule(schedule, cx), move |window, cx| {
			choose(schedule, window, cx);
		})
		.chosen(schedule == chosen)
	});
	select(id, text::when(cx), text::schedule(chosen, cx), cx).items(items)
}

fn schedules(chosen: Schedule) -> Vec<Schedule> {
	let (morning, night) = (Hour::new(9, 0), Hour::new(3, 0));
	let mut all = vec![
		Schedule::OnDemand,
		Schedule::Every { minutes: 10 },
		Schedule::Every { minutes: 60 },
		Schedule::Daily { at: night },
		Schedule::Daily { at: morning },
		Schedule::Weekdays { at: morning },
		Schedule::Weekly {
			day: Day::Monday,
			at: morning,
		},
		Schedule::Weekly {
			day: Day::Friday,
			at: Hour::new(17, 0),
		},
	];
	if !all.contains(&chosen) {
		all.insert(0, chosen);
	}
	all
}

/// A name for a task, from the first words of what it does.
fn name_from(what: &str) -> String {
	const MOST: usize = 40;
	let line = what.lines().next().unwrap_or_default().trim();
	let line = line.trim_end_matches(['.', ',', ';', ':']);
	if line.chars().count() <= MOST {
		return line.to_owned();
	}
	let mut name = String::new();
	for word in line.split_whitespace() {
		if name.chars().count() + word.chars().count() >= MOST {
			break;
		}
		if !name.is_empty() {
			name.push(' ');
		}
		name.push_str(word);
	}
	if name.is_empty() {
		name = line.chars().take(MOST).collect();
	}
	name.trim_end_matches(['.', ',', ';', ':']).to_owned() + "…"
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn limits_are_round_and_never_under_what_it_gives() {
		for (amount, over) in [(2.6, 3.), (3., 3.), (38., 40.), (0.07, 0.08), (0., 1.)] {
			let given = round_over(amount);
			assert!((given - over).abs() < 1e-9, "{amount} gave {given}");
		}
	}

	#[test]
	fn a_task_is_named_after_its_first_words() {
		assert_eq!(name_from("Mira la web.\nY dime."), "Mira la web");
		let long = name_from("Paga un pedido de prueba y mide los segundos que tarda");
		assert_eq!(long, "Paga un pedido de prueba y mide los…");
		assert_eq!(name_from(&"ñ".repeat(60)).chars().count(), 41);
	}
}
