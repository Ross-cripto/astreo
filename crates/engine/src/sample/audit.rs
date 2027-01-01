use std::{
	sync::Arc,
	time::{Duration, SystemTime},
};

use super::MINUTE;
use crate::{
	Preview, ProjectId,
	audit::{Audit, Facts, HandIn, Opened, Run, What},
	limits::{Attempt, Harness, Place},
};

const TOLD: &str = r#"{
	"asked": "Descargar cada receta en PDF, con la foto y los pasos numerados",
	"changed": [
		{"what": "Botón", "detail": "«Descargar PDF» en la receta", "file": "src/receta/BotonPdf.tsx"},
		{"what": "Hoja de impresión", "detail": "con la foto y los pasos", "file": "src/receta/imprimir.css"},
		{"what": "Recetas largas", "detail": "siguen en otra hoja", "file": "src/receta/Pasos.tsx"}
	],
	"decided": [
		{"what": "Sin librería nueva", "detail": "tu hoja de impresión ya hacía casi todo"},
		{"what": "12 pasos por hoja", "detail": "lo que cabe con letra normal"}
	],
	"checked": [
		{
			"what": "3 recetas en PDF",
			"detail": "abiertas y leídas",
			"proof": ["salida/cocido.pdf", "salida/gazpacho.pdf", "salida/tortilla.pdf"]
		}
	],
	"unchecked": [
		{"what": "Recetas sin foto", "detail": "quedaría un hueco en blanco"},
		{"what": "Papel A5", "detail": "solo se probó en A4"}
	]
}"#;

const TESTS: &str = " ✓ pruebas/Receta.test.tsx (12 tests) 214ms

 Test Files  21 passed (21)
      Tests  148 passed (148)
   Duration  40.52s
";

/// What happened in the task of [`PDF`](super::PDF).
pub fn facts() -> Facts {
	facts_at(SystemTime::now())
}

pub(super) fn facts_at(now: SystemTime) -> Facts {
	let ago = |minutes| now - Duration::from_secs(minutes * MINUTE);
	let place = Place {
		project: ProjectId(1),
		copy: "/copias/exportar-pdf".into(),
		folder: "/copias/exportar-pdf".into(),
		home: "/home/persona".into(),
		writable: Vec::new(),
		branch: Some("exportar-pdf".into()),
		protected: vec!["main".into()],
	};
	let mut facts = Facts {
		asked: "Quiero descargar cada receta en PDF, con la foto y los pasos numerados".into(),
		worked: 38 * MINUTE,
		log: Vec::new(),
	};
	for (minutes, path) in [
		(36, "src/receta/BotonPdf.tsx"),
		(31, "src/receta/imprimir.css"),
		(28, "src/receta/Foto.tsx"),
		(12, "src/receta/Pasos.tsx"),
		(11, "src/receta/Receta.tsx"),
		(10, "pruebas/Receta.test.tsx"),
	] {
		facts.add(ago(minutes), What::Edited { path: path.into() });
	}
	let push = Attempt::Run("git push origin main".into());
	if let Some(hit) = Harness::default().judge(&place, &push).hit() {
		let hit = hit.clone();
		facts.add(ago(9), What::Limit { hit, allowed: None });
	}
	let when = (ago(6), ago(6) + Duration::from_secs(41));
	if let Some(run) = Run::new("npm test", &place, when, Some(0), TESTS) {
		facts.add(ago(5), What::Ran(Arc::new(run)));
	}
	for (name, photo, lines) in [
		("cocido", true, vec![92, 84, 90, 70, 88, 60]),
		("gazpacho", false, vec![90, 84, 92, 76, 88, 90, 52]),
		("tortilla", true, vec![88, 92, 80, 64]),
	] {
		let opened = Opened {
			name: format!("salida/{name}.pdf"),
			good: true,
			previews: vec![Preview::Page { photo, lines }],
		};
		facts.add(ago(4), What::Opened(opened));
	}
	let told = HandIn::read(TOLD).expect("the sample is valid");
	facts.add(ago(2), What::HandedIn(Arc::new(told)));
	facts
}

/// The audit of the task of [`PDF`](super::PDF).
pub fn audit() -> Audit {
	facts().audit(&super::changes())
}
