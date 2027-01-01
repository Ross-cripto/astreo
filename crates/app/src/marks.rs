//! Where the things the tour points at are. Without a tour nothing is kept and nothing is added.

use std::{cell::RefCell, collections::HashMap};

use astreo_engine::BotId;
use gpui::{App, BorrowAppContext, Bounds, Global, IntoElement, Pixels, Styled, canvas};

/// What the tour can point at. Some are several things together, each with its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mark {
	/// Each row of the person's projects that have their tasks in sight.
	Tasks,
	Composer,
	Changes,
	Audit,
	/// What a bot found by itself, in its chat.
	Found,
	Guardrails,
	Bot,
	BotFace,
}

/// There while the tour is.
#[derive(Default)]
struct Marks {
	places: RefCell<HashMap<(Mark, i64), Bounds<Pixels>>>,
	/// The bot of the sidebar that the one of the tour is standing for.
	away: Option<BotId>,
}

impl Global for Marks {}

/// Goes inside what the tour points at, and says where it is. It takes no space.
pub fn mark(mark: Mark, number: i64, cx: &App) -> Option<impl IntoElement + use<>> {
	cx.has_global::<Marks>().then(|| {
		canvas(
			move |bounds, window, cx| {
				if let Some(marks) = cx.try_global::<Marks>() {
					let seen = bounds.intersect(&window.content_mask().bounds);
					marks.places.borrow_mut().insert((mark, number), seen);
				}
			},
			|_, _, _, _| {},
		)
		.absolute()
		.inset_0()
	})
}

pub fn is_touring(cx: &App) -> bool {
	cx.has_global::<Marks>()
}

pub fn is_away(bot: BotId, cx: &App) -> bool {
	cx.try_global::<Marks>()
		.is_some_and(|marks| marks.away == Some(bot))
}

pub fn start(cx: &mut App) {
	cx.set_global(Marks::default());
}

pub fn stop(cx: &mut App) {
	if is_touring(cx) {
		cx.remove_global::<Marks>();
	}
}

pub fn send_away(bot: Option<BotId>, cx: &mut App) {
	cx.update_global(|marks: &mut Marks, _| marks.away = bot);
}

/// The space that the marks of a kind take together, of those whose number counts.
pub fn place(mark: Mark, counts: impl Fn(i64) -> bool, cx: &App) -> Option<Bounds<Pixels>> {
	let places = cx.try_global::<Marks>()?.places.borrow();
	places
		.iter()
		.filter(|((kind, number), _)| *kind == mark && counts(*number))
		.map(|(_, bounds)| *bounds)
		// What is scrolled out of sight has no size.
		.filter(|bounds| !bounds.is_empty())
		.reduce(|all, bounds| all.union(&bounds))
}
