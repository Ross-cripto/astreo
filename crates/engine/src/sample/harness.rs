use std::{
	collections::HashMap,
	sync::Arc,
	time::{Duration, SystemTime},
};

use super::{DAY, MINUTE, RECETARIO};
use crate::{
	BotShape, CodeText, Conversation, Entry, Harnesses, ProjectId,
	audit::CheckKind,
	limits::{
		Act, Area, Check, Guardrail, GuardrailId, Harness, Limit, Name, PathUse, Reviewer, Scope,
		Script, Show, Swatch, Watch,
	},
};

/// What holds in each project, with «recetario» as the one that has its own.
pub fn harnesses(now: SystemTime) -> Harnesses {
	split(harness_at(now))
}

/// The same after the person says in [`harness_talk`] that no letter goes under 13 pixels.
pub fn harnesses_after(now: SystemTime) -> Harnesses {
	let mut harness = harness_at(now);
	for guardrail in &mut harness.guardrails {
		// The person has already opened the ones that were new before.
		guardrail.new = guardrail.id.0 == "letter";
		if let Some(Show::Letter { sizes, .. }) = &mut guardrail.show {
			guardrail.name = Name::Own(FOUR_SIZES.into());
			sizes.retain(|size| *size >= 13);
		}
	}
	split(harness)
}

fn split(mut harness: Harness) -> Harnesses {
	let (everywhere, own) = harness
		.guardrails
		.into_iter()
		.partition(|guardrail| guardrail.scope == Scope::Everywhere);
	harness.guardrails = everywhere;
	let mut all = HashMap::from([(RECETARIO, Ok(own))]);
	all.extend(OTHERS.map(|(project, names)| {
		let own = |(at, (area, name)): (usize, &(Area, &str))| Guardrail {
			id: GuardrailId(format!("{}-{at}", project.0)),
			area: *area,
			name: Name::Own((*name).into()),
			scope: Scope::Project(project),
			check: Check::Limits(Vec::new()),
			now: None,
			show: None,
			new: false,
		};
		(project, Ok(names.iter().enumerate().map(own).collect()))
	}));
	Harnesses::new(Ok(harness), all)
}

/// Of these only how many there are is in a drawing.
const OTHERS: [(ProjectId, &[(Area, &str)]); 3] = [
	(
		ProjectId(2),
		&[
			(Area::Interface, "Los precios siempre con dos decimales"),
			(Area::Interface, "Nada se sale en un móvil"),
			(Area::Code, "Archivos de menos de 300 líneas"),
			(Area::Code, "Sin librerías nuevas"),
			(Area::Reading, "Funciones de menos de 40 líneas"),
			(Area::Data, "Los pedidos no se borran"),
			(Area::Data, "Los clientes no se tocan"),
			(Area::Tests, "El pago se prueba entero"),
			(Area::Security, "Ninguna tarjeta en los registros"),
		],
	),
	(
		ProjectId(3),
		&[
			(Area::Interface, "La semana empieza en lunes"),
			(Area::Code, "Nada de código repetido"),
			(Area::Data, "Las citas pasadas no se tocan"),
			(Area::Tests, "Nada termina con pruebas en rojo"),
		],
	),
	(
		ProjectId(5),
		&[
			(Area::Code, "Sin librerías"),
			(Area::Tests, "Cada función tiene su prueba"),
		],
	),
];

const FOUR_SIZES: &str = "Solo tu letra, en cuatro tamaños";

/// How the harness of «recetario» is made by talking.
pub fn harness_talk() -> Conversation {
	talk(vec![
		said("He leído recetario. ¿Qué te daría rabia que pasara?"),
		person("Que toque las recetas guardadas"),
		kept(Area::Data, "Las recetas guardadas no se tocan"),
		person("Y que luego no haya quien lea el código. Ninguna función de más de 40 líneas"),
		kept(Area::Reading, "Funciones de menos de 40 líneas"),
		said(ASKED),
	])
}

/// What comes after the question at the end of [`harness_talk`].
pub fn harness_talk_after() -> Conversation {
	talk(vec![
		said(ASKED),
		person("Sí, nada por debajo de 13"),
		kept(Area::Interface, FOUR_SIZES),
	])
}

const ASKED: &str = "Hay tres sitios con letra de 11 px. ¿Pongo 13 como mínimo?";

fn talk(entries: Vec<Entry>) -> Conversation {
	Conversation {
		entries: entries.into_iter().map(Arc::new).collect(),
		model: "Opus 5.6".into(),
		..Conversation::default()
	}
}

fn said(text: &str) -> Entry {
	Entry::Agent { text: text.into() }
}

fn person(text: &str) -> Entry {
	Entry::Person { text: text.into() }
}

