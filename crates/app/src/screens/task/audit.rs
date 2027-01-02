//! What the agent did and what was checked of it, in sections that open.

use std::{
	collections::HashSet,
	path::{Component, Path, PathBuf},
	sync::Arc,
};

use astreo_engine::{
	Command, Review, ReviewCommand, TaskId,
	audit::{Audit, Check, CheckKind, Checked, Count, Doubt, Looked, Opened, Proof, Run},
	limits::Act,
};
use astreo_ui::{
	ActiveTheme, HintAlign, HintSide, IconName, TextExt, Tone, agent_mark, badge, counts, icon,
	icon_button, inline_code, piece, rich,
};
use gpui::{
	AnyElement, App, Context, Div, Entity, EventEmitter, Hsla, Render, Role, Subscription, Window,
	div, prelude::*, px,
};

use super::{chat::preview, empty};
use crate::{
	AppState, Changed, look,
	marks::{self, Mark},
	text::{common, harness::name_of, review as text},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
	Unchecked,
	Checked,
	Changed,
	Decided,
	Limits,
}

pub enum AuditEvent {
	/// The person wants to read a file of the changes, or all of them.
	Read(Option<String>),
}

pub struct AuditView {
	task: TaskId,
	state: Entity<AppState>,
	open: HashSet<Section>,
	/// Whose output is in sight, by the name of its row.
	outputs: HashSet<String>,
	_subscription: Subscription,
}

impl EventEmitter<AuditEvent> for AuditView {}

/// What a section says without opening it.
struct Summary {
	section: Section,
	mark: AnyElement,
	name: String,
	datum: Option<AnyElement>,
}

impl AuditView {
	pub fn new(task: TaskId, state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
		let subscription = cx.subscribe(&state, move |_, _, event, cx| match event {
			Changed::Review(id) if *id == task => cx.notify(),
			Changed::World | Changed::Time => cx.notify(),
			_ => {}
		});
		Self {
			task,
			state,
			open: HashSet::from([Section::Unchecked]),
			outputs: HashSet::new(),
			_subscription: subscription,
		}
	}

	#[cfg(feature = "sample")]
	pub fn open_all(&mut self, cx: &mut Context<Self>) {
		use Section::{Changed, Checked, Decided, Limits, Unchecked};
		self.open = HashSet::from([Unchecked, Checked, Changed, Decided, Limits]);
		cx.notify();
	}

	fn send(&self, command: ReviewCommand, cx: &App) {
		self.state
			.read(cx)
			.send(Command::Review(self.task, command));
	}

	fn header(&self, audit: &Audit, cx: &App) -> Div {
		let theme = cx.theme();
		let time = capital(&common::since(audit.at, self.state.read(cx).now, cx));
		let worked = audit.worked.as_secs();
		let mut when = if worked > 0 {
			text::after_work(&time, &common::lasted(worked, cx), cx)
		} else {
			time
		};
		if audit.behind {
			when = format!("{when}. {}", text::kept_changing(cx));
		}
		div()
			.flex_none()
			.pt(px(18.))
			.px(px(24.))
			.pb(px(14.))
			.child(
				div()
					.type_size(15., 21.)
					.weight(600.)
					.text_balance()
					.line_clamp(3)
					.child(audit.asked.clone()),
			)
			.child(
				div()
					.mt(px(5.))
					.small()
					.text_color(theme.text_3)
					.child(when),
			)
	}

