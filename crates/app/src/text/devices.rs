//! Using Astreo from another computer, in the one that has the projects and in the other.

use astreo_engine::link::{CodeEnd, PairFailure, Words};
use gpui::App;

use super::{Language, texts};

texts! {
	add_device = "Add a device" / "Añade un dispositivo";
	a_mac = "A Mac" / "Un Mac";
	your_mac = "Your Mac" / "Tu Mac";
	other_device = "Another device" / "Otro dispositivo";
	your_device = "Your device" / "Tu dispositivo";
	paste_in_mac = "Paste it in the Mac’s terminal" / "Pégalo en la terminal del Mac";
	point_the_camera = "Point the camera, or write it in Astreo" / "Apunta con la cámara o escríbelo en Astreo";
	another_network = "Use another address" / "Usar otra dirección";
	another_code = "Another code" / "Otro código";
	look_again = "Try again" / "Probar otra vez";
	no_network = "This computer isn’t in any network" / "Este ordenador no está en ninguna red";
	not_open = "Other computers can’t come in" / "Los demás no pueden entrar";
	code_late = "That code has expired" / "Ese código ha caducado";
	code_tried = "That code was tried too many times" / "Ese código se ha probado demasiadas veces";
	code_left = "That device went away" / "Ese dispositivo se ha ido";
	wants_in(name: &str) = "Let {name} in?" / "¿Dejas entrar a {name}?";
	let_in = "Let it in" / "Dejar entrar";

	brought(count: usize) = "All {count} are here" / "Ya están aquí los {count}";
	brought_one = "Its agent is here" / "Ya está aquí su agente";
	take_agents = "Shall I take your agents too?" / "¿Llevo también tus agentes?";
	take = "Take them" / "Llevarlos";
	taking = "Taking them" / "Llevándolos";
	taken(count: usize, name: &str) = "All {count} are on {name}" / "Ya están los {count} en {name}";
	taken_one(name: &str) = "It is on {name}" / "Ya está en {name}";
	seen_agents(count: usize, one: &str, other: &str) = "I have seen {count}, from {one} and {other}" / "He visto {count}, de {one} y {other}";
	seen_in_one(count: usize, one: &str) = "I have seen {count}, from {one}" / "He visto {count}, de {one}";
	no = "No" / "No";
	done = "Done" / "Listo";

	use_another = "Use another computer" / "Usar otro ordenador";
	use_this_one = "Use the projects of another computer?" / "¿Usar los proyectos de otro ordenador?";
	same_code = "The code has to be the one you see on that computer." / "El código tiene que ser el que ves en ese ordenador.";
	say_yes_there = "Now say yes on that computer." / "Ahora di que sí en ese ordenador.";
	address_and_code = "Its address and its code" / "Su dirección y su código";
	use_it = "Use it" / "Usarlo";
	connecting = "Connecting" / "Conectando";
	not_now = "Not now" / "Ahora no";
	stops_here = "The agents that work here now will stop." / "Los agentes que trabajan aquí ahora se pararán.";
	not_an_address = "An address and a code are needed, like 192.168.1.20:46916 482-916" / "Hacen falta una dirección y un código, como 192.168.1.20:46916 482-916";

	silent(name: &str) = "{name} doesn’t answer" / "{name} no responde";
	not_let_in(name: &str) = "{name} doesn’t let this computer in" / "{name} no deja entrar a este ordenador";
	taken_out(name: &str) = "This computer no longer uses {name}" / "Este ordenador ya no usa {name}";
	update_this(name: &str) = "Update Astreo here to use {name}" / "Actualiza Astreo aquí para usar {name}";
	update_that(name: &str) = "Update Astreo on {name}" / "Actualiza Astreo en {name}";
	use_own = "Use this one" / "Usar este";
	in_use = "Computer in use" / "Ordenador en uso";
	stop_using = "Stop using it" / "Dejar de usarlo";

	choose_folder(name: &str) = "Choose a folder on {name}" / "Elige una carpeta de {name}";
	folder_over = "Parent folder" / "Carpeta de arriba";
	choose = "Choose" / "Elegir";
	no_folders = "There are no folders here" / "Aquí no hay carpetas";
	not_read = "That folder can’t be read" / "Esa carpeta no se puede leer";
}

// Only the drawing asks it here: for real it is asked where the agents are.
#[cfg(feature = "sample")]
texts! {
	bring_its_agents = "Shall I bring its agents too?" / "¿Traigo también sus agentes?";
}

pub fn why_not(failure: PairFailure, cx: &App) -> &'static str {
	let spanish = super::language(cx) == Language::Spanish;
	match (failure, spanish) {
		(PairFailure::Away, false) => "Nobody answers at that address",
		(PairFailure::Away, true) => "Nadie responde en esa dirección",
		(PairFailure::NotWaiting, false) => {
			"It isn’t waiting for a device. Ask it for another code"
		}
		(PairFailure::NotWaiting, true) => {
			"No está esperando a ningún dispositivo. Pídele otro código"
		}
		(PairFailure::NotTheCode, false) => "That isn’t its code",
		(PairFailure::NotTheCode, true) => "Ese no es su código",
		(PairFailure::NotLetIn, false) => "That computer didn’t let this one in",
		(PairFailure::NotLetIn, true) => "Ese ordenador no ha dejado entrar a este",
		(PairFailure::Disk, false) => "It could not be saved on this computer",
		(PairFailure::Disk, true) => "No se ha podido guardar en este ordenador",
	}
}

pub fn ended(end: CodeEnd, cx: &App) -> &'static str {
	match end {
		CodeEnd::Late => code_late(cx),
		CodeEnd::Tried => code_tried(cx),
		CodeEnd::Left => code_left(cx),
	}
}

