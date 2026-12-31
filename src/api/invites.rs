use crate::{
    db::RoomUserDb,
    entity::{RoomId, user},
};
use axum::{
    Extension, Json,
    extract::{Path, State},
    http::StatusCode,
};
use sea_orm::{ConnectionTrait, DbBackend, DbErr, Statement, TransactionTrait};
use serde::Deserialize;
use serde_json::{Value, json};

fn unavailable(_: DbErr) -> StatusCode {
    StatusCode::SERVICE_UNAVAILABLE
}

#[derive(Deserialize)]
pub(super) struct Invite {
    user_name: String,
}

// Only members reach this route. A nonexistent or already joined recipient
// yields the same response. The recipient still has to opt in.
pub(super) async fn invite(
    State(db): State<RoomUserDb>,
    Extension(room): Extension<RoomId>,
    Json(form): Json<Invite>,
) -> Result<StatusCode, StatusCode> {
    if form.user_name.trim().is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    db.execute_raw(Statement::from_sql_and_values(
        DbBackend::Sqlite,
        "INSERT INTO room_invites(room_id,user_id)
         SELECT ?, u.id FROM users u WHERE u.user_name=?
         AND NOT EXISTS (SELECT 1 FROM room_users WHERE room_id=? AND user_id=u.id)
         ON CONFLICT(user_id,room_id) DO NOTHING",
        [room.0.into(), form.user_name.into(), room.0.into()],
    ))
    .await
    .map_err(unavailable)?;
    Ok(StatusCode::ACCEPTED)
}

pub(super) async fn list(
    State(db): State<RoomUserDb>,
    Extension(user): Extension<user::Model>,
) -> Result<Json<Value>, StatusCode> {
    let rows = db
        .query_all_raw(Statement::from_sql_and_values(
            DbBackend::Sqlite,
            "SELECT r.id,r.room_name FROM room_invites i JOIN rooms r ON r.id=i.room_id
         WHERE i.user_id=? ORDER BY r.id",
            [user.id.into()],
        ))
        .await
        .map_err(unavailable)?;
    let mut items = vec![];
    for row in rows {
        let id: i64 = row.try_get("", "id").map_err(unavailable)?;
        let name: String = row.try_get("", "room_name").map_err(unavailable)?;
        items.push(json!({"id":id,"name":name}));
    }
    Ok(Json(json!({"items":items})))
}

pub(super) async fn accept(
    State(db): State<RoomUserDb>,
    Extension(user): Extension<user::Model>,
    Path(room): Path<u32>,
) -> Result<StatusCode, StatusCode> {
    let tx = db.begin().await.map_err(unavailable)?;
    let params = || [room.into(), user.id.into()];
    tx.execute_raw(Statement::from_sql_and_values(
        DbBackend::Sqlite,
        "INSERT INTO room_users(room_id,user_id)
         SELECT room_id,user_id FROM room_invites WHERE room_id=? AND user_id=?
         ON CONFLICT(room_id,user_id) DO NOTHING",
        params(),
    ))
    .await
    .map_err(unavailable)?;
    let joined = tx
        .query_one_raw(Statement::from_sql_and_values(
            DbBackend::Sqlite,
            "SELECT 1 FROM room_users WHERE room_id=? AND user_id=?",
            params(),
        ))
        .await
        .map_err(unavailable)?;
    if joined.is_none() {
        return Err(StatusCode::NOT_FOUND);
    }
    tx.execute_raw(Statement::from_sql_and_values(
        DbBackend::Sqlite,
        "DELETE FROM room_invites WHERE room_id=? AND user_id=?",
        params(),
    ))
    .await
    .map_err(unavailable)?;
    tx.commit().await.map_err(unavailable)?;
    Ok(StatusCode::NO_CONTENT)
}
