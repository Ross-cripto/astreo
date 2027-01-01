/// The name of the computer that an address leads to. Nothing if it has none or can't be read.
pub(crate) fn of(address: &str) -> Option<String> {
	let (scheme, rest) = match address.split_once("://") {
		Some((scheme, rest)) => (Some(scheme), rest),
		None => (None, address),
	};
	if scheme == Some("file") {
		return None;
	}
	let rest = rest.split(['/', '?', '#', '\\']).next()?;
	let rest = rest.rsplit_once('@').map_or(rest, |(_, host)| host);
	let host = match rest.strip_prefix('[') {
		Some(inner) => inner.split(']').next()?,
		None => rest.split(':').next()?,
	};
	let host = host.trim_end_matches('.').to_lowercase();
	(!host.is_empty()).then_some(host)
}

/// `name:path` and `user@name:path`, as `scp` and `git` write them.
pub(crate) fn of_remote(text: &str) -> Option<String> {
	if text.contains("://") {
		return of(text);
	}
	let (host, _) = text.split_once(':')?;
	// `./a:b` is a file.
	(!host.contains('/')).then(|| of(host)).flatten()
}

pub(crate) fn is_here(host: &str) -> bool {
	let name = of(host).unwrap_or_default();
	host == "::1"
		|| name == "localhost"
		|| name.ends_with(".localhost")
		|| name == "::1"
		|| name == "0.0.0.0"
		|| name
			.parse::<std::net::Ipv4Addr>()
			.is_ok_and(|address| address.is_loopback())
}

pub(crate) fn matches(pattern: &str, host: &str) -> bool {
	let pattern = pattern.to_lowercase();
	match pattern.strip_prefix("*.") {
		Some(end) => {
			host == end
				|| host
					.strip_suffix(end)
					.is_some_and(|start| start.ends_with('.'))
		}
		None => pattern == "*" || pattern == host,
	}
}
