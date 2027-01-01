//! Astreo's window.

use stencil_ui::{Document, css, ui};
use stencil_window::{Mode, Size, WindowOptions};

const GEIST: &[u8] = include_bytes!("../fonts/GeistVariable.ttf");
const MONO: &[u8] = include_bytes!("../fonts/IoskeleyMonoTerm-Regular.ttf");
const MONO_MEDIUM: &[u8] = include_bytes!("../fonts/IoskeleyMonoTerm-Medium.ttf");

fn options() -> WindowOptions {
	WindowOptions {
		title: "Astreo".into(),
		size: Size::new(1440.0, 900.0),
		min_size: Size::new(960.0, 600.0),
		..WindowOptions::default()
	}
}

#[stencil_window::app(name = "Astreo", id = "app.astreo", window = options, harness)]
fn boot(_args: &[String], _mode: Mode) -> Result<Document, String> {
	let mut doc = Document::new();
	for (family, data, weights) in [
		("Geist", GEIST, (100.0, 900.0)),
		("Ioskeley Mono", MONO, (400.0, 400.0)),
		("Ioskeley Mono", MONO_MEDIUM, (500.0, 500.0)),
	] {
		doc.fonts
			.add_face_data(family, data, weights, false)
			.map_err(|err| err.to_string())?;
	}
	doc.add_style(css! {
		body {
			margin: 0;
			background: #09090b;
			color: #ededed;
			font-family: Geist;
			font-size: 14px;
		}

		.start {
			display: grid;
			place-items: center;
			height: 100vh;
		}
	});
	let body = doc.body();
	ui!(retain &mut doc, body =>
		<main class="start">
			<p>"Build something great"</p>
		</main>
	);
	Ok(doc)
}
