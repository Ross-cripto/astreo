//! The computer of the design, and what its person chose.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::{
	Account, Agent, Appearance, Computer, Copies, Device, DeviceId, DeviceKind, Language, Load,
	ModelChoice, Other, Program, Service, Settings, Share,
};

/// Memory counts by 1024 and disks by 1000.
const GIB: u64 = 1 << 30;
const GB: u64 = 1_000_000_000;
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
	// The day is in sight, so it is always the one of the design: the 29th of December of 2026.
	let joined = |days: u64| UNIX_EPOCH + Duration::from_secs(1_798_552_800 + days * DAY);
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
		updates_itself: true,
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
				used: 18 * GIB,
				total: 32 * GIB,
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
				since: joined(0),
				agents: vec![Agent::Claude, Agent::Cursor],
				agent_count: 5,
			},
			Device {
				id: DeviceId(2),
				kind: DeviceKind::Phone,
				name: "Móvil".into(),
				last_seen: Some(ago(20 * MINUTE)),
				since: joined(1),
				agents: Vec::new(),
				agent_count: 0,
			},
		],
	}
}
