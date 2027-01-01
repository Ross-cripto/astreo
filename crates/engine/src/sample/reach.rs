//! What there is to look for in `recetario`, and the two conversations where something is brought.

use std::{
	collections::HashMap,
	sync::Arc,
	time::SystemTime,
};

use crate::{
	BotShape, Brought, Called, Conversation, Entry, Part, Preview, ProjectId, Said, Task,
	TaskState, Written,
	reach::{AtHand, NameKind, Named, ProjectFile},
};

const RECETARIO: ProjectId = ProjectId(1);

/// The closed tasks of `recetario`, the last closed at the end.
pub(super) fn closed(now: SystemTime) -> Vec<Arc<Task>> {
	let mut closed = super::tasks_page().closed;
	closed.sort_by_key(|task| task.at);
	closed
		.into_iter()
		.map(|task| {
			let ago = SystemTime::now()
				.duration_since(task.at)
				.unwrap_or_default();
			Arc::new(Task {
				id: task.task,
				project: RECETARIO,
				title: task.title,
				agent: task.agent,
				state: TaskState::Done,
				changed_at: now - ago,
				branch: None,
			})
		})
		.collect()
}

pub(super) fn files() -> HashMap<ProjectId, Arc<[ProjectFile]>> {
	let tree = super::tree();
	let text = tree.files().map(|path| ProjectFile {
		path: path.into(),
		size: None,
	});
	let picture = ProjectFile {
		path: "publico/recetas/foto-cocido.jpg".into(),
		size: Some(6_000_000),
	};
	HashMap::from([(RECETARIO, text.chain([picture]).collect())])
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

fn specialist(name: &str, purpose: &str, shape: BotShape, color: u32) -> Brought {
	Brought::Bot {
		id: None,
		name: name.into(),
		purpose: purpose.into(),
		shape,
		color,
	}
}

/// The agents for one job that are called from a message.
pub fn helpers() -> Vec<Brought> {
	vec![
		specialist("Revisor", "Busca fallos", BotShape::Egg, 0xe8824a),
		specialist("Interfaz", "Lo que se ve", BotShape::Capsule, 0x5b86e0),
	]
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
	let [_, interface] = &helpers()[..] else {
		unreachable!();
	};
	let said = |text: &str| Said::Text(text.into());
	let picture = concat!(env!("CARGO_MANIFEST_DIR"), "/src/sample/boton.png");
	conversation(vec![
		Entry::Person {
			text: Written::new([
				Part::Brought(interface.clone()),
				Part::Text(" ¿se ve bien ".into()),
				file("src/receta/BotonPdf.tsx"),
				Part::Text(" en un móvil?".into()),
			]),
		},
		Entry::Called(Called {
			name: "Interfaz".into(),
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
	let [reviewer, _] = &helpers()[..] else {
		unreachable!();
	};
	let said = conversation(vec![
		Entry::Person { text: "Sí".into() },
		Entry::Agent {
			text: "Ahora el botón baja debajo del título cuando no caben juntos.".into(),
		},
	]);
	let writing = Written::new([
		Part::Brought(reviewer.clone()),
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
