//! What a player who tries to join a sleeping server is told. The Java client gives up on a login after about 30
//! seconds, far less than most servers need to start, so the login is always refused with a reason.

use serde_json::{Value, json};

use crate::sleep::gate::Refusal;

const SAFETY_SECS: u64 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wake {
	Starting { eta_secs: Option<u64> },
	Busy,
	Failed,
	Refused(Refusal),
	InvalidName,
}

impl Wake {
	pub fn reason_json(self) -> String {
		self.reason().to_string()
	}

	fn reason(self) -> Value {
		match self {
			Self::Starting { eta_secs } => json!({
				"text": "",
				"extra": [
					{ "text": "The server is waking up.", "color": "gold" },
					format!("\n\nTry joining again {}.", retry_hint(eta_secs)),
				],
			}),
			Self::Busy => json!({ "text": "The server can't start right now.\n\nTry again later." }),
			Self::Failed => json!({ "text": "The server could not start.\n\nAsk its owner to check the panel." }),
			Self::Refused(Refusal::NotWhitelisted) => json!({ "text": "You are not whitelisted on this server!" }),
			Self::Refused(Refusal::Banned) => json!({ "text": "You are banned from this server." }),
			Self::InvalidName => json!({ "text": "That player name is not valid." }),
		}
	}
}

fn retry_hint(eta_secs: Option<u64>) -> String {
	let Some(secs) = eta_secs else {
		return "in a minute".to_owned();
	};
	let secs = (secs + SAFETY_SECS).div_ceil(10) * 10;
	if secs < 90 {
		format!("in about {secs} seconds")
	} else {
		format!("in about {} minutes", secs.div_ceil(60))
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_retry_hint_follows_the_last_startup() {
		assert_eq!(retry_hint(None), "in a minute");
		assert_eq!(retry_hint(Some(12)), "in about 20 seconds");
		assert_eq!(retry_hint(Some(40)), "in about 50 seconds");
		assert_eq!(retry_hint(Some(100)), "in about 2 minutes");
		assert_eq!(retry_hint(Some(300)), "in about 6 minutes");
	}

	#[test]
	fn every_reason_is_a_text_component() {
		let starting: Value = serde_json::from_str(&Wake::Starting { eta_secs: Some(30) }.reason_json()).unwrap();
		assert_eq!(starting["extra"][1], "\n\nTry joining again in about 40 seconds.");
		for wake in [Wake::Busy, Wake::Failed, Wake::Refused(Refusal::Banned), Wake::InvalidName] {
			let reason: Value = serde_json::from_str(&wake.reason_json()).unwrap();
			assert!(reason["text"].as_str().is_some_and(|text| !text.is_empty()), "{wake:?}");
		}
	}
}
