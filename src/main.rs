use astreo::{
    app_state::{self, AppState, OpenTarget},
    ui::assets::{AstreoAssets, register_fonts},
};
use gpui::{App, Application, AsyncApp};
use std::{cell::RefCell, path::PathBuf, rc::Rc};

fn app_name() -> &'static str {
    match option_env!("ASTREO_CHANNEL") {
        Some("dev") => "Astreo Dev",
        _ => "Astreo",
    }
}

fn main() {
    let application = Application::new().with_assets(AstreoAssets);
    let open_context: Rc<RefCell<Option<AsyncApp>>> = Rc::new(RefCell::new(None));
    let queued_paths = Rc::new(RefCell::new(Vec::<PathBuf>::new()));
    let queued_notices = Rc::new(RefCell::new(Vec::<String>::new()));
    let url_notices = queued_notices.clone();
    let url_context = open_context.clone();
    let url_queue = queued_paths.clone();
    application.on_open_urls(move |urls| {
        for url in urls {
            match app_state::path_from_file_url(&url) {
                Ok(path) => {
                    if let Some(context) = url_context.borrow().as_ref() {
                        let _ = context.update(|app| {
                            let target = app_state::inicio_target(app);
                            app_state::open_path(path, target, app);
                        });
                    } else {
                        url_queue.borrow_mut().push(path);
                    }
                }
                Err(error) => {
                    let notice = format!("No se pudo abrir {url}: {error}");
                    if let Some(context) = url_context.borrow().as_ref() {
                        let _ = context.update(|app| app_state::set_notice(None, notice, app));
                    } else {
                        url_notices.borrow_mut().push(notice);
                    }
                }
            }
        }
    });
    application.run(move |app: &mut App| {
        app.set_global(AppState::new(app_name()));
        let mut queued_font_notice = None;
        if let Err(error) = register_fonts(app) {
            let notice = format!("No se pudo cargar JetBrains Mono: {error}");
            eprintln!("{notice}");
            queued_font_notice = Some(notice);
        }
        app_state::bind_keys(app);
        *open_context.borrow_mut() = Some(app.to_async());
        app.on_window_closed(|app| {
            app_state::prune_windows(app);
            if app.windows().is_empty() {
                app.quit();
            }
        })
        .detach();
        let mut paths: Vec<PathBuf> = std::env::args_os()
            .skip(1)
            .filter(|argument| !argument.to_string_lossy().starts_with("-psn_"))
            .map(PathBuf::from)
            .collect();
        paths.extend(queued_paths.borrow_mut().drain(..));
        app.global_mut::<AppState>().font_notice = queued_font_notice;
        if paths.is_empty() {
            app_state::show_inicio(app);
        } else {
            let mut failures = Vec::new();
            for path in paths {
                if let Err(error) = app_state::try_open_path(path, OpenTarget::NewWindow, app) {
                    failures.push(error.to_string());
                }
            }
            if !failures.is_empty() {
                app_state::window_open_failed(failures.join("; "), app);
            }
        }
        for notice in queued_notices.borrow_mut().drain(..) {
            app_state::set_notice(None, notice, app);
        }
        app.activate(false);
    });
}