	/// The line of a section, which opens it.
	fn summary(&self, summary: Summary, cx: &mut Context<Self>) -> impl IntoElement + use<> {
		let theme = cx.theme();
		let Summary {
			section,
			mark,
			name,
			datum,
		} = summary;
		let open = self.open.contains(&section);
		let chevron = if open {
			IconName::ChevronDown
		} else {
			IconName::ChevronRight
		};
		let doubts = section == Section::Unchecked;
		div()
			.id(("section", section as usize))
			.role(Role::Button)
			.aria_label(name.clone())
			.aria_expanded(open)
			.tab_index(0)
			.flex()
			.items_center()
			.gap(px(10.))
			.h(px(if doubts { 44. } else { 38. }))
			.px(px(12.))
			.rounded(px(if doubts { 12. } else { 9. }))
			.when(!doubts, |line| line.hover(|style| style.bg(theme.fill_1)))
			.focus_visible(|style| style.bg(theme.fill_1))
			.child(mark)
			.child(
				div()
					.weight(if doubts { 600. } else { 500. })
					.when(doubts, |name| name.text_color(theme.warn_ink))
					.whitespace_nowrap()
					.child(name),
			)
			.child(
				div()
					.ml_auto()
					.flex_none()
					.flex()
					.items_center()
					.gap(px(6.))
					.type_size(12., 16.)
					.tabular()
					.text_color(theme.text_2)
					.children(datum),
			)
			.child(icon(chevron).size(12.).color(theme.text_3))
			.on_click(cx.listener(move |this, _, _, cx| {
				if !this.open.remove(&section) {
					this.open.insert(section);
				}
				cx.notify();
			}))
	}

	fn section(
		&self,
		summary: Summary,
		rows: impl FnOnce(&Self, &mut Context<Self>) -> Vec<AnyElement>,
		cx: &mut Context<Self>,
	) -> Div {
		let open = self.open.contains(&summary.section);
		div()
			.flex_none()
			.child(self.summary(summary, cx))
			.when(open, |section| {
				section.child(
					div()
						.pl(px(37.))
						.pr(px(12.))
						.pb(px(10.))
						.type_size(13., 18.)
						.children(rows(self, cx)),
				)
			})
	}

	fn unchecked(&self, audit: &Audit, cx: &mut Context<Self>) -> Option<Div> {
		if audit.unchecked.is_empty() {
			return None;
		}
		let theme = cx.theme();
		let summary = Summary {
			section: Section::Unchecked,
			mark: icon(IconName::Warning)
				.size(15.)
				.color(theme.warn_ink)
				.into_any_element(),
			name: text::unchecked(audit.unchecked.len(), cx),
			datum: None,
		};
		let all_asked = audit.unchecked.iter().all(|doubt| doubt.asked);
		let check = (!all_asked).then(|| {
			div()
				.id("check")
				.role(Role::Button)
				.aria_label(text::check(cx))
				.tab_index(0)
				.absolute()
				.top(px(9.))
				.right(px(38.))
				.flex()
				.items_center()
				.h(px(26.))
				.px(px(11.))
				.rounded(px(7.))
				.bg(theme.warn_soft)
				.text_color(theme.warn_ink)
				.weight(500.)
				.hover(|style| style.bg(theme.warn.opacity(0.22)))
				.focus_visible(|style| style.bg(theme.warn.opacity(0.22)))
				.child(text::check(cx))
				.on_click(cx.listener(|this, _, _, cx| {
					cx.stop_propagation();
					this.send(ReviewCommand::Check(None), cx);
				}))
		});
		let rows = |this: &Self, cx: &mut Context<Self>| {
			let doubts = audit.unchecked.iter().enumerate();
			doubts
				.map(|(index, doubt)| {
					let (what, detail, run) = match &doubt.doubt {
						Doubt::Said(note) => (note.what.clone(), note.detail.clone(), None),
						Doubt::Unproven(note) => {
							(note.what.clone(), text::unproven(cx).to_owned(), None)
						}
						Doubt::Old(proof) => (
							check_name(&proof.check, cx),
							text::changed_since(cx).to_owned(),
							Some(&proof.run),
						),
						Doubt::Failed(proof) => (
							kind_name(proof.check.kind, cx).to_owned(),
							how_bad(&proof.check, cx),
							Some(&proof.run),
						),
						Doubt::NothingRan => {
							(text::nothing_ran(cx).to_owned(), String::new(), None)
						}
						Doubt::Guardrail(looked) => (
							name_of(&looked.name, cx),
							why_not(looked, cx),
							Some(&looked.run),
						),
					};
					let ask = if doubt.asked {
						div().child(text::asked_for(cx)).into_any_element()
					} else {
						this.only_this(index, doubt.key.clone(), cx)
					};
					let name = format!("unchecked {}", doubt.key);
					let runs: Vec<_> = run.into_iter().cloned().collect();
					this.row(name, what, detail, &runs, ask, cx)
				})
				.collect()
		};
		Some(
			self.section(summary, rows, cx)
				.relative()
				.mb(px(8.))
				.rounded(px(12.))
				.bg(theme.warn_ground)
				.children(check),
		)
	}

