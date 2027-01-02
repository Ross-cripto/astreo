//! The boards of the panel with terminals. What they show is written by a real shell.

use std::{io::ErrorKind, process::Command, sync::Arc, time::Duration};

use astreo_engine::{
	Halt, TaskId, TaskState, Update, sample,
	terminal::{Opened, Session, SessionId, Size, Stage, Terminal},
};
use astreo_ui::{ActiveTheme, Appearance, TextExt};
use gpui::{App, Context, Entity, Render, Window, div, prelude::*, px};

use super::{Board, board, point_in};
use crate::{
	AppState, Workspace,
	screens::task::panel::{Panel, PanelView},
};

/// What the sample writes with: `p` is a line typed by the person and `t` a file of tests.
const WRITER: &str = r#"
p() { printf '\033[32m❯\033[0m \033[97m%s\033[0m\n' "$1"; }
t() { printf ' \033[32m✓\033[0m %-26s\033[90m%s\033[0m\n' "$1" "$2"; }
total() { printf ' Pruebas  \033[32m148 bien\033[0m   Tiempo  41,3 s\n'; }
"#;

const TESTS: &str = r#"
p 'npm test'
t pruebas/Receta.test.tsx ' 21 pruebas   1,2 s'
t pruebas/Pasos.test.tsx ' 34 pruebas   0,8 s'
t pruebas/pdf.test.ts ' 11 pruebas   6,4 s'
t pruebas/compra.test.ts ' 18 pruebas   0,5 s'
t pruebas/buscar.test.ts ' 12 pruebas   0,4 s'
t pruebas/unidades.test.ts ' 15 pruebas   0,3 s'
t pruebas/datos.test.ts '  9 pruebas   0,6 s'
t pruebas/tiempo.test.ts '  7 pruebas   0,2 s'
t pruebas/Lista.test.tsx '  8 pruebas   0,9 s'
t pruebas/Foto.test.tsx '  5 pruebas   0,7 s'
t pruebas/App.test.tsx '  4 pruebas   1,1 s'
t pruebas/Hueco.test.tsx '  4 pruebas   0,3 s'
echo
total
echo
p 'npm run pdf cocido'
printf ' cocido.pdf   \033[90m2 hojas   184 KB   1,3 s\033[0m\n\n'
p 'git status --short'
for f in Foto Pasos Receta; do printf ' \033[33mM\033[0m src/receta/%s.tsx\n' $f; done
printf ' \033[33mM\033[0m src/receta/imprimir.css\n \033[32mA\033[0m src/receta/BotonPdf.tsx\n'
printf ' \033[33mM\033[0m pruebas/Receta.test.tsx\n\n\033[32m❯\033[0m '
"#;

const FEW_TESTS: &str = r#"
p 'npm test'
t pruebas/Receta.test.tsx ' 21 pruebas   1,2 s'
t pruebas/Pasos.test.tsx ' 34 pruebas   0,8 s'
t pruebas/pdf.test.ts ' 11 pruebas   6,4 s'
printf '   \033[90m9 archivos más\033[0m\n'
total
printf '\033[32m❯\033[0m '
"#;

const TERMINAL: (PanelView, Option<PanelView>) = (PanelView::Terminal, None);

const QUIET: &str = r"printf '\033[90mexportar-pdf $ \033[0m'";

/// The one of the last of the four panels: each screen goes to a single view.
const ANOTHER: TaskId = TaskId(2);

