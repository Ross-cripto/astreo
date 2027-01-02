//! The web of the task of the drawings, with a page that no browser moves.

use std::{path::PathBuf, sync::Arc};

use crate::{
	browser::{Area, Hands, Kind, Page, Pointed, Sight, Spot, Touch},
	web::{Run, Served, Web, WebStage},
};

const SERVER: &str = "http://localhost:5173";

fn runs() -> Vec<Run> {
	["npm run dev"].into_iter().filter_map(Run::read).collect()
}

pub fn web() -> Web {
	with_page(include_bytes!("gazpacho.png"))
}

/// The same when something else is below it.
pub fn web_over_another() -> Web {
	with_page(include_bytes!("gazpacho-half.png"))
}

fn with_page(picture: &'static [u8]) -> Web {
	let sight = Sight {
		address: format!("{SERVER}/recetas/gazpacho"),
		can_go_back: true,
		..Sight::default()
	};
	Web {
		runs: runs(),
		stage: WebStage::On(Served {
			address: SERVER.into(),
			outside: Some(SERVER.into()),
			folder: PathBuf::new(),
		}),
		page: Some(Page::still(picture, 2., Hands::Person, sight)),
	}
}

pub fn web_at(stage: WebStage) -> Web {
	Web {
		runs: runs(),
		stage,
		page: None,
	}
}

/// The page that a bot has open, as it touches one of the flights.
pub fn flights() -> Arc<Page> {
	let touch = Touch {
		at: Spot { x: 750.61, y: 279. },
		place: Area {
			x: 36.,
			y: 236.,
			width: 778.,
			height: 70.,
		},
		radius: 8.,
	};
	let sight = Sight {
		address: "https://vuelasur.example/madrid-lisboa".into(),
		touched: Some(touch),
		..Sight::default()
	};
	Page::still(include_bytes!("bots/vuelos.png"), 1.6, Hands::Bot, sight)
}

/// The page where the person pays what the bot found.
pub fn payment() -> Arc<Page> {
	let sight = Sight {
		address: "https://vuelasur.example/pago".into(),
		can_go_back: true,
		can_go_forward: true,
		..Sight::default()
	};
	let page = Page::still(include_bytes!("bots/pago.png"), 2., Hands::Bot, sight);
	page.give(Hands::Person);
	page
}

/// The page where a bot tries what was just changed.
pub fn shop() -> Arc<Page> {
	let sight = Sight {
		address: "https://tienda.example/carrito".into(),
		..Sight::default()
	};
	Page::still(include_bytes!("bots/tienda.png"), 2., Hands::Bot, sight)
}

/// What the person points at in its page.
pub fn pointed() -> Arc<Pointed> {
	Arc::new(Pointed {
		place: Area {
			x: 179.5,
			y: 92.5,
			width: 115.48,
			height: 30.,
		},
		radius: 6.,
		kind: Kind::Button,
		name: "Descargar PDF".into(),
		selector: "main > div > button".into(),
		tag: "<button type=\"button\">".into(),
		source: None,
		picture: None,
	})
}
