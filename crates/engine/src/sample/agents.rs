//! The agents drawn in the design. They are in Spanish, as the rest of what is drawn.

use std::{
	path::PathBuf,
	sync::Arc,
	time::{Duration, SystemTime, UNIX_EPOCH},
};

use crate::{
	Agent, Agents, BotShape, Concern, Escaped, Face, Finding, FindingStatus, Found, Installed,
	Listing, Look, Machine, Manual, ProjectId, Section, Source, Specialist, SpecialistId,
	Spotlight, TaskId, Title, ToTry, Touch, Trial, TrialRow, When, Witness,
};

const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;

const PINK: u32 = 0xee5f9f;
const GREY: u32 = 0x858b99;
const GREEN: u32 = 0x45b07f;
const ORANGE: u32 = 0xe8824a;
const SKY: u32 = 0x38a3ea;
const YELLOW: u32 = 0xe3ab2f;
const VIOLET: u32 = 0xbb5fd6;
const BLUE: u32 = 0x5b86e0;
const ROSE: u32 = 0xd9607a;

/// The dates drawn, at noon.
const DEC_28: u64 = 1_798_459_200;
const DEC_20: u64 = DEC_28 - 8 * DAY;
const DEC_15: u64 = DEC_28 - 13 * DAY;
const DEC_12: u64 = DEC_28 - 16 * DAY;
const DEC_2: u64 = DEC_28 - 26 * DAY;
const NOV_9: u64 = DEC_28 - 49 * DAY;
const NOV_3: u64 = DEC_28 - 55 * DAY;
const OCT_30: u64 = DEC_28 - 59 * DAY;

fn face(shape: BotShape, color: u32) -> Face {
	Face { shape, color }
}

fn own(name: &str, summary: &str, pitch: Option<&str>) -> Title {
	Title::Own {
		name: name.into(),
		summary: summary.into(),
		pitch: pitch.map(Into::into),
	}
}

fn found_at(tool: Agent, shown: &str, machine: Machine) -> Source {
	Source::Found {
		tool,
		path: PathBuf::from(shown.replacen('~', "/home/ana", 1)),
		shown: shown.into(),
		machine,
	}
}

fn mine(now: SystemTime) -> Vec<Arc<Specialist>> {
	let mut id = 0;
	let mut agent =
		|name: &str, summary: &str, face, when, uses: Option<u32>, source, listing: &str| {
			id += 1;
			Specialist {
				id: SpecialistId(id),
				title: own(name, summary, None),
				face,
				manual: Manual::default(),
				source,
				listing: Some(listing.into()),
				when: Some(when),
				uses,
				doing: None,
			}
		};
	let mut all = vec![
		agent(
			"Revisor",
			"Busca fallos",
			face(BotShape::Egg, ORANGE),
			When::AfterEach,
			Some(31),
			Source::Included,
			"reviewer",
		),
		agent(
			"Seguridad",
			"Accesos, pagos y claves",
			face(BotShape::Box, GREEN),
			When::Touches(Concern::Access),
			Some(9),
			Source::Included,
			"security",
		),
		agent(
			"Interfaz",
			"Lo que se ve",
			face(BotShape::Capsule, BLUE),
			When::Touches(Concern::Seen),
			None,
			found_at(Agent::Claude, "~/.claude/agents/interfaz.md", Machine::Mac),
			"interface",
		),
		agent(
			"Datos",
			"Lo que está guardado",
			face(BotShape::Hexagon, VIOLET),
			When::Touches(Concern::Data),
			Some(4),
			found_at(Agent::Codex, "~/.codex/agents/datos.toml", Machine::Pc),
			"data",
		),
		agent(
			"Textos",
			"Que se entienda",
			face(BotShape::Drop, ROSE),
			When::Called,
			Some(6),
			found_at(Agent::Cursor, "~/.cursor/agents/textos.md", Machine::Mac),
			"texts",
		),
	];
	all[2].doing = Some((
		"Buscar por ingrediente".into(),
		now - Duration::from_secs(MINUTE),
	));
	all.into_iter().map(Arc::new).collect()
}

