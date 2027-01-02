//! Which hosts a task may reach, and which addresses no task ever may.

use std::{
	fmt,
	net::{IpAddr, Ipv4Addr, Ipv6Addr, UdpSocket},
	str::FromStr,
};

/// A host that a task may reach: `registry.npmjs.org`, or `*.example.com` for everything under it.
///
/// It opens the ports of the web, 80 and 443. Another one has to be written: `db.example.com:5432`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct HostRule {
	/// Without the `*.`, in lower case and without a final dot.
	name: String,
	below: bool,
	port: Option<u16>,
}

/// What fits whole where the person is asked, which cuts what is longer.
const LONGEST_ASKED: usize = 64;

/// The text isn't the name of a host. Addresses aren't either: a name can be read by a person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotAHost;

impl HostRule {
	/// All the web there is outside this computer and its network. Nobody can write this one: it is
	/// only for a browser, whose pages bring things from hosts that no person knows.
	pub(crate) fn anywhere() -> Self {
		Self {
			name: String::new(),
			below: true,
			port: None,
		}
	}

	/// What an agent asks the person for, by its name or with the address of a page. It is only one host
	/// of out there, in the ports of the web, and it reads the same as what it opens. Else, what to tell
	/// the agent.
	pub(crate) fn asked(text: &str) -> Result<Self, &'static str> {
		let text = text.trim();
		let address = match text.split_once("://") {
			Some((scheme, rest)) => {
				if !["http", "https"].contains(&&*scheme.to_ascii_lowercase()) {
					return Err("Only hosts of the web, with http or https, can be asked for.");
				}
				rest
			}
			None => text,
		};
		let host = address.split(['/', '?', '#']).next().unwrap_or_default();
		if !host.is_ascii() {
			return Err(
				"Write the host with the letters of ASCII, in its `xn--` form if it has others.",
			);
		}
		let host = match host.rsplit_once(':') {
			Some((host, "80" | "443")) => host,
			Some(_) => {
				return Err("Only a name can be asked for, with no other port than 80 or 443.");
			}
			None => host,
		};
		let Some(name) = host_name(host) else {
			return Err(
				"Only the exact name of one host can be asked for, such as docs.example.com.",
			);
		};
		if is_local(&name) {
			return Err("This computer and its network can't be asked for.");
		}
		if name.len() > LONGEST_ASKED {
			return Err("The name of that host is too long for the person to check it.");
		}
		Ok(Self {
			name,
			below: false,
			port: None,
		})
	}

	/// The host, when it is one.
	pub(crate) fn name(&self) -> &str {
		&self.name
	}

	pub(super) fn allows(&self, host: &str, port: u16) -> bool {
		let port_fits = match self.port {
			Some(own) => own == port,
			None => port == 80 || port == 443,
		};
		let name_fits = if self.name.is_empty() {
			// One without a dot is a name of this network.
			host.contains('.')
		} else if self.below {
			host.strip_suffix(&self.name)
				.is_some_and(|rest| rest.len() > 1 && rest.ends_with('.'))
		} else {
			host == self.name
		};
		port_fits && name_fits
	}

	/// The person wrote this very port, so what is spoken in it is not our business.
	pub(super) fn names_port(&self) -> bool {
		self.port.is_some()
	}
}

impl FromStr for HostRule {
	type Err = NotAHost;

	fn from_str(text: &str) -> Result<Self, NotAHost> {
		let text = text.trim();
		let (below, rest) = match text.strip_prefix("*.") {
			Some(rest) => (true, rest),
			None => (false, text),
		};
		let (name, port) = match rest.rsplit_once(':') {
			Some((name, port)) => (name, Some(port_number(port).ok_or(NotAHost)?)),
			None => (rest, None),
		};
		let name = host_name(name).ok_or(NotAHost)?;
		// `*.com` or a name of this network would open far more than what it seems.
		if !name.contains('.') {
			return Err(NotAHost);
		}
		Ok(Self { name, below, port })
	}
}

impl fmt::Display for HostRule {
	fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
		let star = if self.below { "*." } else { "" };
		write!(out, "{star}{}", self.name)?;
		match self.port {
			Some(port) => write!(out, ":{port}"),
			None => Ok(()),
		}
	}
}

/// What a request asks to reach.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Target {
	Name(String, u16),
	/// This computer, by any of its names.
	Loopback(String, u16),
	Address(String, u16),
}

