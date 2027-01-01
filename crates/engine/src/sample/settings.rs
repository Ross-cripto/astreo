//! The computer of the design, and what its person chose.

use std::time::{Duration, SystemTime};

use crate::{
	Account, Agent, Appearance, Computer, Copies, Device, DeviceId, DeviceKind, Language, Load,
	ModelChoice, Other, Program, Service, Settings, Share,
};

const GB: u64 = 1 << 30;
const MINUTE: u64 = 60;
const DAY: u64 = 24 * 60 * MINUTE;

pub fn settings() -> Settings {
	Settings {
		appearance: Appearance::Dark,
		language: Language::Es,
		..Settings::default()
	}
}

pub fn computer(now: SystemTime) -> Computer {
	let ago = |seconds| now - Duration::from_secs(seconds);
	let account = |service, plan: Option<&str>| Account {
		service,
		plan: plan.map(str::to_owned),
	};
	let program = |agent, version: &str| Program {
		agent,
		version: Some(version.into()),
		trouble: None,
	};
	let model = |agent, id: Option<&str>, name: &str| ModelChoice {
		agent,
		id: id.map(str::to_owned),
		name: name.into(),
	};
	Computer {
		version: "0.4".into(),
		accounts: vec![
			account(Service::Claude, Some("max")),
			account(Service::Codex, Some("plus")),
			account(Service::GitHub, None),
		],
		// A second one, of their work.
		others: vec![Other {
			service: Service::GitHub,
			installed: true,
		}],
		signing_in: None,
		programs: vec![program(Agent::Claude, "2.1"), program(Agent::Codex, "0.80")],
		models: vec![
			model(Agent::Claude, Some("opus"), "Opus 5.6"),
			model(Agent::Claude, Some("sonnet"), "Sonnet 5.6"),
			model(Agent::Claude, Some("haiku"), "Haiku 5.5"),
			model(Agent::Codex, None, "Codex"),
		],
		load: Some(Load {
			processor: 0.34,
			memory: Share {
				used: 18 * GB,
				total: 32 * GB,
			},
			disk: Share {
				used: 412 * GB,
				total: 1000 * GB,
			},
		}),
		copies: Some(Copies {
			open: 21 * GB,
			closed: 38 * GB,
			deleting: false,
		}),
		starts: Some(true),
		devices: vec![
			Device {
				id: DeviceId(1),
				kind: DeviceKind::Computer,
				name: "Mac".into(),
				last_seen: None,
				since: ago(2 * DAY),
				agents: vec![Agent::Claude, Agent::Cursor],
				agent_count: 5,
			},
			Device {
				id: DeviceId(2),
				kind: DeviceKind::Phone,
				name: "Móvil".into(),
				last_seen: Some(ago(20 * MINUTE)),
				since: ago(DAY),
				agents: Vec::new(),
				agent_count: 0,
			},
		],
	}
}
