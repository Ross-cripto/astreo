//! The model of a task, in what it is written in, and how much its agent does without asking.

use std::sync::Arc;

use astreo_engine::{
	Command, TaskId,
	agent::{Mode, Model},
};
use astreo_ui::{menu, menu_item, pill};
use gpui::{AnyElement, App, Entity, SharedString, prelude::*};

use crate::{AppState, text::task as text};

/// The menu of the pill that names the model. What is changed while the agent works holds from
/// its next turn, unless it takes it before.
pub fn model_menu(
	task: TaskId,
	state: &Entity<AppState>,
	label: SharedString,
	mark: AnyElement,
	cx: &App,
) -> impl IntoElement + use<> {
	let known = state.read(cx);
	let desk = known.desk(task);
	let agent = known.world.task(task).map(|task| task.agent);
	let mut models: Arc<[Model]> = desk.models.clone();
	// Until its agent is started, the ones it said the last time.
	if models.is_empty() {
		let available = known.available.iter().flat_map(|list| list.iter());
		models = (available.into_iter())
			.find(|one| Some(one.agent) == agent)
			.map(|one| one.models.clone())
			.unwrap_or(models);
	}
	let mut items: Vec<_> = models
		.iter()
		.map(|model| {
			let (state, id) = (state.clone(), model.id.clone());
			let chosen = desk.model.as_ref() == Some(&model.id);
			menu_item(model.name.clone(), move |_, cx| {
				let model = id.clone();
				state.read(cx).send(Command::SetModel { task, model });
			})
			.chosen(chosen)
		})
		.collect();
	let modes = [
		(Mode::Free, text::does_not_ask(cx)),
		(Mode::Careful, text::asks_first(cx)),
		(Mode::Plan, text::only_plans(cx)),
	];
	let any_model = !items.is_empty();
	for (at, (mode, name)) in modes.into_iter().enumerate() {
		let state = state.clone();
		let item = menu_item(name, move |_, cx| {
			state.read(cx).send(Command::SetMode { task, mode });
		})
		.chosen(desk.mode == mode);
		items.push(if at == 0 && any_model {
			item.apart()
		} else {
			item
		});
	}
	menu(
		"task-model",
		text::model_and_asking(cx),
		pill("model", label, Some(mark), cx),
	)
	.items(items)
}
