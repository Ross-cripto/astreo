//! The picture of a page, and the pointer over it.

use gpui::{
	App, Bounds, CursorStyle, ElementInputHandler, Entity, Hitbox, MouseMoveEvent, MouseUpEvent,
	Pixels, Window, px, size,
};

use super::{PageView, is_of_person};

pub(super) fn paint(
	view: &Entity<PageView>,
	bounds: Bounds<Pixels>,
	hitbox: &Hitbox,
	window: &mut Window,
	cx: &mut App,
) {
	let (image, focus, style, zoom, corners, old) = view.update(cx, |view, _| {
		if view
			.waiting
			.take()
			.is_some_and(|since| since.elapsed() > super::UNSEEN)
		{
			// It had stopped sending them, because none was painted.
			view.page.show(view.in_sight);
		}
		let image = view
			.picture
			.as_ref()
			.map(|picture| (picture.image.clone(), picture.size));
		let style = if view.pointing.is_some() {
			CursorStyle::Crosshair
		} else if is_of_person(&view.page) {
			pointer(&view.sight.pointer)
		} else {
			CursorStyle::Arrow
		};
		let old = std::mem::take(&mut view.old);
		(
			image,
			view.focus.clone(),
			style,
			view.zoom(),
			view.corners(),
			old,
		)
	});
	if let Some((image, page)) = image {
		// Each pixel of the picture is one of the screen. While the page takes another size, what
		// there is stays where it was.
		let place = Bounds::new(
			bounds.origin,
			size(px(page.width * zoom), px(page.height * zoom)),
		);
		// Without room for it in the graphics memory, the next one tries again.
		let _ = window.paint_image(bounds, place, corners, image, 0, false);
	}
	for image in old {
		cx.drop_image(image, Some(window));
	}
	window.set_cursor_style(style, hitbox);
	window.handle_input(&focus, ElementInputHandler::new(bounds, view.clone()), cx);
	let (moved, over) = (view.clone(), hitbox.clone());
	let was_inside = std::cell::Cell::new(hitbox.is_hovered(window));
	window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
		if phase.bubble() {
			let inside = over.is_hovered(window);
			let before = was_inside.replace(inside);
			moved.update(cx, |view, cx| view.mouse_move(event, inside, before, cx));
		}
	});
	let released = view.clone();
	window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
		if phase.bubble() {
			released.update(cx, |view, _| view.mouse_up(event));
		}
	});
}

/// The shape that CSS calls so.
fn pointer(name: &str) -> CursorStyle {
	match name {
		"text" => CursorStyle::IBeam,
		"vertical-text" => CursorStyle::IBeamCursorForVerticalLayout,
		"pointer" => CursorStyle::PointingHand,
		"crosshair" | "cell" | "zoom-in" | "zoom-out" => CursorStyle::Crosshair,
		"grab" | "move" | "all-scroll" => CursorStyle::OpenHand,
		"grabbing" => CursorStyle::ClosedHand,
		"not-allowed" | "no-drop" => CursorStyle::OperationNotAllowed,
		"alias" => CursorStyle::DragLink,
		"copy" => CursorStyle::DragCopy,
		"context-menu" => CursorStyle::ContextualMenu,
		"w-resize" => CursorStyle::ResizeLeft,
		"e-resize" => CursorStyle::ResizeRight,
		"ew-resize" => CursorStyle::ResizeLeftRight,
		"n-resize" => CursorStyle::ResizeUp,
		"s-resize" => CursorStyle::ResizeDown,
		"ns-resize" => CursorStyle::ResizeUpDown,
		"nesw-resize" | "ne-resize" | "sw-resize" => CursorStyle::ResizeUpLeftDownRight,
		"nwse-resize" | "nw-resize" | "se-resize" => CursorStyle::ResizeUpRightDownLeft,
		"col-resize" => CursorStyle::ResizeColumn,
		"row-resize" => CursorStyle::ResizeRow,
		_ => CursorStyle::Arrow,
	}
}