	/// Asks for one doubt. In sight only over its row, or with the keyboard on it.
	fn only_this(&self, index: usize, key: String, cx: &mut Context<Self>) -> AnyElement {
		let theme = cx.theme();
		div()
			.id(("only-this", index))
			.role(Role::Button)
			.aria_label(text::only_this(cx))
			.tab_index(0)
			.mr(px(-4.))
			.flex()
			.items_center()
			.h(px(22.))
			.px(px(8.))
			.rounded(px(6.))
			.bg(theme.fill_2)
			.text_color(theme.text_1)
			.weight(500.)
			.opacity(0.)
			.group_hover("row", |style| style.opacity(1.))
			.hover(|style| style.bg(theme.fill_3))
			.focus_visible(|style| style.opacity(1.))
			.child(text::only_this(cx))
			.on_click(cx.listener(move |this, _, _, cx| {
				this.send(ReviewCommand::Check(Some(key.clone())), cx);
			}))
			.into_any_element()
	}

	/// A fact in its words, what can be done with it at the right and, if the person asked for it,
	/// what was written when it ran.
	fn row(
		&self,
		id: String,
		what: String,
		detail: String,
		runs: &[Arc<Run>],
		action: impl IntoElement,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let theme = cx.theme();
		let words = rich([
			piece(what).weight(500.).color(theme.text_1).gap(7.),
			piece(detail),
		]);
		let shown = !runs.is_empty() && self.outputs.contains(&id);
		let output = (!runs.is_empty()).then(|| {
			let id = id.clone();
			icon_button(
				gpui::ElementId::Name(format!("output {id}").into()),
				IconName::Terminal,
				text::see_output(cx),
			)
			.size(24., 14.)
			.radius(6.)
			.selected(shown)
			.hint(HintSide::Above, HintAlign::Right)
			.on_click(cx.listener(move |this, _, _, cx| {
				if !this.outputs.remove(&id) {
					this.outputs.insert(id.clone());
				}
				cx.notify();
			}))
		});
		div()
			.group("row")
			.child(
				div()
					.flex()
					.items_center()
					.gap(px(10.))
					.child(
						div()
							.min_w_0()
							.py(px(5.))
							.text_color(theme.text_2)
							.text_pretty()
							.child(words),
					)
					.child(
						div()
							.flex_none()
							.ml_auto()
							.flex()
							.items_center()
							.gap(px(6.))
							.type_size(12., 18.)
							.text_color(theme.text_3)
							.children(output.map(|output| div().mr(px(-6.)).child(output)))
							.child(action),
					),
			)
			.when(shown, |row| {
				row.child(
					div().pb(px(6.)).children(
						runs.iter()
							.enumerate()
							.map(|(index, run)| output_of(format!("{id} {index}"), run, cx)),
					),
				)
			})
			.into_any_element()
	}

