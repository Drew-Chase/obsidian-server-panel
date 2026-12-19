use std::collections::BTreeMap;

use chrono::Utc;
use obsidian_common::{CommonError, InstanceId, Result};
use obsidian_runner::RunState;
use serde_json::{Value, json};

use crate::bans::{Prepared, Target, prepare};
use crate::entries::{self, BANNED_PLAYERS, OPS, USERCACHE, WHITELIST, remove_player, upsert_player};
use crate::identity::{offline_uuid, online_uuids, resolve, validate_name};
use crate::manager::InstanceManager;
use crate::model::{BanOptions, Player, PlayerAction, PlayerLookup};

fn merge<'a>(players: &'a mut BTreeMap<String, Player>, entry: &Value) -> Option<&'a mut Player> {
	let name = entries::text(entry, "name")?;
	let uuid = entries::text(entry, "uuid").map(str::to_owned);
	Some(players.entry(name.to_ascii_lowercase()).or_insert_with(|| blank(name.to_owned(), uuid)))
}

fn blank(name: String, uuid: Option<String>) -> Player {
	Player { name, uuid, online: false, op: false, whitelisted: false, banned: false, ban: None }
}

fn command_for(action: PlayerAction, name: &str, reason: Option<&str>) -> String {
	match action {
		PlayerAction::Op => format!("op {name}"),
		PlayerAction::Deop => format!("deop {name}"),
		PlayerAction::Whitelist => format!("whitelist add {name}"),
		PlayerAction::Unwhitelist => format!("whitelist remove {name}"),
		PlayerAction::Kick => format!("kick {name}"),
		PlayerAction::Ban => match reason {
			Some(reason) => format!("ban {name} {reason}"),
			None => format!("ban {name}"),
		},
		PlayerAction::Pardon => format!("pardon {name}"),
	}
}

impl InstanceManager {
	pub async fn players(&self, id: InstanceId) -> Result<Vec<Player>> {
		let instance = self.get(id).await?;
		let online = self.online_players(id).await?;
		if instance.loader.is_bedrock() {
			return self.bedrock_players(&instance, online).await;
		}
		let dir = &instance.directory;
		let mut players = BTreeMap::new();
		for entry in entries::read_entries(dir, OPS).await? {
			if let Some(player) = merge(&mut players, &entry) {
				player.op = true;
			}
		}
		for entry in entries::read_entries(dir, WHITELIST).await? {
			if let Some(player) = merge(&mut players, &entry) {
				player.whitelisted = true;
			}
		}
		let temporary = self.temporary_expiries(id, Target::Player).await?;
		let now = Utc::now().timestamp();
		for entry in entries::read_entries(dir, BANNED_PLAYERS).await? {
			if entries::is_expired(&entry, now) {
				continue;
			}
			if let Some(player) = merge(&mut players, &entry) {
				let mut details = entries::details(&entry);
				details.expires = details.expires.or_else(|| temporary.get(&player.name.to_ascii_lowercase()).copied());
				player.banned = true;
				player.ban = Some(details);
			}
		}
		for name in online {
			players.entry(name.to_ascii_lowercase()).or_insert_with(|| blank(name, None)).online = true;
		}
		if players.values().any(|player| player.uuid.is_none()) {
			for entry in entries::read_entries(dir, USERCACHE).await? {
				let Some(name) = entries::text(&entry, "name") else { continue };
				if let Some(player) = players.get_mut(&name.to_ascii_lowercase()).filter(|player| player.uuid.is_none()) {
					player.uuid = entries::text(&entry, "uuid").map(str::to_owned);
				}
			}
			if !online_uuids(dir).await? {
				for player in players.values_mut().filter(|player| player.uuid.is_none()) {
					player.uuid = Some(offline_uuid(&player.name));
				}
			}
		}
		Ok(players.into_values().collect())
	}

	pub async fn lookup_player(&self, id: InstanceId, name: &str) -> Result<PlayerLookup> {
		let instance = self.get(id).await?;
		if instance.loader.is_bedrock() {
			return Err(CommonError::Invalid("Bedrock players have no Java profile to look up".into()));
		}
		resolve(&instance.directory, &self.mojang, name.trim()).await
	}

	pub async fn player_action(&self, id: InstanceId, name: &str, action: PlayerAction, options: BanOptions) -> Result<()> {
		let instance = self.get(id).await?;
		if instance.loader.is_bedrock() {
			return self.bedrock_player_action(&instance, name, action).await;
		}
		validate_name(name)?;
		let is_ban = matches!(action, PlayerAction::Ban);
		if !is_ban && (options.reason.is_some() || options.duration.is_some()) {
			return Err(CommonError::Invalid("a reason and a duration apply to bans only".into()));
		}
		let Prepared { reason, expires } = prepare(options)?;
		if self.is_active_instance(id) {
			self.send_command(id, &command_for(action, name, reason.as_deref())).await?;
		} else {
			self.edit_lists(id, name, action, reason.as_deref(), expires).await?;
		}
		match action {
			PlayerAction::Ban => self.track_ban(id, Target::Player, name, expires).await,
			PlayerAction::Pardon => self.track_ban(id, Target::Player, name, None).await,
			_ => Ok(()),
		}
	}

	async fn edit_lists(&self, id: InstanceId, name: &str, action: PlayerAction, reason: Option<&str>, expires: Option<i64>) -> Result<()> {
		let dir = self.get(id).await?.directory;
		match action {
			PlayerAction::Kick => Err(CommonError::Conflict(format!("{name} is not online"))),
			PlayerAction::Op => {
				let player = resolve(&dir, &self.mojang, name).await?;
				upsert_player(&dir, OPS, &player.uuid, &player.name, json!({ "level": 4, "bypassesPlayerLimit": false })).await
			}
			PlayerAction::Deop => remove_player(&dir, OPS, name).await,
			PlayerAction::Whitelist => {
				let player = resolve(&dir, &self.mojang, name).await?;
				upsert_player(&dir, WHITELIST, &player.uuid, &player.name, json!({})).await
			}
			PlayerAction::Unwhitelist => remove_player(&dir, WHITELIST, name).await,
			PlayerAction::Ban => {
				let player = resolve(&dir, &self.mojang, name).await?;
				let fields = Value::Object(entries::ban_fields(reason, expires));
				upsert_player(&dir, BANNED_PLAYERS, &player.uuid, &player.name, fields).await
			}
			PlayerAction::Pardon => remove_player(&dir, BANNED_PLAYERS, name).await,
		}
	}

	async fn online_players(&self, id: InstanceId) -> Result<Vec<String>> {
		if self.current_status(id).state != RunState::Running {
			return Ok(Vec::new());
		}
		let live = self.live();
		let Some(live) = live.get(&id) else { return Ok(Vec::new()) };
		let sampled = live.stats.player_names.iter().flatten();
		Ok(sampled.chain(live.roster.names()).cloned().collect())
	}
}
