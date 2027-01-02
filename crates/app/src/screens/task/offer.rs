//! All that would leave to a project of others, over the writer, until the person says. Its words can be
//! changed here, and what is sent is what is seen.

use std::sync::Arc;

use astreo_engine::{Command, Offer, PullCommand, TaskId, Trouble};
use astreo_ui::{
	ActiveTheme, ButtonKind, Field, IconName, TextExt, Tone, button, card, chip, counts,
	field_area, icon,
};
use gpui::{Context, Div, Entity, Window, div, prelude::*, px};

use super::{
	chat::{Chat, ChatEvent},
	pull_request::{fact, leads, troubled},
};
use crate::{
	AppState,
	text::{
		pull_request::{self as text, Fix},
		task,
	},
};

/// An offer with its words as the person leaves them.
pub struct Draft {
	offer: Arc<Offer>,
	title: Entity<Field>,
	body: Entity<Field>,
}

impl Draft {
	/// The one of `offer`: what was written goes on while it is the same.
	pub fn follow(
		known: Option<Self>,
		offer: Option<Arc<Offer>>,
		window: &mut Window,
		cx: &mut Context<Chat>,
	) -> Option<Self> {
		let offer = offer?;
		if let Some(known) = known.filter(|known| known.offer.id == offer.id) {
			return Some(known);
		}
		let titled = text::title(cx);
		let told = match offer.adds_to {
			Some(_) => text::answer(cx),
			None => text::body(cx),
		};
		let mut field = |label: &'static str, rows, text: &str| {
			cx.new(|cx| {
				let mut field = Field::new(window, cx)
					.label(label)
					.placeholder(label)
					.type_size(13., 19.);
				if rows > 1 {
					field = field.rows(2, rows);
				}
				field.set_text(text, window, cx);
				field
			})
		};
		let title = field(titled, 1, &offer.title);
		let body = field(told, 8, &offer.body);
		Some(Self { offer, title, body })
	}

	pub fn card(
		&self,
		task: TaskId,
		trouble: Option<&Trouble>,
		state: &Entity<AppState>,
		cx: &Context<Chat>,
	) -> Div {
		let theme = cx.theme();
		let offer = &*self.offer;
		let changes = offer.changes();
		let has_files = !changes.files.is_empty();
		let chat = cx.entity();
		let small = || div().small().text_color(theme.text_3);
		let head = div()
			.flex()
			.items_center()
			.gap(px(8.))
			.px(px(4.))
			.child(icon(IconName::PullRequest).color(theme.text_3))
			.child(
				div()
					.min_w_0()
					.truncate()
					.weight(600.)
					.child(offer.to.to_string()),
			)
			.child(small().flex_none().child(match offer.adds_to {
				Some(number) => text::goes_to(number, cx),
				None => text::from_account(&offer.from.owner, cx),
			}))
			.child(div().flex_1())
			.children((offer.makes_copy).then(|| chip(text::makes_copy(cx), Tone::Plain, cx)));
		let writes = |field: &Entity<Field>| {
			field_area(field, cx)
				.px(px(10.))
				.py(px(7.))
				.rounded(px(8.))
				.border_1()
				.border_color(theme.line_2)
				.bg(theme.pane)
				.child(field.clone())
		};
		let who = format!("{} <{}>", offer.name, offer.email);
		let who = if offer.rules.sign_off {
			text::signs(&who, cx)
		} else {
			text::sends(&who, cx)
		};
		let (added, removed) = changes.files.iter().fold((0, 0), |(added, removed), file| {
			(added + file.added, removed + file.removed)
		});
		let warns = |words: String| {
			div()
				.flex()
				.items_center()
				.gap(px(7.))
				.h(px(28.))
				.px(px(8.))
				.child(icon(IconName::Warning).color(theme.warn_ink))
				.child(div().min_w_0().truncate().child(words))
		};
		let unsaid = offer.unsaid().iter();
		let unsaid = unsaid.map(|(file, unsaid)| warns(text::say_unsaid(file, *unsaid, cx)));
		let facts = div()
			.flex()
			.flex_wrap()
			.items_center()
			.gap(px(2.))
			.children(has_files.then(|| {
				leads(fact("offer-files", cx), &chat, || {
					ChatEvent::ReadChanges(None)
				})
				.child(icon(IconName::Diff).color(theme.text_3))
				.child(task::files(changes.files.len(), cx))
				.child(counts(added, removed, cx))
			}))
			.children(has_files.then(|| small().px(px(8.)).min_w_0().truncate().child(who)))
			.children(unsaid)
			.children((offer.rules.agreement).then(|| warns(text::agreement(cx).into())));
		let about_ai = (!offer.rules.ai.is_empty()).then(|| {
			small()
				.id("about-ai")
				.max_h(px(76.))
				.overflow_y_scroll()
				.px(px(8.))
				.child(div().weight(600.).child(text::about_ai(cx)))
				.children(
					offer
						.rules
						.ai
						.iter()
						.map(|words| div().child(format!("«{words}»"))),
				)
		});
		let trouble = trouble.map(|trouble| {
			let mut said = text::say_trouble(trouble, &offer.branch, cx);
			// Sending it is how to try again, without losing what was written.
			said.fix = (said.fix).filter(|(_, fix)| matches!(fix, Fix::Tell(_)));
			troubled(said, false, task, state, cx).min_h(px(28.))
		});
		let (id, no, yes) = (offer.id, state.clone(), state.clone());
		let (title, body) = (self.title.clone(), self.body.clone());
		let ends = div()
			.flex()
			.justify_end()
			.gap(px(6.))
			.child(
				div().debug_selector(|| "leave-offer".into()).child(
					button("leave-offer", text::dont_send(cx))
						.kind(ButtonKind::Bare)
						.height(28.)
						.on_click(move |_, _, cx| {
							let command = PullCommand::LeaveOffer(task);
							no.read(cx).send(Command::Pull(command));
						}),
				),
			)
			.child(
				div().debug_selector(|| "send-offer".into()).child(
					button("send-offer", text::send(cx))
						.kind(ButtonKind::Main)
						.height(28.)
						.on_click(move |_, _, cx| {
							let command = PullCommand::SendOffer {
								task,
								offer: id,
								title: title.read(cx).text(),
								body: body.read(cx).text(),
							};
							yes.read(cx).send(Command::Pull(command));
						}),
				),
			);
		card(cx)
			.flex()
			.flex_col()
			.gap(px(8.))
			.p(px(10.))
			.child(head)
			.children(has_files.then(|| writes(&self.title)))
			.child(writes(&self.body).debug_selector(|| "offer-body".into()))
			.child(facts)
			.children(about_ai)
			.children(trouble)
			.child(ends)
	}
}