	fn checked(&self, audit: &Audit, copy: Option<&Arc<Path>>, cx: &mut Context<Self>) -> Div {
		let summary = Summary {
			section: Section::Checked,
			mark: icon(IconName::Check)
				.size(15.)
				.color(cx.theme().ok_ink)
				.into_any_element(),
			name: text::checked(cx).to_owned(),
			datum: (!self.open.contains(&Section::Checked))
				.then(|| proofs(&audit.checked, cx).into_any_element()),
		};
		let rows = |this: &Self, cx: &mut Context<Self>| {
			let checked = audit.checked.iter().enumerate();
			checked
				.map(|(index, checked)| {
					let (id, what, detail, runs, opened): (_, _, _, &[Arc<Run>], &[Opened]) =
						match checked {
							Checked::Ran(Proof { check, run }) => (
								format!("ran {}", run.line),
								check_name(check, cx),
								how_good(check, cx),
								std::slice::from_ref(run),
								&[],
							),
							Checked::Claim { note, ran, opened } => (
								format!("claim {}", note.what),
								note.what.clone(),
								note.detail.clone(),
								ran,
								opened,
							),
							Checked::Opened(opened) => (
								format!("opened {index}"),
								opened_name(opened, cx),
								text::opened_well(cx).to_owned(),
								&[],
								opened,
							),
							Checked::Guardrail(looked) => (
								format!("guardrail {}", looked.guardrail.0),
								name_of(&looked.name, cx),
								looked.said().unwrap_or_default().to_owned(),
								std::slice::from_ref(&looked.run),
								&[],
							),
						};
					let open = open_button(index, opened, copy, cx);
					let action = div().children(open.map(|open| div().mr(px(-6.)).child(open)));
					let previews: Vec<_> = opened
						.iter()
						.flat_map(|opened| &opened.previews)
						.map(|sheet| preview(sheet, cx))
						.collect();
					div()
						.child(this.row(id, what, detail, runs, action, cx))
						.when(!previews.is_empty(), |row| {
							row.child(
								div()
									.flex()
									.flex_wrap()
									.gap(px(8.))
									.pt(px(4.))
									.pb(px(8.))
									.children(previews),
							)
						})
						.into_any_element()
				})
				.collect()
		};
		self.section(summary, rows, cx)
	}

	fn changed(&self, audit: &Audit, cx: &mut Context<Self>) -> Div {
		const SHOWN: usize = 3;
		let changed = &audit.changed;
		let summary = Summary {
			section: Section::Changed,
			mark: icon(IconName::Diff)
				.size(15.)
				.color(cx.theme().text_2)
				.into_any_element(),
			name: text::what_changed(cx).to_owned(),
			datum: Some(counts(changed.added, changed.removed, cx).into_any_element()),
		};
		let rows = |this: &Self, cx: &mut Context<Self>| {
			let mut rows: Vec<AnyElement> = Vec::new();
			for (index, file) in changed.notes.iter().enumerate() {
				let link = this.file_link(index, &file.path, cx);
				let (what, detail) = (file.note.what.clone(), file.note.detail.clone());
				let id = format!("changed {}", file.path);
				rows.push(this.row(id, what, detail, &[], link, cx));
			}
			if !rows.is_empty() {
				return rows;
			}
			for (index, file) in changed.others.iter().take(SHOWN).enumerate() {
				let row = div()
					.flex()
					.items_center()
					.gap(px(10.))
					.min_h(px(28.))
					.child(this.file_link(index, &file.path, cx))
					.child(counts(file.added, file.removed, cx));
				rows.push(row.into_any_element());
			}
			let rest = changed.others.len().saturating_sub(SHOWN);
			if rest > 0 {
				let more = div()
					.id("more-files")
					.role(Role::Link)
					.tab_index(0)
					.flex()
					.items_center()
					.h(px(28.))
					.text_color(cx.theme().text_2)
					.hover(|style| style.text_color(cx.theme().text_1))
					.focus_visible(|style| style.text_color(cx.theme().text_1))
					.child(text::more_files(rest, cx))
					.on_click(cx.listener(|_, _, _, cx| cx.emit(AuditEvent::Read(None))));
				rows.push(more.into_any_element());
			}
			rows
		};
		self.section(summary, rows, cx)
	}