pub fn boards() -> Vec<Board> {
	vec![
		board("Terminal", |workspace, window, cx| {
			show(workspace, three(TESTS), TERMINAL, window, cx);
		}),
		Board {
			data: |now| {
				let mut data = sample::data(now);
				data.webs.insert(sample::PDF, sample::web_over_another());
				data
			},
			..board("Dividido", |workspace, window, cx| {
				if let Some(screen) = workspace.read(cx).task(sample::PDF) {
					let panel = screen.read(cx).panel().clone();
					let preview = panel.update(cx, |panel, cx| panel.preview(window, cx));
					point_in(&preview, window, cx);
				}
				let views = (PanelView::Preview, Some(PanelView::Terminal));
				show(workspace, three(FEW_TESTS), views, window, cx);
			})
		},
		Board {
			size: (1440., 460.),
			..board("VacioPaneles", |workspace, window, cx| {
				let state = workspace.read(cx).state().clone();
				state.update(cx, |state, cx| {
					let (changes, conversation) = Default::default();
					state.apply(Update::Changes(sample::PDF, changes), cx);
					state.apply(Update::Conversation(sample::PDF, conversation), cx);
					state.apply(Update::Review(sample::PDF, Arc::default()), cx);
					let mut world = (*state.world).clone();
					let projects = world.projects.iter_mut().map(Arc::make_mut);
					let mut tasks = projects.flat_map(|project| &mut project.tasks);
					if let Some(task) = tasks.find(|task| task.id == sample::PDF) {
						Arc::make_mut(task).state = TaskState::Working {
							doing: "Leyendo el proyecto".into(),
						};
					}
					state.apply(Update::World(Arc::new(world)), cx);
					let quiet = vec![session(1, None, QUIET)];
					state.apply(Update::Terminals(ANOTHER, quiet.into()), cx);
				});
				window.replace_root(cx, |window, cx| Panels::new(&state, window, cx));
				window.activate_window();
				write_it();
			})
		},
		// These have no drawing.
		Board {
			appearance: Appearance::Light,
			..board("TerminalClara", |workspace, window, cx| {
				show(workspace, three(TESTS), TERMINAL, window, cx);
			})
		},
		board("DosVistas", |workspace, window, cx| {
			let views = (PanelView::Changes, Some(PanelView::Terminal));
			show(workspace, three(FEW_TESTS), views, window, cx);
		}),
		Board {
			size: (980., 620.),
			..board("TerminalEstrecha", |workspace, window, cx| {
				let names = [
					"servidor",
					"pruebas",
					"un nombre que no cabe de ninguna manera",
					"datos",
					"consola",
				];
				let sessions = (1..).zip(names);
				let sessions = sessions.map(|(id, name)| session(id, Some(name), FEW_TESTS));
				show(workspace, sessions.collect(), TERMINAL, window, cx);
			})
		},
		board("TerminalTerminada", |workspace, window, cx| {
			let ended = session(1, None, "p 'npm test'\nexit 1");
			show(workspace, vec![ended], TERMINAL, window, cx);
		}),
		board("TerminalFallida", |workspace, window, cx| {
			let failed = Session {
				stage: Stage::Failed(Halt::Terminal(ErrorKind::NotFound)),
				..session(1, None, "")
			};
			show(workspace, vec![failed], TERMINAL, window, cx);
		}),
	]
}

/// The four views of a task that has just begun.
struct Panels([Entity<Panel>; 4]);

impl Panels {
	fn new(state: &Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
		let views = [
			PanelView::Changes,
			PanelView::Audit,
			PanelView::Preview,
			PanelView::Terminal,
		];
		Self(views.map(|view| {
			let task = match view {
				PanelView::Terminal => ANOTHER,
				_ => sample::PDF,
			};
			let panel = cx.new(|cx| Panel::new(task, state.clone(), window, cx));
			panel.update(cx, |panel, cx| panel.show(view, window, cx));
			panel
		}))
	}
}

impl Render for Panels {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let panels = self.0.iter().cloned();
		let theme = cx.theme();
		div()
			.size_full()
			.flex()
			.gap(px(20.))
			.p(px(24.))
			.bg(theme.page)
			.text_color(theme.text_1)
			.sans()
			.children(panels.map(|panel| div().flex_1().min_w_0().h_full().child(panel)))
	}
}

/// Gives the task its terminals and puts the views in its panel, with the second terminal in sight.
fn show(
	workspace: &Entity<Workspace>,
	sessions: Vec<Session>,
	(above, below): (PanelView, Option<PanelView>),
	window: &mut Window,
	cx: &mut App,
) {
	let second = sessions.get(1).map(|session| session.id);
	let state = workspace.read(cx).state().clone();
	state.update(cx, |state, cx| {
		state.apply(Update::Terminals(sample::PDF, sessions.into()), cx);
	});
	write_it();
	window.activate_window();
	let Some(screen) = workspace.read(cx).task(sample::PDF) else {
		return;
	};
	let panel = screen.read(cx).panel().clone();
	// Once the panel has heard of them.
	window.defer(cx, move |window, cx| {
		panel.update(cx, |panel, cx| {
			if let Some(second) = second {
				let terminals = panel.terminals().clone();
				terminals.update(cx, |terminals, cx| terminals.show(second, window, cx));
			}
			match below {
				Some(below) => panel.split(above, below, window, cx),
				None => panel.show(above, window, cx),
			}
		});
	});
}

fn three(text: &str) -> Vec<Session> {
	vec![
		session(1, Some("servidor"), ""),
		session(2, Some("pruebas"), text),
		session(3, None, ""),
	]
}

/// A shell takes an instant to start and write it all.
fn write_it() {
	std::thread::sleep(Duration::from_millis(150));
}

fn session(id: u64, name: Option<&str>, text: &str) -> Session {
	let mut command = Command::new("/bin/sh");
	command.args(["-c", &format!("{WRITER}{text}\nread wait")]);
	let size = Size {
		columns: 80,
		rows: 40,
		cell_width: 8,
		cell_height: 19,
	};
	let (terminal, screens) = Terminal::start(command, size).expect("there is a shell");
	let terminal = Arc::new(terminal);
	Session {
		id: SessionId(id),
		name: name.map(Into::into),
		number: 1,
		stage: Stage::Open(Opened { terminal, screens }),
	}
}
