//! The first time.

use super::texts;

texts! {
	begin = "Get started" / "Empezar";
	build_another = "Build something else" / "Construir otra cosa";
	step_of(at: usize, of: usize) = "{at} of {of}" / "{at} de {of}";
	go_on = "Continue" / "Seguir";
	not_now = "Not now" / "Ahora no";
	copy = "Copy" / "Copiar";
	copied = "Copied" / "Copiado";

	who_writes = "Who writes the code?" / "¿Quién escribe el código?";
	sign_in = "Sign in" / "Entrar";
	waiting = "Waiting" / "Esperando";
	stop_waiting = "Stop waiting" / "Dejar de esperar";
	not_signed_in = "Couldn’t sign in" / "No se ha podido entrar";
	ready = "Ready" / "Listo";
	missing = "Not installed" / "Sin instalar";
	too_old(version: &str) = "Version {version}" / "Versión {version}";
	no_answer = "It doesn’t answer" / "No responde";
	look_again = "Try again" / "Probar otra vez";
	paste_to_install = "Paste it in your terminal to install it" / "Pégalo en tu terminal para instalarlo";
	paste_to_update(needed: &str) = "Version {needed} is needed. Paste it in your terminal" / "Hace falta la {needed}. Pégalo en tu terminal";

	bring_agents = "Shall I bring your agents?" / "¿Traigo tus agentes?";
	only_read = "I only read them." / "Solo los leo.";
	bring = "Bring them" / "Traerlos";
	bring_those_of(name: &str) = "Bring those of {name}" / "Traer los de {name}";
	one_agent = "You have 1 agent" / "Tienes 1 agente";
	agents(count: usize) = "You have {count} agents" / "Tienes {count} agentes";
	see_them = "See them" / "Verlos";
	no_agents = "I haven’t brought any" / "No he traído ninguno";

	tour = "A walk through Astreo" / "Un paseo por Astreo";
	tour_step(at: usize, of: usize) = "Step {at} of {of}" / "Paso {at} de {of}";
	skip = "Skip" / "Saltar";
	back = "Back" / "Atrás";
	next = "Next" / "Siguiente";
	your_tasks = "Your tasks, by project" / "Tus tareas, por proyecto";
	amber_ones = "In amber, the ones waiting for you." / "En ámbar, las que te esperan.";
	ask_here = "This is where you ask" / "Aquí pides";
	own_copy = "Each task works on its own copy." / "Cada tarea trabaja en su copia.";
	read_changes = "Here you read what changed" / "Aquí lees lo que cambió";
	answer_line = "Click a line and answer on it." / "Toca una línea y contesta encima.";
	audit = "The audit sums it up" / "La auditoría lo resume";
	unchecked_first = "At the top, what is left to check." / "Arriba, lo que falta por comprobar.";
	bots_watch = "Bots keep watch for you" / "Los bots vigilan por ti";
	they_write = "If something happens, they write to you." / "Si pasa algo, te escriben.";
	guardrails = "What can’t happen" / "Lo que no puede pasar";
	nobody_skips = "No agent gets past it." / "Ningún agente se lo salta.";
	i_stay_here = "And this is where I stay" / "Y aquí me quedo yo";
	ask_me = "Ask me anything." / "Pregúntame lo que sea.";
}

#[cfg(feature = "sample")]
texts! {
	add_device = "Add a device" / "Añade un dispositivo";
	a_mac = "A Mac" / "Un Mac";
	your_mac = "Your Mac" / "Tu Mac";
	other_device = "Another device" / "Otro dispositivo";
	your_device = "Your device" / "Tu dispositivo";
	paste_in_mac = "Paste it in the Mac’s terminal" / "Pégalo en la terminal del Mac";
	point_the_camera = "Point the camera or open" / "Apunta con la cámara o abre";
	bring_its_agents = "Shall I bring its agents too?" / "¿Traigo también sus agentes?";
	seen_agents(count: usize, one: &str, other: &str) = "I have seen {count}, from {one} and {other}" / "He visto {count}, de {one} y {other}";
	brought(count: usize) = "All {count} are here" / "Ya están aquí los {count}";
	no = "No" / "No";
}
