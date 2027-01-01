//! How the browser starts: without a window, and with one way out.
//!
//! The pages come from code that an agent wrote. What they can reach is what the wall of the task
//! lets through, and these flags are what sends everything there. The browser keeps its own sandbox,
//! which is what holds a page that breaks its engine.

use std::{fs, io, net::SocketAddr, os::unix::fs::DirBuilderExt, path::Path, process::Command};

use serde_json::json;

/// What browsers do by themselves and would ask the wall for, as if it were the page.
const ERRANDS: &str = "--disable-features=OptimizationHints,PreconnectToSearch,\
	NetworkTimeServiceQuerying,AimServerEligibilityEnabled,AimEnabled,MediaRouter,\
	DialMediaRouteProvider,Translate,AutofillServerCommunication,HttpsUpgrades,\
	GlobalMediaControls,LensOverlay";

const FLAGS: [&str; 26] = [
	"--remote-debugging-pipe",
	"--headless=new",
	"--no-startup-window",
	"--no-first-run",
	"--no-default-browser-check",
	"--no-service-autorun",
	"--no-pings",
	// Without this the services of this computer would be reached directly.
	"--proxy-bypass-list=<-loopback>",
	// No name is resolved here: that is for the wall, once it has decided.
	"--host-resolver-rules=MAP * ~NOTFOUND , EXCLUDE 127.0.0.1",
	"--disable-quic",
	"--force-webrtc-ip-handling-policy=disable_non_proxied_udp",
	"--webrtc-ip-handling-policy=disable_non_proxied_udp",
	"--disable-extensions",
	"--disable-component-extensions-with-background-pages",
	"--disable-default-apps",
	"--disable-background-networking",
	"--disable-component-update",
	"--disable-domain-reliability",
	"--disable-sync",
	"--disable-breakpad",
	"--disable-client-side-phishing-detection",
	"--disable-search-engine-choice-screen",
	"--disable-field-trial-config",
	"--metrics-recording-only",
	// It asks who is signed in to the browser, in a port where no browser connects.
	"--gaia-url=https://localhost:1/",
	// The keys of the person's system are not for a profile that has nothing of theirs.
	if cfg!(target_os = "macos") {
		"--use-mock-keychain"
	} else {
		"--password-store=basic"
	},
];

pub(super) fn command(program: &Path, profile: &Path, way_out: SocketAddr, scale: f32) -> Command {
	let mut command = Command::new(program);
	command
		.args(FLAGS)
		.arg(ERRANDS)
		.arg(format!("--proxy-server=http://{way_out}"))
		.arg(format!("--force-device-scale-factor={scale}"));
	let mut folder = std::ffi::OsString::from("--user-data-dir=");
	folder.push(profile);
	command.arg(folder);
	// A proxy or keys of the person that are in the environment are not for it.
	let keep = [
		"HOME",
		"USER",
		"LOGNAME",
		"LANG",
		"LC_ALL",
		"TMPDIR",
		"PATH",
		"XDG_RUNTIME_DIR",
	];
	command.env_clear();
	command.envs(
		keep.iter()
			.filter_map(|name| Some((name, std::env::var_os(name)?))),
	);
	command
}

/// Leaves the folder of a browser ready to start: with its settings, and with nothing to open again.
pub(super) fn prepare(profile: &Path) -> io::Result<()> {
	let settings = profile.join("Default");
	// Brave opens the tabs of the last time by itself, over the page that it is asked for.
	match fs::remove_dir_all(settings.join("Sessions")) {
		Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
		_ => {}
	}
	fs::DirBuilder::new()
		.recursive(true)
		.mode(0o700)
		.create(&settings)?;
	let settings = settings.join("Preferences");
	if settings.exists() {
		return Ok(());
	}
	// Brave counts who uses it, and brings its advertisements.
	let quiet = json!({"brave": {
		"p3a": {"enabled": false, "notice_acknowledged": true},
		"stats": {"reporting_enabled": false},
	}});
	fs::write(profile.join("Local State"), quiet.to_string())?;
	const BLOCK: u8 = 2;
	let content = json!({
		"brave": {"new_tab_page": {"show_branded_background_image": false}},
		"credentials_enable_service": false,
		"net": {"network_prediction_options": 2},
		"safebrowsing": {"enabled": false, "enhanced": false},
		"search": {"suggest_enabled": false},
		"signin": {"allowed": false, "allowed_on_next_startup": false},
		"webrtc": {"ip_handling_policy": "disable_non_proxied_udp"},
		"autofill": {"credit_card_enabled": false, "profile_enabled": false},
		"profile": {
			"password_manager_enabled": false,
			// Nobody would see the question, and the answer would be no.
			"default_content_setting_values": {
				"bluetooth_guard": BLOCK,
				"clipboard": BLOCK,
				"file_system_write_guard": BLOCK,
				"geolocation": BLOCK,
				"hid_guard": BLOCK,
				"idle_detection": BLOCK,
				"local_fonts": BLOCK,
				"media_stream_camera": BLOCK,
				"media_stream_mic": BLOCK,
				"midi_sysex": BLOCK,
				"notifications": BLOCK,
				"serial_guard": BLOCK,
				"usb_guard": BLOCK,
				"window_placement": BLOCK,
			},
		},
	});
	fs::write(settings, content.to_string())
}
