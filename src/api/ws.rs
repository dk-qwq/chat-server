use axum::{
    Extension,
    extract::{Query, State, WebSocketUpgrade, ws::WebSocket},
    http::StatusCode,
    response::{IntoResponse, Response},
};

use futures::{SinkExt, StreamExt};
use tokio::sync::mpsc;

use axum::extract::ws::Message as WsMessage;
use tracing::{error, warn};

use crate::{
    entity::{RoomId, message, user},
    ws::{
        hub::Chathub,
        protocol::{Outbound, RoomCommand},
        session::SessionHandle,
    },
};

#[derive(serde::Deserialize)]
struct ChatInput {
    content: String,
    client_message_id: Option<String>,
}

#[derive(serde::Deserialize)]
pub(super) struct Options {
    sync: Option<u8>,
}

pub(super) async fn handler_ws(
    ws: WebSocketUpgrade,
    Query(opts): Query<Options>,
    State(members): State<crate::db::RoomUserDb>,
    State(chathub): State<Chathub>,
    Extension(current_user): Extension<user::Model>,
    Extension(room_id): Extension<RoomId>,
) -> Response {
    if let Some(sender) = chathub.get_room_sender(room_id.clone()).await {
        ws.on_upgrade(move |socket| {
            handler_socket(socket, sender, current_user, room_id, opts.sync == Some(1), members)
        })
    } else {
        (StatusCode::INTERNAL_SERVER_ERROR).into_response()
    }
}

async fn handler_socket(
    socket: WebSocket,
    room_tx: mpsc::Sender<RoomCommand>,
    current_user: user::Model,
    room_id: RoomId,
    signal_ready: bool,
    members: crate::db::RoomUserDb,
) {
    let username = current_user.user_name.clone();

    const USER_MESSAGE_BUFFER_SIZE: usize = 20;
    let (tx, mut rx) = mpsc::channel::<Outbound>(USER_MESSAGE_BUFFER_SIZE);
    let session_handle = SessionHandle::new(username.clone(), tx);
    let session_id = session_handle.session_id.clone();

    if let Err(err) = room_tx
        .send(RoomCommand::Join {
            session: session_handle,
            signal_ready,
        })
        .await
    {
        error!("send join message error: {err}");
        return;
    }

    let (mut sender, mut receiver) = socket.split();

    let recipient = current_user.id;
    let room = room_id.clone();
    let mut send_task = tokio::spawn(async move {
        while let Some(message) = rx.recv().await {
            // Check queued frames at the last local delivery boundary. Fail closed.
            if !matches!(
                crate::db::room_users::is_user_in_room(members.clone(), room.clone(), recipient).await,
                Ok(true)
            ) {
                break;
            }
            let json_str = match serde_json::to_string(&message) {
                Ok(json) => json,
                Err(err) => {
                    warn!("serialize message failed, error: {err}");
                    continue;
                }
            };

            if !matches!(
                tokio::time::timeout(
                    std::time::Duration::from_secs(5),
                    sender.send(WsMessage::Text(json_str.into()))
                )
                .await,
                Ok(Ok(()))
            ) {
                break;
            }
        }
    });

    let user_name = current_user.user_name;
    let recv_room_tx = room_tx.clone();
    let origin = session_id.clone();
    let mut recv_task = tokio::spawn(async move {
        while let Some(Ok(frame)) = receiver.next().await {
            let raw_message = match frame {
                WsMessage::Text(text) => text,
                WsMessage::Close(_) => break,
                _ => continue,
            };
            let Ok(input) = serde_json::from_str::<ChatInput>(raw_message.as_str()) else {
                continue;
            };
            if input.content.trim().is_empty() {
                continue;
            }
            if input
                .client_message_id
                .as_ref()
                .is_some_and(|id| id.trim().is_empty() || id.len() > 96)
            {
                break;
            }
            let message = message::Model {
                id: 0,
                user_name: user_name.clone(),
                content: input.content,
                timestamp: chrono::Utc::now(),
                user_id: Some(current_user.id),
                room_id: Some(room_id.0),
            };

            if let Err(err) = recv_room_tx
                .send(RoomCommand::ClientMessage {
                    message,
                    origin: origin.clone(),
                    key: input.client_message_id,
                })
                .await
            {
                error!("send message error: {err}");
            }
        }
    });

    tokio::select! {
        _ = (& mut send_task) => {
            recv_task.abort();
        },
        _ = (& mut recv_task) => {
            send_task.abort();
        }
    }

    if let Err(err) = room_tx.send(RoomCommand::Leave { session_id }).await {
        error!("send leave message error: {err}");
    }
}