	fn file_link(&self, index: usize, path: &str, cx: &mut Context<Self>) -> AnyElement {
		let theme = cx.theme();
		let (path, name) = (path.to_owned(), file_name(path).to_owned());
		div()
			.id(("changed-file", index))
			.role(Role::Link)
			.aria_label(path.clone())
			.tab_index(0)
			.flex_none()
			.flex()
			.items_center()
			.h(px(20.))
			.max_w(px(260.))
			.px(px(7.))
			.rounded(px(6.))
			.bg(theme.fill_2)
			.mono()
			.type_size(12., 20.)
			.text_color(theme.text_2)
			.hover(|style| style.bg(theme.fill_3).text_color(theme.text_1))
			.focus_visible(|style| style.bg(theme.fill_3).text_color(theme.text_1))
			.child(div().min_w_0().truncate().child(name))
			.on_click(cx.listener(move |_, _, _, cx| {
				cx.emit(AuditEvent::Read(Some(path.clone())));
			}))
			.into_any_element()
	}

	fn decided(&self, audit: &Audit, cx: &mut Context<Self>) -> Div {
		let agent = self
			.state
			.read(cx)
			.world
			.task(self.task)
			.map(|task| task.agent)
			.unwrap_or_default();
		let summary = Summary {
			section: Section::Decided,
			mark: div()
				.text_color(cx.theme().text_2)
				.child(agent_mark(look::mark(agent), 15., false, cx))
				.into_any_element(),
			name: text::decided(cx).to_owned(),
			datum: Some(audit.decided.len().to_string().into_any_element()),
		};
		let rows = |this: &Self, cx: &mut Context<Self>| {
			let notes = audit.decided.iter().enumerate();
			notes
				.map(|(index, note)| {
					let (what, detail) = (note.what.clone(), note.detail.clone());
					this.row(format!("decided {index}"), what, detail, &[], div(), cx)
				})
				.collect()
		};
		self.section(summary, rows, cx)
	}

	fn limits(&self, audit: &Audit, cx: &mut Context<Self>) -> Div {
		let summary = Summary {
			section: Section::Limits,
			mark: icon(IconName::Shield)
				.size(15.)
				.color(cx.theme().text_2)
				.into_any_element(),
			name: text::limits(cx).to_owned(),
			datum: Some(audit.limits.len().to_string().into_any_element()),
		};
		let now = self.state.read(cx).now;
		let rows = |_: &Self, cx: &mut Context<Self>| {
			let theme = cx.theme();
			let acted = audit.limits.iter();
			acted
				.map(|acted| {
					let did = match acted.hit.act {
						Act::Stop => text::stopped(cx),
						Act::Ask => text::asked_about(cx),
						Act::Warn => text::warned_of(cx),
					};
					let (what, name) = text::deed(&acted.hit.deed, cx);
					let space = if name.is_some() { " " } else { "" };
					let answer = acted.allowed.map(|yes| {
						if yes {
							text::you_said_yes(cx)
						} else {
							text::you_said_no(cx)
						}
					});
					let mut when = common::since(acted.at, now, cx);
					if acted.times > 1 {
						when = format!("{}, {when}", text::times(acted.times, cx));
					}
					div()
						.flex()
						.items_center()
						.gap(px(10.))
						.min_h(px(28.))
						.child(
							div()
								.min_w_0()
								.flex()
								.flex_wrap()
								.items_center()
								.text_color(theme.text_2)
								.child(format!("{did} {what}{space}"))
								.children(name.map(|name| {
									inline_code(name, 12., cx)
										.type_size(12., 18.)
										.max_w_full()
										.truncate()
								}))
								.children(answer.map(|answer| format!(", {answer}"))),
						)
						.child(
							div()
								.flex_none()
								.ml_auto()
								.type_size(12., 18.)
								.text_color(theme.text_3)
								.child(when),
						)
						.into_any_element()
				})
				.collect()
		};
		self.section(summary, rows, cx)
	}
}

