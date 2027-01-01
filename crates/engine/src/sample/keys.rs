//! The keys that are drawn. Nobody has their values.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::{DAY, HOUR, MINUTE, RECETARIO};
use crate::{AskedKey, Key, Keys, ProjectId, TaskId, sandbox::KeyId};

const SHOP: ProjectId = ProjectId(2);
const CALENDAR: ProjectId = ProjectId(3);
const BIZUM: TaskId = TaskId(4);

pub fn keys(now: SystemTime) -> Keys {
	let ago = |seconds| now - Duration::from_secs(seconds);
	// Its day is in sight: the 12th of December of 2026.
	let day = UNIX_EPOCH + Duration::from_secs(1_797_076_800);
	let all = [
		(SHOP, "STRIPE_CLAVE", "api.stripe.com", ago(9 * MINUTE)),
		(SHOP, "CORREO_CLAVE", "api.resend.com", ago(DAY)),
		(SHOP, "MAPAS_CLAVE", "api.mapbox.com", day),
		(
			RECETARIO,
			"FOTOS_CLAVE",
			"api.cloudinary.com",
			ago(2 * HOUR),
		),
		(RECETARIO, "DATOS_CLAVE", "db.neon.tech", ago(2 * MINUTE)),
		(
			CALENDAR,
			"CALENDARIO_CLAVE",
			"www.googleapis.com",
			ago(24 * MINUTE),
		),
	];
	let keys = (1..)
		.zip(all)
		.map(|(number, (project, name, host, used))| Key {
			id: KeyId::read(&format!("{number:032x}")).expect("the sample is valid"),
			project,
			name: name.into(),
			hosts: vec![host.into()],
			used: Some(used),
		});
	Keys {
		keys: keys.collect(),
		asked: vec![AskedKey {
			task: BIZUM,
			name: "BIZUM_CLAVE".into(),
			host: "api.redsys.es".into(),
		}],
		removed: None,
	}
}