fn listing(key: &str, name: &str, summary: &str, face: Face, section: Section) -> Listing {
	Listing {
		key: key.into(),
		title: own(name, summary, None),
		face,
		section,
		manual: Manual::default(),
		added: false,
		instead_of: None,
		byline: None,
		trial: None,
		touches: Vec::new(),
	}
}

/// An agent the person already has, as the market shows it.
fn had(key: &str, name: &str, summary: &str, face: Face, section: Section) -> Listing {
	Listing {
		added: true,
		..listing(key, name, summary, face, section)
	}
}

fn lupa() -> Listing {
	let row = |text: &str, rival, found, shots: &[(&str, &str, bool)]| TrialRow {
		text: text.into(),
		rival,
		found,
		shots: shots
			.iter()
			.map(|&(title, note, whole)| (title.into(), note.into(), whole))
			.collect(),
	};
	Listing {
		title: own(
			"Lupa",
			"Solo cuenta un fallo si ha conseguido provocarlo",
			Some(
				"Solo cuenta un fallo si ha conseguido provocarlo, y deja escrita la prueba \
				 para que no vuelva.",
			),
		),
		manual: Manual {
			instructions: "Intenta romper lo que ha cambiado. Cuenta solo lo que consigas \
			               provocar, y deja una prueba que lo repita."
				.into(),
			..Manual::default()
		},
		instead_of: Some("reviewer".into()),
		byline: Some("de ojofino, versión 1.4".into()),
		trial: Some(Trial {
			task: "Exportar recetas a PDF".into(),
			rival: (own("Revisor", "", None), face(BotShape::Egg, ORANGE)),
			rows: vec![
				row(
					"Con una foto de más de 5 MB, el PDF sale sin ella",
					false,
					true,
					&[
						("Foto de 3 MB", "Sale en el PDF", true),
						("Foto de 6 MB", "No sale", false),
					],
				),
				row(
					"Una receta sin pasos deja la hoja en blanco",
					true,
					true,
					&[],
				),
				row(
					"Las notas largas se cortan al final de la hoja",
					true,
					true,
					&[],
				),
			],
			rival_seconds: 48,
			seconds: 70,
		}),
		touches: vec![
			Touch::ReadsCode,
			Touch::ChangesNothing,
			Touch::RunsTests,
			Touch::StaysOffline,
		],
		..listing(
			"lupa",
			"",
			"",
			face(BotShape::Ball, PINK),
			Section::Unbroken,
		)
	}
}

fn market() -> Vec<Arc<Listing>> {
	use BotShape::{Box, Capsule, Cloud, Drop, Egg, Hexagon, Peak};
	use Section::{Pleasant, Safe, Unbroken};
	[
		lupa(),
		listing(
			"tribunal",
			"Tribunal",
			"Tres miradas, y se queda en lo que coinciden",
			face(Cloud, GREY),
			Unbroken,
		),
		listing(
			"catador",
			"Catador",
			"Escribe las pruebas que le faltan a la tarea",
			face(Egg, GREEN),
			Unbroken,
		),
		had(
			"reviewer",
			"Revisor",
			"Busca fallos al terminar cada tarea",
			face(Egg, ORANGE),
			Unbroken,
		),
		listing(
			"archivero",
			"Archivero",
			"Avisa de cambios en los datos sin vuelta atrás",
			face(Box, SKY),
			Unbroken,
		),
		listing(
			"cronometro",
			"Cronómetro",
			"Dice qué tarda, cuánto y desde qué cambio",
			face(Hexagon, ORANGE),
			Unbroken,
		),
		listing(
			"ganzua",
			"Ganzúa",
			"Intenta colarse en tu web, dentro de la caja",
			face(Peak, GREEN),
			Safe,
		),
		listing(
			"cerrojo",
			"Cerrojo",
			"Repasa cada entrada y quién puede pasar",
			face(Box, YELLOW),
			Safe,
		),
		had(
			"security",
			"Seguridad",
			"Mira accesos, pagos y claves",
			face(Box, GREEN),
			Safe,
		),
		listing(
			"pincel",
			"Pincel",
			"Compara cada pantalla con tu diseño",
			face(Drop, VIOLET),
			Pleasant,
		),
		listing(
			"viajero",
			"Viajero",
			"Lo usa en móvil, tableta y ordenador",
			face(Peak, SKY),
			Pleasant,
		),
		listing(
			"contraste",
			"Contraste",
			"Que se lea bien y se use con el teclado",
			face(Egg, PINK),
			Pleasant,
		),
		had(
			"interface",
			"Interfaz",
			"Mira lo que se ve en cada cambio",
			face(Capsule, BLUE),
			Pleasant,
		),
		listing(
			"corrector",
			"Corrector",
			"Frases cortas, sin faltas y con tus palabras",
			face(Capsule, YELLOW),
			Pleasant,
		),
		had(
			"texts",
			"Textos",
			"Que los avisos se entiendan",
			face(Drop, ROSE),
			Pleasant,
		),
	]
	.into_iter()
	.map(Arc::new)
	.collect()
}

