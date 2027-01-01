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
	no_agents = "I haven’t brought any" / "No he traído ninguno";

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
