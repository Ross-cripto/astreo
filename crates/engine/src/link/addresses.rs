//! Where the other computers of the person can find this one.

use std::net::{IpAddr, Ipv4Addr, UdpSocket};

/// Where to listen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Listen {
	/// In the addresses that only lead here from a private network: the one at home, or one such as
	/// Tailscale or WireGuard.
	#[default]
	Private,
	/// Where the person said.
	Only(Vec<IpAddr>),
}

impl Listen {
	/// The addresses of now, the one that the computer goes out by first.
	pub(super) fn addresses(&self) -> Vec<IpAddr> {
		match self {
			Self::Only(addresses) => addresses.clone(),
			Self::Private => {
				let mut found: Vec<IpAddr> = if_addrs::get_if_addrs()
					.unwrap_or_default()
					.into_iter()
					.map(|interface| interface.ip())
					.filter(|address| is_private(*address))
					.collect();
				found.sort();
				found.dedup();
				let main = way_out();
				found.sort_by_key(|address| (Some(*address) != main, address.is_ipv6()));
				found
			}
		}
	}

	/// Whether who calls can be one of the person's computers.
	pub(super) fn takes(&self, from: IpAddr) -> bool {
		match self {
			Self::Private => is_private(from.to_canonical()),
			Self::Only(_) => true,
		}
	}
}

/// An address of a network that the rest of the world can't reach.
fn is_private(address: IpAddr) -> bool {
	match address {
		IpAddr::V4(address) => {
			let [first, second, ..] = address.octets();
			// The last are of the networks between who sells the line and its clients, and Tailscale's.
			address.is_private() || (first == 100 && (64..128).contains(&second))
		}
		IpAddr::V6(address) => address.is_unique_local(),
	}
}

/// The address this computer has for who is far. Nothing is sent to find it.
fn way_out() -> Option<IpAddr> {
	let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
	// Of those kept for examples, where nobody is.
	socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
	Some(socket.local_addr().ok()?.ip())
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn it_is_never_in_an_address_that_the_world_reaches() {
		let inside = [
			"192.168.1.4",
			"10.0.0.1",
			"172.20.1.1",
			"100.101.1.2",
			"fd7a::1",
		];
		let outside = [
			"8.8.8.8",
			"100.128.0.1",
			"172.32.0.1",
			"2a00::1",
			"0.0.0.0",
			"::",
			"127.0.0.1",
		];
		assert!(inside.iter().all(|at| is_private(at.parse().unwrap())));
		assert!(!outside.iter().any(|at| is_private(at.parse().unwrap())));
		assert!(Listen::Private.addresses().into_iter().all(is_private));
		assert!(!Listen::Private.takes("8.8.8.8".parse().unwrap()));
		assert!(Listen::Private.takes("::ffff:10.0.0.3".parse().unwrap()));
	}
}
