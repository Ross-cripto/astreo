use std::{path::Path, time::Duration};

use sysinfo::{DiskRefreshKind, Disks, MemoryRefreshKind, System};

use super::{Load, Share};
use crate::engine::State;

/// The system needs this long to tell how busy a processor is.
const FIRST: Duration = Duration::from_millis(250);

/// Keeps the last measure: how busy a processor is can only be told from one moment to another.
pub(crate) struct Meter {
	system: System,
	disks: Disks,
}

impl Meter {
	fn new() -> Option<Self> {
		let mut system = System::new().ok()?;
		system.refresh_cpu_usage();
		Some(Self {
			system,
			disks: Disks::new().ok()?,
		})
	}

	fn read(&mut self, folder: &Path) -> Load {
		self.system.refresh_cpu_usage();
		self.system
			.refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());
		self.disks
			.refresh_specifics(true, DiskRefreshKind::nothing().with_storage());
		// The mount with the longest path that has the folder is the one it is in.
		let disk = self
			.disks
			.iter()
			.filter(|disk| folder.starts_with(disk.mount_point()))
			.max_by_key(|disk| disk.mount_point().as_os_str().len());
		Load {
			processor: (self.system.global_cpu_usage() / 100.).clamp(0., 1.),
			memory: Share {
				used: self.system.used_memory(),
				total: self.system.total_memory(),
			},
			disk: disk.map_or(Share { used: 0, total: 0 }, |disk| Share {
				used: disk.total_space().saturating_sub(disk.available_space()),
				total: disk.total_space(),
			}),
		}
	}
}

impl State {
	pub(crate) fn measure_computer(&mut self) {
		let Some(folder) = self.copies_folder() else {
			return;
		};
		let meter = self.looks.meter.take();
		self.work(
			"load",
			move || {
				let first = meter.is_none();
				let mut meter = meter.or_else(Meter::new)?;
				if first {
					std::thread::sleep(FIRST);
				}
				Some((meter.read(&folder), meter))
			},
			|state, measured| {
				let (load, meter) = measured.unzip();
				state.looks.meter = meter;
				state.change_computer(|computer| computer.load = load);
			},
		);
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn measures_this_computer() {
		let load = Meter::new()
			.unwrap()
			.read(&std::env::temp_dir().canonicalize().unwrap());
		assert!((0. ..=1.).contains(&load.processor));
		assert!(load.memory.used > 0 && load.memory.used <= load.memory.total);
		assert!(load.disk.used > 0 && load.disk.used <= load.disk.total);
	}
}