fn kept(area: Area, name: &str) -> Entry {
	Entry::Guardrail {
		area,
		name: name.into(),
		tried: true,
	}
}

/// The harness of «recetario».
pub fn harness() -> Harness {
	harness_at(SystemTime::now())
}

fn harness_at(now: SystemTime) -> Harness {
	let mut code: HashMap<String, Vec<CodeText>> =
		serde_json::from_str(include_str!("harness-recetario.json")).expect("the sample is valid");
	let mut script = |file: &str| {
		Check::Script(Script {
			file: file.into(),
			code: code.remove(file).expect("the sample has its code"),
		})
	};
	let own = |id: &str, area, name: &str, check| Guardrail {
		id: GuardrailId(id.into()),
		area,
		name: Name::Own(name.into()),
		scope: Scope::Project(RECETARIO),
		check,
		now: None,
		show: None,
		new: false,
	};
	let swatch = |name: &str, color| Swatch {
		name: name.into(),
		color,
	};
	let recipes = Check::Limits(vec![Limit {
		watch: Watch::Path {
			does: vec![PathUse::Write, PathUse::Delete],
			like: vec!["datos/recetas/**".into()],
			except: Vec::new(),
		},
		act: Act::Stop,
	}]);
	let mut guardrails = vec![
		Guardrail {
			show: Some(Show::Colors(vec![
				swatch("Albahaca", 0x2f7a4a),
				swatch("Papel", 0xf7f4ee),
				swatch("Tinta", 0x2b2a27),
				swatch("Barro", 0xa65f3a),
				swatch("Miel", 0xd9a066),
			])),
			..own(
				"colors",
				Area::Interface,
				"Solo tus colores",
				script("colores.mjs"),
			)
		},
		Guardrail {
			show: Some(Show::Letter {
				font: "Georgia".into(),
				sizes: vec![11, 13, 15, 18, 24],
			}),
			..own(
				"letter",
				Area::Interface,
				"Solo tu letra, en cinco tamaños",
				script("letra.mjs"),
			)
		},
		Guardrail {
			show: Some(Show::Width {
				pixels: 390,
				title: "Recetario".into(),
			}),
			..own(
				"mobile",
				Area::Interface,
				"Nada se sale en un móvil",
				script("movil.mjs"),
			)
		},
		Guardrail {
			show: Some(Show::Keyboard {
				field: "tomate".into(),
				button: "Buscar".into(),
			}),
			..own(
				"keyboard",
				Area::Interface,
				"Se puede usar sin ratón",
				script("teclado.mjs"),
			)
		},
		Guardrail {
			now: Some("el mayor, 214".into()),
			..own(
				"files",
				Area::Code,
				"Archivos de menos de 300 líneas",
				script("archivos.mjs"),
			)
		},
		own(
			"repeated",
			Area::Code,
			"Nada de código repetido",
			script("repetido.mjs"),
		),
		Guardrail {
			now: Some("hay 11".into()),
			..own(
				"libraries",
				Area::Code,
				"Sin librerías nuevas",
				script("librerias.mjs"),
			)
		},
		Guardrail {
			now: Some("la mayor, 31".into()),
			new: true,
			..own(
				"functions",
				Area::Reading,
				"Funciones de menos de 40 líneas",
				script("funciones.mjs"),
			)
		},
		own(
			"names",
			Area::Reading,
			"Sin nombres de una letra",
			script("nombres.mjs"),
		),
		own(
			"commented",
			Area::Reading,
			"Nada de código comentado",
			script("comentado.mjs"),
		),
		Guardrail {
			new: true,
			..own(
				"recipes",
				Area::Data,
				"Las recetas guardadas no se tocan",
				recipes,
			)
		},
		Guardrail {
			now: Some("42 en verde".into()),
			..own(
				"green",
				Area::Tests,
				"Nada termina con pruebas en rojo",
				Check::Ends(CheckKind::Tests),
			)
		},
	];
	guardrails.extend(Guardrail::starting());
	let reviewer = |name: &str, shape, color, seconds| Reviewer {
		name: name.into(),
		included: None,
		shape,
		color,
		last_ran: Some(now - Duration::from_secs(seconds)),
	};
	Harness {
		guardrails,
		reviewers: vec![
			reviewer("Interfaz", BotShape::Capsule, 0x5b86e0, MINUTE),
			reviewer("Revisor", BotShape::Egg, 0xe8824a, 14 * MINUTE),
			reviewer("Seguridad", BotShape::Box, 0x45b07f, DAY),
			reviewer("Lectura", BotShape::Cloud, 0x8b78ff, 2 * DAY),
			reviewer("Datos", BotShape::Drop, 0x38a3ea, 3 * DAY),
		],
		..Harness::default()
	}
}
