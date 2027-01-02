//! The few messages of MCP that a server with nothing but tools needs: JSON-RPC, one per line.

use serde_json::{Value, json};

use super::{NAME, Reply, Tool};

/// What an agent says.
#[derive(Debug, PartialEq)]
pub(super) enum Heard {
	Hello {
		id: Value,
		version: String,
	},
	List {
		id: Value,
	},
	Call {
		id: Value,
		tool: String,
		input: Value,
	},
	/// It does not wait any more for what it asked with this id.
	Cancel {
		id: Value,
	},
	Ping {
		id: Value,
	},
	/// It asks for something that this is not.
	Unknown {
		id: Value,
	},
	/// It is not for anybody to answer.
	Nothing,
}

/// The one this was written with. Nothing of what is used here has changed in any other.
const VERSION: &str = "2025-06-18";

impl Heard {
	/// `None` if it is not a message at all.
	pub fn read(line: &[u8]) -> Option<Self> {
		let mut message: Value = serde_json::from_slice(line).ok()?;
		// Anything can come here, also what is not an object.
		let take = |from: &mut Value, key| from.get_mut(key).map_or(Value::Null, Value::take);
		let id = take(&mut message, "id");
		let mut params = take(&mut message, "params");
		let word = |value: &Value| value.as_str().map(str::to_owned);
		let is_id = id.is_string() || id.is_number();
		Some(match message["method"].as_str() {
			Some("notifications/cancelled") => Self::Cancel {
				id: take(&mut params, "requestId"),
			},
			_ if !is_id => Self::Nothing,
			Some("initialize") => Self::Hello {
				id,
				version: word(&params["protocolVersion"]).unwrap_or_else(|| VERSION.into()),
			},
			Some("ping") => Self::Ping { id },
			Some("tools/list") => Self::List { id },
			Some("tools/call") => Self::Call {
				id,
				tool: word(&params["name"]).unwrap_or_default(),
				input: match take(&mut params, "arguments") {
					Value::Null => json!({}),
					input => input,
				},
			},
			Some(_) => Self::Unknown { id },
			None => Self::Nothing,
		})
	}
}

fn line(message: &Value) -> Vec<u8> {
	let mut line = message.to_string().into_bytes();
	line.push(b'\n');
	line
}

fn answer(id: &Value, result: Value) -> Vec<u8> {
	line(&json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

pub(super) fn hello(id: &Value, version: &str) -> Vec<u8> {
	answer(
		id,
		json!({
			"protocolVersion": version,
			"capabilities": { "tools": {} },
			"serverInfo": { "name": NAME, "version": env!("CARGO_PKG_VERSION") },
		}),
	)
}

pub(super) fn list(id: &Value, tools: &[Tool]) -> Vec<u8> {
	let tools: Vec<_> = tools
		.iter()
		.map(|tool| {
			json!({
				"name": tool.name,
				"description": tool.about,
				"inputSchema": tool.input,
				// Without it, Claude Code only tells the model that they exist.
				"_meta": { "anthropic/alwaysLoad": true },
			})
		})
		.collect();
	answer(id, json!({ "tools": tools }))
}

pub(super) fn reply(id: &Value, reply: &Reply) -> Vec<u8> {
	answer(
		id,
		json!({ "content": reply.content, "isError": reply.failed }),
	)
}

pub(super) fn pong(id: &Value) -> Vec<u8> {
	answer(id, json!({}))
}

pub(super) fn refusal(id: &Value) -> Vec<u8> {
	let error = json!({ "code": -32601, "message": "Method not found" });
	line(&json!({ "jsonrpc": "2.0", "id": id, "error": error }))
}