impl Target {
	/// Reads `host:port` or `host`, as it comes in a request.
	pub(super) fn read(authority: &str, default_port: Option<u16>) -> Option<Self> {
		if let Some(rest) = authority.strip_prefix('[') {
			let (address, after) = rest.split_once(']')?;
			let port = match after.strip_prefix(':') {
				Some(port) => port_number(port)?,
				None if after.is_empty() => default_port?,
				None => return None,
			};
			let address: Ipv6Addr = address.parse().ok()?;
			let text = format!("[{address}]");
			return Some(if address.is_loopback() {
				Self::Loopback(text, port)
			} else {
				Self::Address(text, port)
			});
		}
		let (host, port) = match authority.rsplit_once(':') {
			Some((host, port)) => (host, port_number(port)?),
			None => (authority, default_port?),
		};
		if let Ok(address) = host.parse::<Ipv4Addr>() {
			return Some(if address.is_loopback() {
				Self::Loopback(address.to_string(), port)
			} else {
				Self::Address(address.to_string(), port)
			});
		}
		if is_number(
			host.trim_end_matches('.')
				.rsplit('.')
				.next()
				.unwrap_or_default(),
		) {
			return Some(Self::Address(shown(host), port));
		}
		let name = host_name(host)?;
		Some(if name == "localhost" || name.ends_with(".localhost") {
			Self::Loopback(name, port)
		} else {
			Self::Name(name, port)
		})
	}
}

/// What a program that resolves names takes for the last piece of an address: `127.1`, `0x7f000001`.
fn is_number(label: &str) -> bool {
	let hexadecimal = label
		.strip_prefix("0x")
		.or_else(|| label.strip_prefix("0X"));
	match hexadecimal {
		Some(digits) => digits.bytes().all(|byte| byte.is_ascii_hexdigit()),
		None => !label.is_empty() && label.bytes().all(|byte| byte.is_ascii_digit()),
	}
}

/// What the task wrote ends in the window, so only what can be in a name is left of it.
fn shown(host: &str) -> String {
	host.chars()
		.filter(|c| c.is_ascii_alphanumeric() || *c == '.')
		.take(253)
		.collect()
}

fn port_number(text: &str) -> Option<u16> {
	if !text.bytes().all(|byte| byte.is_ascii_digit()) {
		return None;
	}
	text.parse().ok().filter(|port| *port != 0)
}

/// The name as it is compared: in lower case and without the final dot. Names with other letters are
/// taken only in their `xn--` form, which is the one that programs ask for.
pub(crate) fn host_name(text: &str) -> Option<String> {
	let name = text.strip_suffix('.').unwrap_or(text);
	let labels_fit = name.split('.').all(|label| {
		(1..=63).contains(&label.len())
			&& label
				.bytes()
				.all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
	});
	if name.len() > 253 || !labels_fit || is_number(name.rsplit('.').next()?) {
		return None;
	}
	Some(name.to_ascii_lowercase())
}

/// A name that this network gives, and not the internet.
pub(crate) fn is_local(name: &str) -> bool {
	let end = name.rsplit_once('.').map(|(_, end)| end);
	end.is_none_or(|end| ["internal", "lan", "local", "localhost"].contains(&end))
}

/// Whether the address is out there, in the internet, and not in this computer or its network.
pub(super) fn is_outside(address: IpAddr) -> bool {
	let out = match address {
		IpAddr::V4(address) => is_outside_v4(address),
		IpAddr::V6(address) => is_outside_v6(address),
	};
	// With IPv6 this computer can have an address of the internet, and what listens in it is the person's.
	out && UdpSocket::bind((address, 0)).is_err()
}

fn is_outside_v4(address: Ipv4Addr) -> bool {
	let [a, b, c, _] = address.octets();
	let inside = a == 0
		|| a >= 224
		|| address.is_loopback()
		|| address.is_private()
		|| address.is_link_local()
		|| (a == 100 && (64..128).contains(&b))
		|| (a == 192 && b == 0 && (c == 0 || c == 2))
		|| (a == 192 && b == 88 && c == 99)
		|| (a == 198 && (18..20).contains(&b))
		|| (a == 198 && b == 51 && c == 100)
		|| (a == 203 && b == 0 && c == 113);
	!inside
}

fn is_outside_v6(address: Ipv6Addr) -> bool {
	let [a, b, .., high, low] = address.segments();
	// In a network with IPv6 only, this is how an IPv4 address arrives.
	if address.segments()[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
		return is_outside_v4(Ipv4Addr::from_bits(u32::from(high) << 16 | u32::from(low)));
	}
	// Only 2000::/3 is given out to the internet. Inside it, the ranges that carry an IPv4 address in
	// them (6to4, Teredo) would lead to what the IPv4 rules refuse.
	let given_out = (0x2000..0x4000).contains(&a);
	let special =
		a == 0x2002 || (a == 0x2001 && b < 0x0200) || (a == 0x2001 && b == 0x0db8) || a == 0x3fff;
	given_out && !special
}

#[cfg(test)]
mod tests {
	use super::*;

	fn rule(text: &str) -> HostRule {
		text.parse().unwrap()
	}

	#[test]
	fn a_rule_opens_its_host_and_nothing_near_it() {
		let exact = rule("Registry.NPMjs.org.");
		assert!(exact.allows("registry.npmjs.org", 443));
		assert!(exact.allows("registry.npmjs.org", 80));
		for (host, port) in [
			("registry.npmjs.org", 22),
			("npmjs.org", 443),
			("evil.registry.npmjs.org", 443),
			("registry.npmjs.org.evil.com", 443),
			("evilregistry.npmjs.org", 443),
		] {
			assert!(!exact.allows(host, port), "{host}:{port}");
		}

		let below = rule("*.example.com");
		assert!(below.allows("a.example.com", 443) && below.allows("a.b.example.com", 443));
		for host in [
			"example.com",
			".example.com",
			"evilexample.com",
			"a.example.com.evil.com",
		] {
			assert!(!below.allows(host, 443), "{host}");
		}

		let port = rule("db.example.com:5432");
		assert!(port.allows("db.example.com", 5432) && !port.allows("db.example.com", 443));
	}

