use serde_json::{Value, json};

use crate::model::{WebhookEvent, WebhookFormat};
use crate::notice::{Context, Notice};

const SENDER: &str = "Obsidian";
const OPEN_LABEL: &str = "Open in Obsidian";

pub fn body(format: WebhookFormat, notice: &Notice, context: &Context, message: &str) -> Value {
	let title = format!("{} · {}", notice.event.label(), context.server);
	match format {
		WebhookFormat::Discord => discord(notice, context, &title, message),
		WebhookFormat::Slack => attachments(notice.event, context, &title, &slack_markdown(message), false),
		WebhookFormat::Mattermost => attachments(notice.event, context, &title, message, true),
		WebhookFormat::Teams => teams(context, &title, message),
		WebhookFormat::Json => json!({
			"event": notice.event,
			"message": message,
			"time": notice.at.to_rfc3339(),
			"server": { "id": context.server_id, "name": context.server, "url": non_empty(&context.url) },
			"data": context,
		}),
	}
}

/// Embeds never ping, so a template or a player name cannot mention everyone.
fn discord(notice: &Notice, context: &Context, title: &str, message: &str) -> Value {
	let mut embed = json!({
		"title": title,
		"description": message,
		"color": notice.event.color(),
		"timestamp": notice.at.to_rfc3339(),
		"footer": { "text": SENDER },
	});
	if let Some(url) = non_empty(&context.url) {
		embed["url"] = json!(url);
	}
	json!({ "username": SENDER, "embeds": [embed], "allowed_mentions": { "parse": [] } })
}

fn attachments(event: WebhookEvent, context: &Context, title: &str, message: &str, with_username: bool) -> Value {
	let mut attachment = json!({
		"fallback": format!("{title}: {message}"),
		"color": format!("#{:06X}", event.color()),
		"title": title,
		"text": message,
	});
	if let Some(url) = non_empty(&context.url) {
		attachment["title_link"] = json!(url);
	}
	let mut body = json!({ "attachments": [attachment] });
	if with_username {
		body["username"] = json!(SENDER);
	}
	body
}

/// Slack's mrkdwn marks bold with single asterisks.
fn slack_markdown(message: &str) -> String {
	message.replace("**", "*")
}

fn teams(context: &Context, title: &str, message: &str) -> Value {
	let mut card = json!({
		"$schema": "http://adaptivecards.io/schemas/adaptive-card.json",
		"type": "AdaptiveCard",
		"version": "1.4",
		"body": [
			{ "type": "TextBlock", "text": title, "weight": "Bolder", "size": "Medium", "wrap": true },
			{ "type": "TextBlock", "text": message, "wrap": true },
		],
	});
	if let Some(url) = non_empty(&context.url) {
		card["actions"] = json!([{ "type": "Action.OpenUrl", "title": OPEN_LABEL, "url": url }]);
	}
	json!({
		"type": "message",
		"attachments": [{ "contentType": "application/vnd.microsoft.card.adaptive", "contentUrl": null, "content": card }],
	})
}

fn non_empty(text: &str) -> Option<&str> {
	(!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
	use super::body;
	use crate::model::{WebhookEvent, WebhookFormat};
	use crate::notice::{Context, Notice};

	fn sample(format: WebhookFormat, base: Option<&str>) -> serde_json::Value {
		let notice = Notice::sample(7, WebhookEvent::PlayerJoined);
		let context = Context::new(&notice, "Survival", base);
		body(format, &notice, &context, "**Steve** joined Survival.")
	}

	#[test]
	fn discord_sends_an_embed_that_cannot_ping() {
		let body = sample(WebhookFormat::Discord, Some("https://panel.example.com"));
		assert_eq!(body["embeds"][0]["description"], "**Steve** joined Survival.");
		assert_eq!(body["embeds"][0]["title"], "Player joined · Survival");
		assert_eq!(body["embeds"][0]["url"], "https://panel.example.com/instances/7");
		assert_eq!(body["allowed_mentions"]["parse"], serde_json::json!([]));
	}

	#[test]
	fn slack_converts_bold_and_mattermost_keeps_markdown() {
		let slack = sample(WebhookFormat::Slack, None);
		assert_eq!(slack["attachments"][0]["text"], "*Steve* joined Survival.");
		assert!(slack["attachments"][0].get("title_link").is_none());
		let mattermost = sample(WebhookFormat::Mattermost, None);
		assert_eq!(mattermost["attachments"][0]["text"], "**Steve** joined Survival.");
		assert_eq!(mattermost["attachments"][0]["color"], "#B24BFF");
	}

	#[test]
	fn teams_sends_an_adaptive_card_and_json_sends_the_values() {
		let teams = sample(WebhookFormat::Teams, Some("https://panel.example.com"));
		let card = &teams["attachments"][0]["content"];
		assert_eq!(card["type"], "AdaptiveCard");
		assert_eq!(card["actions"][0]["url"], "https://panel.example.com/instances/7");
		let json = sample(WebhookFormat::Json, None);
		assert_eq!(json["event"], "player.joined");
		assert_eq!(json["data"]["player"], "Steve");
		assert!(json["server"]["url"].is_null());
	}
}