impl Render for AuditView {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let review: Arc<Review> = self.state.read(cx).review(self.task);
		let Some(audit) = &review.audit else {
			return empty::audit(cx);
		};
		// The system of this computer can't open what is in another.
		let is_device = self.state.read(cx).is_device();
		let copy = review.copy.as_ref().filter(|_| !is_device);
		let changed = &audit.changed;
		let has_changes = !changed.notes.is_empty() || !changed.others.is_empty();
		let sections = div()
			.relative()
			.flex()
			.flex_col()
			.gap(px(2.))
			.children(self.unchecked(audit, cx))
			.when(!audit.checked.is_empty(), |sections| {
				sections.child(self.checked(audit, copy, cx))
			})
			.when(has_changes, |sections| {
				sections.child(self.changed(audit, cx))
			})
			.when(!audit.decided.is_empty(), |sections| {
				sections.child(self.decided(audit, cx))
			})
			.when(!audit.limits.is_empty(), |sections| {
				sections.child(self.limits(audit, cx))
			});
		let sections = div()
			.id("audit")
			.flex_1()
			.min_h_0()
			.overflow_y_scroll()
			.px(px(12.))
			.pb(px(12.))
			.child(sections.children(marks::mark(Mark::Audit, 1, cx)));
		div()
			.size_full()
			.flex()
			.flex_col()
			.child(self.header(audit, cx))
			.child(sections)
	}
}

/// What was checked in a few chips: «148 pruebas», «3 PDF».
fn proofs(checked: &[Checked], cx: &App) -> Div {
	const SHOWN: usize = 3;
	let mut names: Vec<String> = checked
		.iter()
		.filter_map(|checked| match checked {
			Checked::Ran(proof) => Some(check_name(&proof.check, cx)),
			Checked::Claim { opened, .. } | Checked::Opened(opened) if !opened.is_empty() => {
				Some(opened_name(opened, cx))
			}
			_ => None,
		})
		.collect();
	names.dedup();
	names.truncate(SHOWN);
	let rest = checked.len().saturating_sub(names.len());
	let rest = match names.len() {
		0 => Some(rest.to_string()),
		SHOWN if rest > 0 => Some(format!("+{rest}")),
		_ => None,
	};
	div()
		.flex()
		.items_center()
		.gap(px(6.))
		.children(names.into_iter().map(|name| badge(name, Tone::Good, cx)))
		.children(rest)
}

/// Why a guardrail does not count as held.
fn why_not(looked: &Looked, cx: &App) -> String {
	match (looked.said(), looked.run.exit) {
		_ if looked.outdated => text::program_changed(cx).to_owned(),
		_ if looked.is_good() => text::changed_since(cx).to_owned(),
		(Some(said), _) => said.to_owned(),
		(None, None) => text::never_ended(cx).to_owned(),
		(None, Some(_)) => text::ended_badly(cx).to_owned(),
	}
}

fn kind_name(kind: CheckKind, cx: &App) -> &'static str {
	match kind {
		CheckKind::Tests => text::tests_of_all(cx),
		CheckKind::Types => text::types(cx),
		CheckKind::Lint => text::lint(cx),
		CheckKind::Build => text::build(cx),
	}
}

fn check_name(check: &Check, cx: &App) -> String {
	match check.count {
		Some(Count::Tests { passed, .. }) if check.good && passed > 0 => {
			text::tests(passed as usize, cx)
		}
		_ => kind_name(check.kind, cx).to_owned(),
	}
}

fn how_good(check: &Check, cx: &App) -> String {
	let mut words = vec![match check.kind {
		CheckKind::Tests => text::all_good(cx).to_owned(),
		_ => text::good(cx).to_owned(),
	}];
	match check.count {
		Some(Count::Tests { skipped, .. }) if skipped > 0 => {
			words.push(text::skipped(skipped as usize, cx));
		}
		Some(Count::Problems { warnings, .. }) if warnings > 0 => {
			words.push(text::warnings(warnings as usize, cx));
		}
		_ => {}
	}
	if !check.whole {
		words.push(text::only_a_part(cx).to_owned());
	}
	words.join(", ")
}

fn how_bad(check: &Check, cx: &App) -> String {
	match check.count {
		Some(Count::Tests { failed, .. }) if failed > 0 => text::failed(failed as usize, cx),
		Some(Count::Problems { errors, .. }) if errors > 0 => text::errors(errors as usize, cx),
		_ => text::ended_badly(cx).to_owned(),
	}
}

