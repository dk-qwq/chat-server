use axum::{Router, routing::get};
use tower_http::trace::TraceLayer;

use crate::{api::init_api_router, state::AppState, ws::hub::Chathub};

mod api;
mod config;
mod db;
mod entity;
mod middleware;
mod state;
mod utils;
mod ws;

#[tokio::main]
async fn main() -> std::process::ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    let legacy = [
        "users.sqlite",
        "messages.sqlite",
        "rooms.sqlite",
        "room_user.sqlite",
    ];
    if legacy
        .iter()
        .any(|file| std::path::Path::new(file).exists())
    {
        eprintln!("Legacy SQLite files detected. Migrate in a separate directory before starting.");
        return std::process::ExitCode::FAILURE;
    }
    let (user_db, room_db, room_users_db, message_db) =
        db::open_app("sqlite://chat.sqlite?mode=rwc").await;

    let chathub = Chathub::new(room_db.clone(), message_db.clone()).await;

    let app_state = AppState {
        user_db,
        room_db,
        room_users_db,
        message_db,
        chathub,
    };

    let api_router = init_api_router(app_state);

    let app = Router::new()
        .route("/health", get(|| async { "OK" }))
        .nest("/api", api_router)
        .layer(TraceLayer::new_for_http());

    let listener = tokio::net::TcpListener::bind(
        std::env::var("CHAT_BIND").unwrap_or_else(|_| "0.0.0.0:3000".into()),
    )
    .await
    .unwrap();
    axum::serve(listener, app).await.unwrap();
    std::process::ExitCode::SUCCESS
}
