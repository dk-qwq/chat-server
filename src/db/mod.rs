pub mod messages;
pub mod room_users;
pub mod rooms;
pub mod users;

use std::ops::Deref;

use crate::entity::{message, room, room_user, user};
use sea_orm::{ConnectionTrait, Database, DatabaseConnection, Schema};

async fn connect(url: &str) -> DatabaseConnection {
    Database::connect(url).await.unwrap()
}

/// Use one database for all foreign keys, as in the integration fixtures.
pub async fn open_app(url: &str) -> (UserDb, RoomDb, RoomUserDb, MessageDb) {
    let db = connect(url).await;
    let users = UserDb(db.clone());
    let rooms = RoomDb(db.clone());
    let members = RoomUserDb(db.clone());
    let messages = MessageDb(db);
    users.init_user_table().await;
    rooms.init_room_table().await;
    members.init_room_user_table().await;
    messages.init_message_table().await;
    messages
        .execute_unprepared(
            "CREATE TABLE IF NOT EXISTS room_invites (
        room_id INTEGER NOT NULL REFERENCES rooms(id) ON DELETE CASCADE,
        user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
        PRIMARY KEY(user_id, room_id)
    )",
        )
        .await
        .expect("initialize room invites");
    messages
        .execute_unprepared(
            "CREATE TABLE IF NOT EXISTS message_keys (
        room_id INTEGER NOT NULL REFERENCES rooms(id) ON DELETE CASCADE,
        user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
        client_id TEXT NOT NULL,
        message_id INTEGER UNIQUE REFERENCES messages(id) ON DELETE CASCADE,
        PRIMARY KEY(room_id,user_id,client_id)
    )",
        )
        .await
        .expect("initialize message keys");
    (users, rooms, members, messages)
}

#[derive(Clone)]
pub struct UserDb(pub DatabaseConnection);

impl UserDb {
    pub async fn connect(url: &str) -> Self {
        let db = Self(connect(url).await);
        db.init_user_table().await;
        db
    }

    async fn init_user_table(&self) {
        let builder = self.get_database_backend();
        let schema = Schema::new(builder);

        self.execute(
            schema
                .create_table_from_entity(user::Entity)
                .if_not_exists(),
        )
        .await
        .unwrap();
    }
}

impl Deref for UserDb {
    type Target = DatabaseConnection;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[derive(Clone)]
pub struct MessageDb(pub DatabaseConnection);

impl MessageDb {
    pub async fn connect(url: &str) -> Self {
        let db = Self(connect(url).await);
        db.init_message_table().await;
        db
    }

    async fn init_message_table(&self) {
        let builder = self.get_database_backend();
        let schema = Schema::new(builder);

        self.execute(
            schema
                .create_table_from_entity(message::Entity)
                .if_not_exists(),
        )
        .await
        .unwrap();
    }
}

impl Deref for MessageDb {
    type Target = DatabaseConnection;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[derive(Clone)]
pub struct RoomDb(pub DatabaseConnection);

impl RoomDb {
    pub async fn connect(url: &str) -> Self {
        let db = Self(connect(url).await);
        db.init_room_table().await;
        db
    }

    async fn init_room_table(&self) {
        let builder = self.get_database_backend();
        let schema = Schema::new(builder);

        self.execute(
            schema
                .create_table_from_entity(room::Entity)
                .if_not_exists(),
        )
        .await
        .unwrap();
    }
}

impl Deref for RoomDb {
    type Target = DatabaseConnection;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[derive(Clone)]
pub struct RoomUserDb(pub DatabaseConnection);

impl RoomUserDb {
    pub async fn connect(url: &str) -> Self {
        let db = Self(connect(url).await);
        db.init_room_user_table().await;
        db
    }

    async fn init_room_user_table(&self) {
        let builder = self.get_database_backend();
        let schema = Schema::new(builder);

        self.execute(
            schema
                .create_table_from_entity(room_user::Entity)
                .if_not_exists(),
        )
        .await
        .unwrap();
    }
}

impl Deref for RoomUserDb {
    type Target = DatabaseConnection;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
