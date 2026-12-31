use crate::{
    entity::message,
    ws::session::{SessionHandle, SessionId},
};

pub enum RoomCommand {
    Join {
        session: SessionHandle,
        signal_ready: bool,
    },
    Leave {
        session_id: SessionId,
    },
    ClientMessage {
        message: message::Model,
        origin: SessionId,
        key: Option<String>,
    },
    Stop,
}

#[derive(Clone, serde::Serialize)]
#[serde(untagged)]
pub enum Outbound {
    Notice {
        event: &'static str,
    },
    Rejected {
        error: &'static str,
        client_message_id: String,
    },
    Message {
        #[serde(flatten)]
        message: message::Model,
        #[serde(skip_serializing_if = "Option::is_none")]
        client_message_id: Option<String>,
    },
}