fn found(now: SystemTime) -> Vec<Arc<Found>> {
	let at = |seconds| UNIX_EPOCH + Duration::from_secs(seconds);
	let ago = |seconds| now - Duration::from_secs(seconds);
	let file = |tool, shown: &str, machine, name: &str, summary: &str, modified, face| {
		let (folder, _) = shown.rsplit_once('/').unwrap_or((shown, ""));
		let project = folder
			.starts_with("recetario/")
			.then(|| (ProjectId(1), "recetario".into(), Look::ALL[0]));
		let Source::Found { path, .. } = found_at(tool, shown, machine) else {
			unreachable!()
		};
		Found {
			path,
			shown: shown.into(),
			folder: folder.into(),
			tool,
			project,
			machine,
			name: name.into(),
			summary: summary.into(),
			manual: Manual {
				instructions: format!("{summary}."),
				..Manual::default()
			},
			modified: Some(modified),
			in_use: false,
			face,
			original: "".into(),
		}
	};
	use Agent::{Claude, Codex, Cursor};
	use BotShape::{Box, Capsule, Cloud, Drop, Egg, Hexagon};
	use Machine::{Mac, Pc};
	let mut all = vec![
		file(
			Claude,
			"~/.claude/agents/interfaz.md",
			Mac,
			"Interfaz",
			"Lo que se ve",
			at(DEC_28),
			face(Capsule, BLUE),
		),
		file(
			Claude,
			"~/.claude/agents/caza-copias.md",
			Mac,
			"caza-copias",
			"Busca código repetido y lo junta",
			ago(DAY),
			face(Capsule, GREY),
		),
		file(
			Claude,
			"~/.claude/agents/sube-la-nota.md",
			Pc,
			"sube-la-nota",
			"Mide la velocidad de la web",
			at(DEC_12),
			face(Hexagon, GREY),
		),
		file(
			Claude,
			"~/.claude/agents/migra-con-calma.md",
			Mac,
			"migra-con-calma",
			"Cambios en los datos, paso a paso",
			at(DEC_2),
			face(Box, GREY),
		),
		file(
			Codex,
			"~/.codex/agents/datos.toml",
			Pc,
			"Datos",
			"Lo que está guardado",
			at(DEC_20),
			face(Hexagon, VIOLET),
		),
		file(
			Codex,
			"~/.codex/agents/prueba-lenta.toml",
			Pc,
			"prueba-lenta",
			"Encuentra las pruebas que más tardan",
			at(NOV_9),
			face(Drop, GREY),
		),
		file(
			Codex,
			"~/.codex/agents/caza-copias.toml",
			Pc,
			"caza-copias",
			"Busca código repetido y lo junta",
			at(NOV_3),
			face(Capsule, GREY),
		),
		file(
			Cursor,
			"~/.cursor/agents/textos.md",
			Mac,
			"Textos",
			"Que se entienda",
			at(DEC_15),
			face(Drop, ROSE),
		),
		file(
			Cursor,
			"~/.cursor/agents/nombres-claros.md",
			Mac,
			"nombres-claros",
			"Propone nombres que se entiendan",
			at(OCT_30),
			face(Egg, GREY),
		),
		file(
			Claude,
			"recetario/.claude/agents/cocina-datos.md",
			Pc,
			"cocina-datos",
			"Sabe cómo se guardan las recetas",
			ago(3 * DAY),
			face(Cloud, GREY),
		),
	];
	for found in &mut all {
		found.in_use = ["Interfaz", "Datos", "Textos"].contains(&found.name.as_str());
	}
	all.into_iter().map(Arc::new).collect()
}