	#[test]
	fn a_rule_is_written_as_it_was_read() {
		for text in ["registry.npmjs.org", "*.example.com", "db.example.com:5432"] {
			assert_eq!(rule(text).to_string(), text);
		}
	}

	#[test]
	fn what_is_not_a_host_is_no_rule() {
		for text in [
			"",
			"*",
			"*.",
			"*.com",
			"com",
			"localhost",
			"127.0.0.1",
			"[::1]",
			"10.1",
			"a..b",
			"a b.com",
			"a.com:0",
			"a.com:99999",
			"a.com:+1",
			"https://a.com",
			"a.com/x",
			"*.*.com",
			"ñandu.com",
			"a.com\n.b",
		] {
			assert_eq!(text.parse::<HostRule>(), Err(NotAHost), "{text:?}");
		}
	}

	#[test]
	fn what_an_agent_asks_for_is_one_host_that_reads_as_it_is() {
		for (text, name) in [
			("docs.example.com", "docs.example.com"),
			(" Docs.Example.com. ", "docs.example.com"),
			(
				"https://docs.example.com/a?b=https://c.com#d",
				"docs.example.com",
			),
			("HTTP://docs.example.com:80", "docs.example.com"),
			("docs.example.com:443/a", "docs.example.com"),
			("xn--80ak6aa92e.com", "xn--80ak6aa92e.com"),
		] {
			assert_eq!(HostRule::asked(text), Ok(rule(name)), "{text:?}");
		}
		let long = format!("{}.example.com", "a".repeat(60));
		for text in [
			"",
			"*",
			"*.example.com",
			"com",
			"localhost",
			"http://localhost:3000",
			"printer.local",
			"metadata.google.internal",
			"127.0.0.1",
			"8.8.8.8",
			"0x08080808",
			"[::1]",
			"[2001:4860::8]:443",
			"example.com:22",
			"example.com:0443",
			"ssh://example.com",
			"https:///example.com",
			"https:example.com",
			"https://example.com@evil.com/",
			"https://example.com\\@evil.com/",
			"https://example.com%2eevil.com/",
			"example.com evil.com",
			"example\n.com",
			"ex\u{200b}ample.com",
			"\u{0430}pple.com",
			"example\u{3002}com",
			&long,
		] {
			assert!(HostRule::asked(text).is_err(), "{text:?}");
		}
	}

	#[test]
	fn every_way_to_write_an_address_is_seen() {
		let read = |text| Target::read(text, None);
		for text in [
			"8.8.8.8:443",
			"134744072:443",
			"0x08080808:443",
			"8.8.2056:443",
			"[2001:4860::8]:443",
			"1.0x1:443",
		] {
			assert!(
				matches!(read(text), Some(Target::Address(_, 443))),
				"{text}"
			);
		}
		for text in [
			"127.0.0.1:80",
			"127.9.9.9:80",
			"[::1]:80",
			"localhost:80",
			"LOCALHOST.:80",
			"a.localhost:80",
		] {
			assert!(
				matches!(read(text), Some(Target::Loopback(_, 80))),
				"{text}"
			);
		}
		assert_eq!(
			read("Example.COM.:443"),
			Some(Target::Name("example.com".into(), 443))
		);
		for text in [
			"example.com",
			"a@b.com:443",
			"[::1",
			"[::1]x:80",
			"a.com:",
			"a.com:0",
			":443",
			"a%00.com:443",
		] {
			assert_eq!(read(text), None, "{text}");
		}
	}

	#[test]
	fn addresses_of_this_computer_and_its_network_are_not_outside() {
		for text in [
			"0.0.0.0",
			"10.0.0.1",
			"100.64.0.1",
			"127.0.0.1",
			"169.254.169.254",
			"172.16.0.1",
			"192.168.1.1",
			"192.0.0.1",
			"198.18.0.1",
			"224.0.0.1",
			"255.255.255.255",
			"::",
			"::1",
			"::ffff:127.0.0.1",
			"::ffff:8.8.8.8",
			"::7f00:1",
			"64:ff9b::7f00:1",
			"fe80::1",
			"fc00::1",
			"fd12::1",
			"fec0::1",
			"ff02::1",
			"2002:7f00:1::",
			"2001::1",
			"2001:db8::1",
		] {
			assert!(!is_outside(text.parse().unwrap()), "{text}");
		}
		for text in [
			"8.8.8.8",
			"104.16.0.1",
			"172.32.0.1",
			"2606:4700::1",
			"2a00:1450::1",
			"64:ff9b::808:808",
		] {
			assert!(is_outside(text.parse().unwrap()), "{text}");
		}
	}
}
