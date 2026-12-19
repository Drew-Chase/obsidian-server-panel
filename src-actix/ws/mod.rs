mod access;
mod feed;
mod topics;

pub use access::{access_changed, access_changed_for_everyone};

use std::collections::HashSet;
use std::time::{Duration, Instant};

use actix_web::{HttpRequest, HttpResponse, get, rt, web};
use actix_ws::{Message, MessageStream, Session};
use futures_util::StreamExt;
use obsidian_auth::AuthUser;
use obsidian_common::{DemandLease, Event};
use serde::Deserialize;
use serde_json::json;

use self::access::Revalidation;
use self::feed::{Delivery, Feed, Gap};
use crate::auth::Credential;
use crate::state::AppState;

const HEARTBEAT: Duration = Duration::from_secs(20);
const CLIENT_TIMEOUT: Duration = Duration::from_secs(60);
const REVALIDATE: Duration = Duration::from_secs(60);
const MAX_TOPICS: usize = 128;
const TASKS_TOPIC: &str = "tasks";

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum ClientOp {
	Subscribe { topic: String },
	Unsubscribe { topic: String },
}

#[get("/ws")]
pub async fn socket(
	req: HttpRequest,
	payload: web::Payload,
	state: web::Data<AppState>,
	user: crate::auth::AuthUser,
) -> Result<HttpResponse, actix_web::Error> {
	let credential = crate::auth::credential(&req).ok_or(crate::error::ApiError::Unauthorized)?;
	let (response, session, stream) = actix_ws::handle(&req, payload)?;
	let feed = Feed::new(&state.bus);
	let lease = state.demand.lease();
	rt::spawn(serve(session, stream, feed, state.into_inner(), credential, user.into_inner(), lease));
	Ok(response)
}

async fn serve(
	mut session: Session,
	mut stream: MessageStream,
	mut feed: Feed,
	state: std::sync::Arc<AppState>,
	credential: Credential,
	mut user: AuthUser,
	lease: DemandLease,
) {
	let mut topics = HashSet::new();
	let mut heartbeat = tokio::time::interval(HEARTBEAT);
	let mut revalidation = tokio::time::interval_at(tokio::time::Instant::now() + REVALIDATE, REVALIDATE);
	let mut last_seen = Instant::now();
	loop {
		let delivered = tokio::select! {
			incoming = stream.next() => {
				let Some(Ok(message)) = incoming else { break };
				last_seen = Instant::now();
				match message {
					Message::Text(text) => {
						let reply = handle_op(&state, &user, &mut topics, &text).await;
						lease.set(&topics);
						match reply {
							Some(error) => session.text(error).await,
							None => Ok(()),
						}
					}
					Message::Ping(bytes) => session.pong(&bytes).await,
					Message::Close(_) => break,
					_ => Ok(()),
				}
			}
			delivery = feed.next() => match delivery {
				Delivery::Event(event) if access::concerns(&event, &user) => {
					revalidation.reset();
					revalidate(&mut session, &state, &credential, &mut user, &mut topics, &lease).await
				}
				Delivery::Event(event) if visible(&event, &user, &topics) => {
					session.text(json!({ "topic": event.topic, "data": event.data }).to_string()).await
				}
				Delivery::Event(_) => Ok(()),
				Delivery::Missed(gap) => {
					if gap == Gap::Everything {
						revalidation.reset_immediately();
					}
					session.text(gap.frame()).await
				}
				Delivery::Closed => break,
			},
			_ = revalidation.tick() => revalidate(&mut session, &state, &credential, &mut user, &mut topics, &lease).await,
			_ = heartbeat.tick() => {
				if last_seen.elapsed() > CLIENT_TIMEOUT {
					break;
				}
				session.ping(b"").await
			}
		};
		if delivered.is_err() {
			break;
		}
	}
	let _ = session.close(None).await;
}

async fn revalidate(
	session: &mut Session,
	state: &AppState,
	credential: &Credential,
	user: &mut AuthUser,
	topics: &mut HashSet<String>,
	lease: &DemandLease,
) -> Result<(), actix_ws::Closed> {
	let outcome = access::revalidate(state, credential, user, topics).await;
	lease.set(topics);
	match outcome {
		Revalidation::Close => Err(actix_ws::Closed),
		Revalidation::Keep { revoked } => {
			for reason in revoked {
				session.text(error_frame(&reason)).await?;
			}
			Ok(())
		}
	}
}

fn visible(event: &Event, user: &AuthUser, topics: &HashSet<String>) -> bool {
	let addressed = event.user.is_none_or(|target| target == user.id || (user.is_admin && event.topic == TASKS_TOPIC));
	addressed && topics.contains(&event.topic)
}

async fn handle_op(state: &AppState, user: &AuthUser, topics: &mut HashSet<String>, text: &str) -> Option<String> {
	let op = match serde_json::from_str::<ClientOp>(text) {
		Ok(op) => op,
		Err(error) => return Some(error_frame(&error.to_string())),
	};
	match op {
		ClientOp::Subscribe { topic } if topics.len() >= MAX_TOPICS && !topics.contains(&topic) => {
			Some(error_frame("too many subscriptions"))
		}
		ClientOp::Subscribe { topic } => match topics::authorize(state, user, &topic).await {
			Ok(()) => {
				topics.insert(topic);
				None
			}
			Err(error) => Some(error_frame(&error.to_string())),
		},
		ClientOp::Unsubscribe { topic } => {
			topics.remove(&topic);
			None
		}
	}
}

fn error_frame(message: &str) -> String {
	json!({ "error": message }).to_string()
}