fn installed(tools: &[(Agent, &str)]) -> Vec<Installed> {
	tools
		.iter()
		.map(|&(tool, folder)| Installed {
			tool,
			folder: folder.into(),
			allowed: true,
		})
		.collect()
}

const TOOLS: [(Agent, &str); 3] = [
	(Agent::Claude, "~/.claude/agents"),
	(Agent::Codex, "~/.codex/agents"),
	(Agent::Cursor, "~/.cursor/agents"),
];

pub fn sample(now: SystemTime) -> Agents {
	let ago = |seconds| now - Duration::from_secs(seconds);
	let finding = |face, text: &str, project, task: &str, status, seconds| Finding {
		face,
		text: text.into(),
		project,
		task: task.into(),
		status,
		at: ago(seconds),
	};
	use FindingStatus::{Asks, Fixed};
	Agents {
		ready: true,
		mine: mine(now),
		market: market(),
		found: found(now),
		installed: installed(&TOOLS),
		findings: vec![
			finding(
				face(BotShape::Egg, ORANGE),
				"Una receta sin pasos dejaba la hoja en blanco",
				Look::ALL[0],
				"Exportar recetas a PDF",
				Fixed,
				14 * MINUTE,
			),
			finding(
				face(BotShape::Capsule, BLUE),
				"El botón tapaba el título en el móvil",
				Look::ALL[0],
				"Exportar recetas a PDF",
				Fixed,
				20 * MINUTE,
			),
			finding(
				face(BotShape::Hexagon, VIOLET),
				"Las citas repetidas se guardarían dos veces",
				Look::ALL[2],
				"Importar citas repetidas",
				Asks,
				24 * MINUTE,
			),
			finding(
				face(BotShape::Box, GREEN),
				"El importe llegaba desde el navegador sin comprobar",
				Look::ALL[1],
				"Pago con Bizum",
				Fixed,
				HOUR,
			),
			finding(
				face(BotShape::Drop, ROSE),
				"Dos avisos de error que no decían qué hacer",
				Look::ALL[1],
				"Avisos del pago",
				Fixed,
				DAY,
			),
		],
		spotlight: Some(Spotlight {
			project: "recetario".into(),
			look: Look::ALL[0],
			from: own("Revisor", "", None),
			missed: vec![
				Escaped {
					task: "Exportar recetas a PDF".into(),
					what: "Con una foto grande, el PDF sale sin ella".into(),
					by: Witness::Person,
				},
				Escaped {
					task: "Modo sin conexión".into(),
					what: "Al volver la red se pierde lo último que se apuntó".into(),
					by: Witness::Person,
				},
			],
			listing: "lupa".into(),
			promise: Some("Lupa intenta romperlo antes de darlo por bueno.".into()),
		}),
		to_try: vec![ToTry {
			listing: "lupa".into(),
			task: TaskId(1),
			title: "Exportar recetas a PDF".into(),
			is_tried: true,
		}],
		helper_makes: true,
		..Agents::default()
	}
}

/// The agents of the app, as a reviewer that is called when each task ends would be described.
fn newcomer_market() -> Vec<Arc<Listing>> {
	let mut market = crate::agents::catalog::listings();
	for listing in &mut market {
		if listing.key == "reviewer" {
			Arc::make_mut(listing).title = own(
				"Revisor",
				"Busca fallos",
				Some("Busca fallos al terminar cada tarea"),
			);
		}
	}
	market
}

/// Someone who has not used an agent yet, with two coding tools.
pub fn newcomer() -> Agents {
	Agents {
		ready: true,
		market: newcomer_market(),
		installed: installed(&TOOLS[..2])
			.into_iter()
			.map(|installed| Installed {
				allowed: false,
				..installed
			})
			.collect(),
		..Agents::default()
	}
}