/// The ending that files share, as it is said: «PDF».
fn kind_of(opened: &[Opened]) -> Option<String> {
	let ending = |opened: &Opened| {
		let extension = Path::new(&opened.name).extension()?.to_str()?;
		(extension.len() <= 4 && !is_page(opened)).then(|| extension.to_uppercase())
	};
	let first = ending(opened.first()?)?;
	opened
		.iter()
		.all(|opened| ending(opened).as_ref() == Some(&first))
		.then_some(first)
}

fn is_page(opened: &Opened) -> bool {
	opened.name.starts_with("http://") || opened.name.starts_with("https://")
}

fn opened_name(opened: &[Opened], cx: &App) -> String {
	match kind_of(opened) {
		Some(kind) => format!("{} {kind}", opened.len()),
		None if opened.iter().all(is_page) => text::opened_pages(opened.len(), cx),
		None => text::opened_files(opened.len(), cx),
	}
}

/// What the agent opened, for the person to see it too. Files only while the copy they are in is
/// known.
fn open_button(
	index: usize,
	opened: &[Opened],
	copy: Option<&Arc<Path>>,
	cx: &App,
) -> Option<impl IntoElement + use<>> {
	let pages: Vec<String> = opened
		.iter()
		.filter(|opened| is_page(opened))
		.map(|opened| opened.name.clone())
		.collect();
	let files: Vec<PathBuf> = opened
		.iter()
		.filter(|opened| !is_page(opened))
		.filter_map(|opened| inside(copy?, &opened.name))
		.collect();
	if pages.is_empty() && files.is_empty() {
		return None;
	}
	let name = match kind_of(opened) {
		Some(kind) if opened.len() == 1 => text::open_one(&kind, cx),
		Some(kind) => text::open_many(&kind, cx),
		None if files.is_empty() => text::open_pages(cx).to_owned(),
		None => text::open_files(cx).to_owned(),
	};
	Some(
		icon_button(("open-checked", index), IconName::Open, name)
			.size(24., 14.)
			.radius(6.)
			.hint(HintSide::Above, HintAlign::Right)
			.on_click(move |_, _, cx| {
				for page in &pages {
					cx.open_url(page);
				}
				for file in &files {
					if is_safe_to_open(file) {
						cx.open_with_system(file);
					} else {
						cx.reveal_path(file);
					}
				}
			}),
	)
}

/// A file of the copy. Nothing if its name leads out of it.
fn inside(copy: &Path, name: &str) -> Option<PathBuf> {
	let name = Path::new(name);
	name.components()
		.all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
		.then(|| copy.join(name))
}

/// The agent wrote these files, so only the ones that no system runs are opened. Of the others the
/// person sees where they are.
fn is_safe_to_open(file: &Path) -> bool {
	let extension = file.extension().and_then(|extension| extension.to_str());
	extension.is_some_and(|extension| {
		[
			"pdf", "png", "jpg", "jpeg", "gif", "webp", "txt", "md", "csv",
		]
		.contains(&extension.to_lowercase().as_str())
	})
}

/// What a line wrote while it ran.
fn output_of(id: String, run: &Run, cx: &App) -> impl IntoElement + use<> {
	let theme = cx.theme();
	let quiet: Hsla = theme.text_2;
	div()
		.id(gpui::ElementId::Name(id.into()))
		.mt(px(2.))
		.mb(px(4.))
		.max_h(px(260.))
		.overflow_y_scroll()
		.px(px(12.))
		.py(px(9.))
		.rounded(px(8.))
		.bg(theme.fill_1)
		.mono()
		.type_size(12., 18.)
		.text_color(quiet)
		.child(
			div()
				.text_color(theme.text_1)
				.child(format!("$ {}", run.line)),
		)
		.child(run.output.trim_end().to_owned())
}

fn file_name(path: &str) -> &str {
	path.rsplit('/').next().unwrap_or(path)
}

fn capital(words: &str) -> String {
	let mut letters = words.chars();
	letters.next().map_or_else(String::new, |first| {
		first.to_uppercase().chain(letters).collect()
	})
}
