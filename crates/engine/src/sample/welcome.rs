use std::time::{Duration, SystemTime};

use crate::{
	Agent, Writer, WriterState,
	link::{Linking, Waiting, Way},
};

/// This computer waits for a device that comes with the code.
pub fn linking(now: SystemTime) -> Linking {
	let code = "482-916".parse().expect("it is a code");
	let address = "192.168.1.20:46916".parse().expect("it is an address");
	Linking::Waiting(Waiting {
		code,
		until: now + Duration::from_secs(600),
		ways: vec![Way {
			address,
			mac: format!("curl -fsSL astreo.example/mac | sh -s {code}"),
			linux: format!("curl -fsSL astreo.example/linux | sh -s {code}"),
			page: format!("http://astreo.example/#{code}"),
			invitation: format!("astreo://{address}/{code}"),
		}],
	})
}

/// A computer with both agents installed, and nobody signed in to them yet.
pub fn writers() -> Vec<Writer> {
	[Agent::Claude, Agent::Codex]
		.map(|agent| Writer {
			agent,
			state: WriterState::SignedOut { tried: false },
			has_specialists: true,
		})
		.to_vec()
}
