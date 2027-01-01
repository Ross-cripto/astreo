//! Puts the notices of everything Astreo is built with inside the program. Packaging makes them
//! and names the file in `ASTREO_NOTICES`; without it the app has none to show.

use std::{env, fs, path::PathBuf};

fn main() {
	println!("cargo:rerun-if-env-changed=ASTREO_NOTICES");
	println!("cargo:rerun-if-changed=build.rs");
	let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo says where")).join("notices.txt");
	let notices = match env::var_os("ASTREO_NOTICES") {
		Some(file) if !file.is_empty() => {
			println!("cargo:rerun-if-changed={}", PathBuf::from(&file).display());
			fs::read(&file).expect("the file of ASTREO_NOTICES can be read")
		}
		_ => Vec::new(),
	};
	fs::write(out, notices).expect("the build folder can be written");
}
