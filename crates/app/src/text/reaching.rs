//! An agent that wants to get into one more host of the internet.

use astreo_engine::Reaching;
use gpui::App;

use super::texts;

texts! {
	wants_into(host: &str) = "Wants to get into {host}" / "Quiere entrar en {host}";
	its_words(words: &str) = "“{words}”" / "«{words}»";
	yes = "Yes" / "Sí";
	yes_always = "Yes, always" / "Sí, siempre";
	no = "No" / "No";
}

/// What a question asks, and under it the reason that the agent gives, as words of its own.
pub fn asks(text: &str, reaching: Option<&Reaching>, cx: &App) -> (String, Option<String>) {
	match reaching {
		Some(Reaching { host, why }) => {
			// It can't close them to go on as if it was not who speaks.
			let why = why.replace(['“', '”', '«', '»'], "\"");
			(wants_into(host, cx), Some(its_words(&why, cx)))
		}
		None => (text.to_owned(), None),
	}
}

/// The same where there is no room for more than one text.
pub fn asks_in_line(text: &str, reaching: Option<&Reaching>, cx: &App) -> String {
	match asks(text, reaching, cx) {
		(asks, Some(why)) => format!("{asks} · {why}"),
		(asks, None) => asks,
	}
}

/// An option, or the answer that was given. What is sent to the engine is always the one it wrote.
pub fn option(option: &str, reaching: Option<&Reaching>, cx: &App) -> String {
	match option {
		Reaching::YES if reaching.is_some() => yes(cx),
		Reaching::ALWAYS if reaching.is_some() => yes_always(cx),
		Reaching::NO if reaching.is_some() => no(cx),
		other => other,
	}
	.to_owned()
}
