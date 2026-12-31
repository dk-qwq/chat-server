use crate::{
    db::{RoomDb, RoomUserDb},
    entity::{RoomId, room, room_user, user},
    utils::json_resp,
    ws::hub::{Chathub, CreateRoomError},
};
use axum::{
    Extension, Json,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QueryOrder};
use serde::Deserialize;
use serde_json::json;

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct CreateRoomRequest {
    room_name: String,
    password: String,
}

fn unavailable() -> Response {
    json_resp(StatusCode::SERVICE_UNAVAILABLE, "远程连接错误")
}

pub(super) async fn handler_create_room(
    State(chathub): State<Chathub>,
    Extension(user): Extension<user::Model>,
    Query(legacy): Query<CreateRoomRequest>,
    body: Option<Json<CreateRoomRequest>>,
) -> Result<Response, Response> {
    // Keep legacy callers working while new clients use JSON.
    let form = match body {
        Some(Json(form)) if !form.room_name.is_empty() || legacy.room_name.is_empty() => form,
        _ => legacy,
    };
    if form.room_name.trim().is_empty() {
        return Err(json_resp(StatusCode::BAD_REQUEST, "房间名不能为空"));
    }
    let name = form.room_name;
    let room = room::Model {
        id: RoomId(0),
        room_name: name.clone(),
        password: form.password,
    };
    let id = chathub
        .create_room(room, user.id)
        .await
        .map_err(|err| match err {
            CreateRoomError::DuplicateRoomName => json_resp(StatusCode::CONFLICT, "房间名重复"),
            CreateRoomError::Db(_) => unavailable(),
        })?;
    Ok(Json(json!({"message":"创建房间成功","id":id.0,"name":name})).into_response())
}

pub(super) async fn handler_get_rooms(
    State(members): State<RoomUserDb>,
    State(rooms): State<RoomDb>,
    Extension(user): Extension<user::Model>,
) -> Result<Response, Response> {
    let ids: Vec<RoomId> = room_user::Entity::find()
        .filter(room_user::Column::UserId.eq(user.id))
        .all(&members.0)
        .await
        .map_err(|_| unavailable())?
        .into_iter()
        .map(|m| m.room_id)
        .collect();
    if ids.is_empty() {
        return Ok(Json(json!({"items":[]})).into_response());
    }
    let items: Vec<_> = room::Entity::find()
        .filter(room::Column::Id.is_in(ids))
        .order_by_asc(room::Column::Id)
        .all(&rooms.0)
        .await
        .map_err(|_| unavailable())?
        .into_iter()
        .map(|r| json!({"id":r.id.0,"name":r.room_name}))
        .collect();
    Ok(Json(json!({"items":items})).into_response())
}