/// What is read in the device that is added, before it has Astreo or opens it.
pub fn words(language: Language) -> Words {
	match language {
		Language::English => Words {
			language: "en".into(),
			title: "Use this computer from another".into(),
			by_hand: "Look for “Use another computer” in Astreo and write the code of that computer after this address:".into(),
			get: "If you don’t have Astreo yet:".into(),
			phone: "Astreo isn’t on phones yet.".into(),
			missing: "Astreo isn’t installed on this computer. Get it here:".into(),
			no_code: "That isn’t the whole command. Copy it again in the other computer.".into(),
		},
		Language::Spanish => Words {
			language: "es".into(),
			title: "Usa este ordenador desde otro".into(),
			by_hand: "Busca «Usar otro ordenador» en Astreo y escribe el código de ese ordenador detrás de esta dirección:".into(),
			get: "Si aún no tienes Astreo:".into(),
			phone: "Astreo todavía no está en el teléfono.".into(),
			missing: "Astreo no está instalado en este ordenador. Consíguelo aquí:".into(),
			no_code: "Esa no es la orden entera. Cópiala otra vez en el otro ordenador.".into(),
		},
	}
}

/// What the terminal says in a computer where Astreo runs without a window.
pub struct Terminal {
	pub walls: &'static str,
	pub no_walls: &'static str,
	pub main: &'static str,
	pub keys: &'static str,
	pub yours: &'static str,
	pub open_it: &'static str,
	pub or_paste: &'static str,
	pub code: &'static str,
	pub once: &'static str,
	/// After the name of who comes.
	pub wants_in: &'static str,
	pub yes_or_no: &'static str,
	pub yes: &'static [&'static str],
	pub nobody: &'static str,
	pub joined: &'static str,
	pub late: &'static str,
	pub no_network: &'static str,
	pub not_open: &'static str,
	pub runs: &'static str,
	pub has_window: &'static str,
	pub not_opened: &'static str,
	pub ended: &'static str,
	pub failed: &'static str,
	pub silent: &'static str,
	pub not_set_up: &'static str,
	pub opens: &'static str,
	pub serves: &'static str,
	pub version: &'static str,
	/// Before what was written.
	pub not_an_option: &'static str,
}

pub fn terminal(language: Language) -> &'static Terminal {
	match language {
		Language::English => &Terminal {
			walls: "The agents, each shut in the copy of its task",
			no_walls: "The agents can’t be shut in, so they won’t start",
			main: "main closed: nothing gets in without your yes",
			keys: "Your keys, kept where they can’t see them",
			yours: "It only opens from your computers",
			open_it: "Done. Open it here:",
			or_paste: "Or paste this in the terminal of the other computer:",
			code: "with the code",
			once: "It works once, for 10 minutes.",
			wants_in: "wants to come in. Is it yours?",
			yes_or_no: "[y/N]",
			yes: &["y", "yes"],
			nobody: "Nobody can say yes here. Paste the command in that computer, or start astreo --serve in a terminal",
			joined: "It can be used from",
			late: "That code is of no use any more. For another one: astreo --serve",
			no_network: "This computer isn’t in any network",
			not_open: "Other computers can’t come in",
			runs: "Astreo is running. To add a device, from another terminal: astreo --serve",
			has_window: "Astreo is open in this computer, with its window. Devices are added in its settings.",
			not_opened: "Your data can’t be opened",
			ended: "Astreo was closed",
			failed: "Astreo has stopped: something failed inside",
			silent: "Astreo doesn’t answer. See why with: systemctl --user status astreo",
			not_set_up: "It could not be set to keep running",
			opens: "Opens Astreo",
			serves: "Runs it without a window, for your other computers",
			version: "Says which one it is",
			not_an_option: "There is no option",
		},
		Language::Spanish => &Terminal {
			walls: "Los agentes, encerrados en la copia de su tarea",
			no_walls: "No se puede encerrar a los agentes, así que no empezarán",
			main: "main cerrado: solo entra con tu sí",
			keys: "Tus claves, guardadas donde no las ven",
			yours: "Solo se abre desde tus máquinas",
			open_it: "Ya está. Ábrelo aquí:",
			or_paste: "O pega esto en la terminal del otro ordenador:",
			code: "con el código",
			once: "Sirve una vez, durante 10 minutos.",
			wants_in: "quiere entrar. ¿Es tuyo?",
			yes_or_no: "[s/N]",
			yes: &["s", "si", "sí"],
			nobody: "Aquí nadie puede decir que sí. Pega la orden en ese ordenador, o abre astreo --serve en una terminal",
			joined: "Ya se puede usar desde",
			late: "Ese código ya no sirve. Para otro: astreo --serve",
			no_network: "Este ordenador no está en ninguna red",
			not_open: "Los demás no pueden entrar",
			runs: "Astreo está en marcha. Para añadir un dispositivo, desde otra terminal: astreo --serve",
			has_window: "Astreo está abierto en este ordenador, con su ventana. Los dispositivos se añaden en sus ajustes.",
			not_opened: "No se pueden abrir tus datos",
			ended: "Astreo se ha cerrado",
			failed: "Astreo se ha parado: algo ha fallado por dentro",
			silent: "Astreo no responde. Mira por qué con: systemctl --user status astreo",
			not_set_up: "No se ha podido dejar en marcha",
			opens: "Abre Astreo",
			serves: "Lo deja en marcha sin ventana, para tus otros ordenadores",
			version: "Dice cuál es",
			not_an_option: "No existe la opción",
		},
	}
}
