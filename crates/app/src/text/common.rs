//! What is written the same wherever it is.

/// «200K» for tokens.
pub fn thousands(count: u64) -> String {
	match count {
		1_000_000.. => format!("{}M", count / 1_000_000),
		1_000.. => format!("{}K", count / 1_000),
		_ => count.to_string(),
	}
}
