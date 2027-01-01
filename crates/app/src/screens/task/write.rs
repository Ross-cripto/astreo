//! Where a comment is written, on lines of the changes or on a part of a plan.

use astreo_ui::{ActiveTheme, Button, ButtonKind, Field, button, field_area};
use gpui::{App, ClickEvent, Context, Div, Entity, Window, div, prelude::*, px};

use crate::text::review as text;

pub fn field<T>(placeholder: String, window: &mut Window, cx: &mut Context<T>) -> Entity<Field> {
	cx.new(|cx| {
		Field::new(window, cx)
			.label(placeholder.clone())
			.placeholder(placeholder)
			.type_size(13., 19.)
			.rows(1, 8)
			.enter_sends()
	})
}

/// The field and, under it, what ends the writing. Enter and Escape do the same.
pub fn writing(
	field: &Entity<Field>,
	done: &'static str,
	on_done: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
	on_cancel: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
	cx: &App,
) -> Div {
	let theme = cx.theme();
	let small = |button: Button| button.height(24.).padding(8.);
	div()
		.child(
			field_area(field, cx)
				.px(px(10.))
				.py(px(7.))
				.rounded(px(8.))
				.border_1()
				.border_color(theme.line_2)
				.bg(theme.pane)
				.child(field.clone()),
		)
		.child(
			div()
				.flex()
				.justify_end()
				.gap(px(4.))
				.mt(px(6.))
				.child(small(
					button("cancel-writing", text::cancel(cx))
						.kind(ButtonKind::Bare)
						.on_click(on_cancel),
				))
				.child(small(
					button("end-writing", done)
						.kind(ButtonKind::Main)
						.on_click(on_done),
				)),
		)
}
