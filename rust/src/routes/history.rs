use axum::{
    Json, Router,
    extract::{RawQuery, State},
    http::StatusCode,
    routing::get,
};

use super::{Page, int_param};
use crate::{
    app::AppState,
    auth::{ApiError, Approved},
    repo::{self, HistoryItem},
};

pub fn routes() -> Router<AppState> {
    Router::new().route("/history", get(list).delete(clear))
}

async fn list(
    State(s): State<AppState>,
    Approved(c): Approved,
    RawQuery(q): RawQuery,
) -> Result<Json<Page<HistoryItem>>, ApiError> {
    let offset = int_param(q.as_deref(), "offset", 0, 0, None)?;
    let limit = int_param(q.as_deref(), "limit", 20, 1, Some(100))?;
    let (items, total) = repo::history_list(&s.db, c.user_id, offset, limit).await.map_err(ApiError::internal)?;
    Ok(Json(Page { total, items }))
}

async fn clear(State(s): State<AppState>, Approved(c): Approved) -> Result<StatusCode, ApiError> {
    repo::history_clear(&s.db, c.user_id).await.map_err(ApiError::internal)?;
    Ok(StatusCode::NO_CONTENT)
}
