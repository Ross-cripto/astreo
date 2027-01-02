//! What there is to look for in `recetario`, and the two conversations where something is brought.

use std::{collections::HashMap, sync::Arc, time::SystemTime};

use crate::{
	BotShape, Brought, Called, Conversation, Entry, Part, Preview, ProjectId, Said, Title, Written,
	reach::{AtHand, Beside, NameKind, Named, ProjectFile, Who},
};

const RECETARIO: ProjectId = ProjectId(1);

pub(super) fn files() -> HashMap<Beside, Arc<[ProjectFile]>> {
	let tree = super::tree();
	let text = tree.files().map(|path| ProjectFile {
		path: path.into(),
		size: None,
	});
	let picture = ProjectFile {
		path: "publico/recetas/foto-cocido.jpg".into(),
		size: Some(6_000_000),
	};
	HashMap::from([(Beside::Project(RECETARIO), text.chain([picture]).collect())])
}

pub(super) fn at_hand() -> AtHand {
	AtHand {
		names: vec![Named {
			name: "achicarFoto".into(),
			kind: NameKind::Function,
			path: "src/receta/Foto.tsx".into(),
			first: 18,
			last: 31,
		}],
		preview: true,
		terminal: true,
	}
}

/// An agent of the person, as it is called in a message.
fn agent(name: &str) -> Brought {
	let agents = super::agents::sample(SystemTime::now());
	let called = agents.mine.iter().find_map(|agent| match &agent.title {
		Title::Own {
			name: own, summary, ..
		} if own == name => Some(Brought::Bot {
			who: Who::Agent(agent.id),
			name: name.into(),
			purpose: summary.clone(),
			shape: agent.face.shape,
			color: agent.face.color,
		}),
		_ => None,
	});
	called.expect("it is in the sample")
}

fn file(path: &str) -> Part {
	Part::Brought(Brought::File { path: path.into() })
}

fn conversation(entries: Vec<Entry>) -> Conversation {
	Conversation {
		entries: entries.into_iter().map(Arc::new).collect(),
		model: "Opus 5.6".into(),
		..Conversation::default()
	}
}

/// The person called an agent, and it answered with a picture.
pub fn calling() -> Conversation {
	let said = |text: &str| Said::Text(text.into());
	let picture = concat!(env!("CARGO_MANIFEST_DIR"), "/src/sample/boton.png");
	conversation(vec![
		Entry::Person {
			text: Written::new([
				Part::Brought(agent("Interfaz")),
				Part::Text(" ¿se ve bien ".into()),
				file("src/receta/BotonPdf.tsx"),
				Part::Text(" en un móvil?".into()),
			]),
		},
		Entry::Called(Called {
			name: "Interfaz".into(),
			included: None,
			shape: BotShape::Capsule,
			color: 0x5b86e0,
			said: vec![
				said("El botón tapa el título. Lo demás se ve bien."),
				Said::Picture(Preview::Image(picture.into())),
				said("¿Lo arreglo?"),
			],
		}),
	])
}

/// What came after, with the message the person is writing.
pub fn looking_for() -> (Conversation, Written) {
	let said = conversation(vec![
		Entry::Person { text: "Sí".into() },
		Entry::Agent {
			text: "Ahora el botón baja debajo del título cuando no caben juntos.".into(),
		},
	]);
	let writing = Written::new([
		Part::Brought(agent("Revisor")),
		Part::Text(" mira si ".into()),
		Part::Brought(Brought::Lines {
			path: "src/receta/imprimir.css".into(),
			first: 40,
			last: 58,
		}),
		Part::Text(" recorta las fotos grandes de @foto".into()),
	]);
	(said, writing)
}
