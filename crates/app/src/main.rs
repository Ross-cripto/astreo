#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() {
	// An agent in its box started it, to reach the tools it has here.
	if astreo_engine::tools::relay() {
		return;
	}
	astreo::run();
}
