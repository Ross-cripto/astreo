use crate::{Agent, OwnAgents, Writer, WriterState};

/// What to type in a Mac to add it, and the code that says to whom it belongs.
pub const MAC_LINE: &str = "curl -fsSL astreo.example/mac | sh -s ";
pub const MAC_CODE: &str = "482-916";
/// The specialists the Mac that joined has.
pub const MAC_AGENTS: usize = 5;
/// Where another device opens Astreo, and its code.
pub const ADDRESS: &str = "astreo.example/";
pub const DEVICE_CODE: &str = "735-204";

/// The same address for a camera, a row of 25 squares in each number.
pub const DEVICE_SQUARES: [u32; 25] = [
	0b1111111110101101111111111,
	0b1000001110110001011000001,
	0b1011101011110100101011101,
	0b1011101111011011001011101,
	0b1011101100001011011011101,
	0b1000001010000100011000001,
	0b1111111000010000111111111,
	0b0111110111011000011100111,
	0b1001111000000100001110111,
	0b1111111100111110010111101,
	0b1001010000111000110000001,
	0b0111110010001111100000010,
	0b0000101001100111001000101,
	0b1000010011110111011001000,
	0b0111101000100010110000010,
	0b0001000000100011111100010,
	0b0100101000110111010111001,
	0b0001110111001100011011000,
	0b1111111101011001101111111,
	0b1000001010111110010010100,
	0b1011101100010001111101110,
	0b1011101001111111000101111,
	0b1011101001011111111000000,
	0b1000001110100100000100000,
	0b1111111000011111000000100,
];

/// A computer with both agents installed, and nobody signed in to them yet.
pub fn writers() -> Vec<Writer> {
	[Agent::Claude, Agent::Codex]
		.map(|agent| Writer {
			agent,
			state: WriterState::SignedOut { tried: false },
			own_agents: OwnAgents::Unread,
		})
		.to_vec()
}
