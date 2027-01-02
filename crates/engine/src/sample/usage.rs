//! What was spent in the 30 days the drawing shows, and how the accounts are.

use std::{
	collections::HashMap,
	sync::Arc,
	time::{Duration, SystemTime, UNIX_EPOCH},
};

use super::{
	VIGIA, computer,
	home::{begins, first_day},
};
use crate::{
	AccountUse, Agent, BotId, BotState, Data, ProjectId, RecentTask, Spender, Spending, TaskId,
	TaskState, Usage, add_up,
	agent::{Quota, Window},
	project::{Day, Period},
};

/// Of each day of December from the 2nd: hundreds of thousands of tokens of Claude and of Codex.
const DAYS: [(u64, u64); 30] = [
	(63, 10),
	(59, 5),
	(66, 17),
	(29, 5),
	(18, 0),
	(47, 13),
	(48, 0),
	(69, 13),
	(68, 22),
	(51, 0),
	(30, 0),
	(18, 0),
	(62, 15),
	(80, 12),
	(65, 0),
	(66, 26),
	(65, 13),
	(37, 0),
	(22, 0),
	(65, 20),
	(64, 4),
	(52, 17),
	(34, 7),
	(13, 0),
	(30, 0),
	(25, 0),
	(70, 16),
	(86, 28),
	(101, 34),
	(84, 20),
];

/// Who spent it, also in hundreds of thousands. `tienda` and `recetario` are the two that work
/// with both agents.
const SPENDERS: [(Spender, u64, u64); 9] = [
	(Spender::Project(ProjectId(2)), 403, 228),
	(Spender::Project(ProjectId(1)), 413, 69),
	(Spender::Project(ProjectId(3)), 217, 0),
	(Spender::Project(ProjectId(5)), 94, 0),
	(Spender::Project(ProjectId(4)), 32, 0),
	(Spender::Bot(BotId(4)), 178, 0),
	(Spender::Bot(BotId(3)), 126, 0),
	(Spender::Bot(BotId(1)), 83, 0),
	(Spender::Bot(BotId(2)), 41, 0),
];

/// The last tasks, and what each one spent in hundreds of thousands.
const TASKS: [(&str, u64); 20] = [
	("Escalar cantidades", 5),
	("Fotos que no cargaban", 7),
	("Galería", 8),
	("Correo de pedido", 9),
	("Copias de seguridad", 11),
	("Recordatorio de citas", 12),
	("Modo oscuro", 14),
	("Buscar por ingrediente", 16),
	("Filtros de la tienda", 17),
	("Importar citas repetidas", 19),
	("Zonas horarias", 20),
	("Cupones de descuento", 22),
	("Arreglar el cambio de hora", 24),
	("Lista de la compra", 26),
	("Pago con Bizum", 29),
	("Login con enlace", 30),
	("Quitar el carrito viejo", 33),
	("Exportar recetas a PDF", 41),
	("Facturas en PDF", 63),
	("Reservas desde la web", 78),
];

/// Takes what each one spent from the days in order, so that both add up to the same.
fn spending(agent: Agent) -> Vec<Spending> {
	let of = |(claude, codex): (u64, u64)| match agent {
		Agent::Codex => codex,
		_ => claude,
	};
	let first = Day::from_ymd_opt(2026, 12, 2).expect("a day of December");
	let mut days = first.iter_days().zip(DAYS.map(of));
	let (mut day, mut left) = days.next().expect("there are days");
	let mut all = Vec::new();
	for (spender, claude, codex) in SPENDERS {
		let mut owed = of((claude, codex));
		while owed > 0 {
			if left == 0 {
				let Some(next) = days.next() else {
					break;
				};
				(day, left) = next;
				continue;
			}
			let tokens = owed.min(left);
			(owed, left) = (owed - tokens, left - tokens);
			all.push(Spending {
				day,
				spender,
				agent,
				tokens: tokens * 100_000,
			});
		}
	}
	all
}

fn recent() -> Vec<RecentTask> {
	let task = |(at, (title, tokens)): (usize, (&str, u64))| RecentTask {
		task: TaskId(200 + at as i64),
		title: title.into(),
		tokens: tokens * 100_000,
	};
	TASKS.into_iter().enumerate().map(task).collect()
}

pub fn usage() -> HashMap<Period, Arc<Usage>> {
	let spent = [spending(Agent::Claude), spending(Agent::Codex)].concat();
	let today = Day::from_ymd_opt(2026, 12, 31).expect("a day of December");
	[Period::Week, Period::Month, Period::All]
		.map(|period| (period, Arc::new(add_up(&spent, recent(), period, today))))
		.into()
}

/// The first day of somebody who only has Claude, which is the 1st of January.
pub fn nothing_spent(now: SystemTime) -> Data {
	let today = Day::from_ymd_opt(2027, 1, 1).expect("a day of January");
	let mut computer = computer(now);
	computer
		.programs
		.retain(|program| program.agent == Agent::Claude);
	let usage = |period| {
		let usage = add_up(&[], Vec::new(), period, today);
		(period, Arc::new(usage))
	};
	Data {
		world: first_day(now),
		computer: Arc::new(computer),
		usage: [Period::Week, Period::Month, Period::All].map(usage).into(),
		accounts: new_account(),
		// Without the mark of the one who answers, the app makes another.
		bots: begins(now).bots,
		..Data::default()
	}
}

/// With as many at work as the drawing of the limits has.
pub fn all_at_work(now: SystemTime) -> Data {
	let mut data = super::data(now);
	for project in &mut data.world.projects {
		for task in &mut Arc::make_mut(project).tasks {
			if task.state == TaskState::Sent {
				// In the drawing it has a place, and the list still says this of it.
				let doing = "PR enviado, sin respuesta".into();
				Arc::make_mut(task).state = TaskState::Working { doing };
			}
		}
	}
	for bot in &mut data.world.bots {
		if [VIGIA, BotId(4)].contains(&bot.id) {
			Arc::make_mut(bot).state = BotState::Working;
		}
	}
	data
}

fn window(used: f32, renews_at: SystemTime) -> Option<Window> {
	Some(Window {
		used,
		renews_at: Some(renews_at),
		seen_at: renews_at,
	})
}

pub fn accounts(now: SystemTime) -> Arc<[AccountUse]> {
	const HOUR: u64 = 3600;
	// The drawings are of a Thursday at 11:00.
	let after = |hours: u64, minutes: u64| now + Duration::from_secs(hours * HOUR + minutes * 60);
	[
		AccountUse {
			agent: Agent::Claude,
			quota: Quota {
				hours: window(42., after(7, 0)),
				week: window(61., after(3 * 24 + 9, 0)),
			},
			stopped: false,
		},
		AccountUse {
			agent: Agent::Codex,
			quota: Quota {
				hours: window(8., after(8, 30)),
				week: window(12., after(4 * 24, 0)),
			},
			stopped: false,
		},
	]
	.into()
}

/// An account with nothing spent.
fn new_account() -> Arc<[AccountUse]> {
	// It is never in sight.
	let far = UNIX_EPOCH + Duration::from_secs(4_102_444_800);
	[AccountUse {
		agent: Agent::Claude,
		quota: Quota {
			hours: window(0., far),
			week: window(0., far),
		},
		stopped: false,
	}]
	.into()
}
