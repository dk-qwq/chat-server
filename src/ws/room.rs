use std::collections::HashMap;

use tokio::sync::mpsc;
use tracing::error;

use crate::{
    db::MessageDb,
    db::messages,
    entity::{RoomId, message},
    ws::{
        protocol::{Outbound, RoomCommand},
        session::{SessionHandle, SessionId},
    },
};

pub struct RoomActor {
    id: RoomId,
    tx: mpsc::Sender<RoomCommand>,
    rx: mpsc::Receiver<RoomCommand>,
    members: HashMap<SessionId, SessionHandle>,
    db: MessageDb,
}

impl RoomActor {
    pub fn new(id: RoomId, buffer: usize, db: MessageDb) -> Self {
        let (tx, rx) = mpsc::channel::<RoomCommand>(buffer);
        Self {
            id,
            tx,
            rx,
            members: HashMap::default(),
            db,
        }
    }

    pub fn sender(&self) -> mpsc::Sender<RoomCommand> {
        self.tx.clone()
    }

    pub async fn run(mut self) {
        while let Some(cmd) = self.rx.recv().await {
            match cmd {
                RoomCommand::Join {
                    session,
                    signal_ready,
                } => {
                    if signal_ready
                        && session
                            .tx
                            .try_send(Outbound::Notice { event: "ready" })
                            .is_err()
                    {
                        continue;
                    }
                    self.members.insert(session.session_id.clone(), session);
                }
                RoomCommand::Leave { session_id } => {
                    self.members.remove(&session_id);
                }
                RoomCommand::ClientMessage {
                    message,
                    origin,
                    key,
                } => {
                    if !self.members.contains_key(&origin) {
                        continue;
                    }
                    if let Err(err) = self.handler_message(&origin, message, key).await {
                        // Close this session only. A keyed retry can recover an ambiguous commit.
                        self.members.remove(&origin);
                        error!("insert message into db error: {err}");
                    }
                }
                RoomCommand::Stop => {
                    break;
                }
            }
        }
    }

    async fn handler_message(
        &mut self,
        origin: &SessionId,
        message: message::Model,
        key: Option<String>,
    ) -> Result<(), sea_orm::DbErr> {
        use messages::Receipt;
        let receipt = match key.as_deref() {
            Some(k) => messages::insert_once(&self.db, message, k).await?,
            None => Receipt::New(messages::insert_member_message(&self.db, message).await?),
        };
        self.deliver(origin, receipt, key);
        Ok(())
    }

    fn deliver(&mut self, origin: &SessionId, receipt: messages::Receipt, key: Option<String>) {
        use messages::Receipt;
        self.members.retain(|id, member| {
            let mine = id == origin;
            if !mine && !matches!(receipt, Receipt::New(_)) {
                return true;
            }
            let frame = match &receipt {
                Receipt::Conflict => Outbound::Rejected {
                    error: "id_conflict",
                    client_message_id: key.clone().expect("keyed conflict"),
                },
                Receipt::New(m) | Receipt::Replay(m) => Outbound::Message {
                    message: m.clone(),
                    client_message_id: if mine { key.clone() } else { None },
                },
            };
            // A full inbox must not block the room. Closing its sender causes a reconnect.
            member.tx.try_send(frame).is_ok()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_orm::ConnectionTrait;
    use tokio::time::{Duration, timeout};
    #[tokio::test]
    async fn saturated_member_does_not_block_the_next_delivery() {
        let (_, _, _, db) = crate::db::open_app("sqlite::memory:").await;
        db.execute_unprepared("INSERT INTO rooms(id,room_name,password) VALUES(1,'room','')")
            .await
            .unwrap();
        db.execute_unprepared(
            "INSERT INTO users(id,user_name,password,token) VALUES(1,'fast','','test')",
        )
        .await
        .unwrap();
        db.execute_unprepared("INSERT INTO room_users(room_id,user_id) VALUES(1,1)").await.unwrap();
        let mut actor = RoomActor::new(RoomId(1), 4, db.clone());
        let (slow, mut slow_rx) = mpsc::channel(1);
        let (fast, mut fast_rx) = mpsc::channel(1);
        let a = SessionHandle::new("slow".into(), slow);
        let b = SessionHandle::new("fast".into(), fast);
        let origin = b.session_id.clone();
        actor.members.insert(a.session_id.clone(), a);
        actor.members.insert(origin.clone(), b);
        for id in 1..=3 {
            let m = message::Model {
                id: 0,
                user_name: "fast".into(),
                content: format!("msg-{id}"),
                timestamp: chrono::Utc::now(),
                user_id: Some(1),
                room_id: Some(1),
            };
            timeout(
                Duration::from_secs(2),
                actor.handler_message(&origin, m, None),
            )
            .await
            .unwrap_or_else(|_| panic!("delivery {id} blocked by full queue"))
            .unwrap();
            assert!(
                matches!(fast_rx.try_recv(),Ok(Outbound::Message{message,..}) if message.id==id)
            );
        }
        assert_eq!(
            messages::latest_message_id(&db, RoomId(1)).await.unwrap(),
            Some(3)
        );
        assert_eq!(actor.members.len(), 1);
        assert!(matches!(slow_rx.try_recv(),Ok(Outbound::Message{message,..}) if message.id==1));
        assert!(matches!(
            slow_rx.try_recv(),
            Err(mpsc::error::TryRecvError::Disconnected)
        ));
    }
}
