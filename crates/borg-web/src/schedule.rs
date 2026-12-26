//! `GET /api/schedule?from=&to=`: this machine's local jobs, live and finished (borg schedule/overview.rs).
//!
//! It is about the machine: it takes no collective, and names the drones of every collective this service
//! shows. Both times are Unix milliseconds. Left out, `to` is now and `from` a day before `to`.

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json, Response};
use borg::clock::DAY_MS;
use borg::collective::Share;
use borg::schedule::{Range, RangeError};
use borg::{learn, top};
use serde::Deserialize;

use super::{App, off_workers};

/// Protocol: the view's name on the change stream (`/api/events`).
pub(super) const VIEW: &str = "schedule";

/// A misspelt or foreign parameter is refused as a bad value is: neither may pass for the default.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Ask {
    from: Option<u64>,
    to: Option<u64>,
}

impl Ask {
    fn range(&self, now: u64) -> Result<Range, RangeError> {
        let to = self.to.unwrap_or(now);
        Range::new(self.from.unwrap_or_else(|| to.saturating_sub(DAY_MS.unsigned_abs())), to)
    }
}

pub(super) async fn view(State(app): State<Arc<App>>, Query(ask): Query<Ask>) -> Response {
    off_workers(move || {
        let now = learn::now_ms();
        let range = match ask.range(u64::try_from(now).unwrap_or_default()) {
            Ok(range) => range,
            Err(e) => return (StatusCode::BAD_REQUEST, format!("{e}\n")).into_response(),
        };
        let drones: Vec<_> = app.minds.iter().flat_map(|m| top::drones(&m.home, m.share == Share::Team, now)).collect();
        Json(app.schedule.overview(range, &drones)).into_response()
    })
    .await
}
