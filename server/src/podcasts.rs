//! Podcasts in "Musik finden": found in the iTunes catalog, which also names
//! the audio file of every episode as the podcast publishes it. The music
//! service loads exactly that file (job kind "episode") into
//! `Musik/Podcasts/<Podcast>`; nothing is searched on YouTube.
//!
//! Like the music routes these answer 404 without the music service.

use crate::{ApiError, AppState};
use axum::{
    Json,
    extract::{Query, State},
};
use reqwest::Url;
use serde::Deserialize;
use serde_json::{Value, json};

const PODCAST_RESULTS: &str = "50";
const EPISODES: &str = "50";
/// A new episode should show up within the hour, not after days of caching.
const EPISODE_AGE: u64 = 3600;
const DESCRIPTION_CHARS: usize = 300;

fn search_url(words: &str) -> Option<Url> {
    Url::parse_with_params(
        "https://itunes.apple.com/search",
        &[
            ("term", words),
            ("media", "podcast"),
            ("entity", "podcast"),
            ("limit", PODCAST_RESULTS),
            ("country", "DE"),
        ],
    )
    .ok()
}

fn episodes_url(id: u64) -> Option<Url> {
    Url::parse_with_params(
        "https://itunes.apple.com/lookup",
        &[
            ("id", id.to_string().as_str()),
            ("entity", "podcastEpisode"),
            ("limit", EPISODES),
            ("country", "DE"),
        ],
    )
    .ok()
}

/// Only Apple's image servers, so the page never loads pictures from elsewhere.
fn cover(item: &Value) -> Option<&str> {
    ["artworkUrl600", "artworkUrl160", "artworkUrl100"]
        .iter()
        .filter_map(|field| item.get(*field).and_then(Value::as_str))
        .find(|cover| {
            cover.parse::<Url>().is_ok_and(|url| {
                url.scheme() == "https"
                    && url
                        .host_str()
                        .is_some_and(|host| host.ends_with(".mzstatic.com"))
            })
        })
}

fn day(item: &Value) -> Option<&str> {
    item.get("releaseDate")
        .and_then(Value::as_str)
        .and_then(|d| d.get(..10))
}

pub(crate) fn podcast_result(item: &Value) -> Option<Value> {
    if item.get("kind").and_then(Value::as_str) != Some("podcast") {
        return None;
    }
    Some(json!({
        "id": item.get("collectionId")?.as_u64()?,
        "kind": "podcast",
        "title": item.get("collectionName")?.as_str()?,
        "artist": item.get("artistName").and_then(Value::as_str),
        "genre": item.get("primaryGenreName").and_then(Value::as_str),
        "episode_count": item.get("trackCount").and_then(Value::as_u64),
        "released": day(item),
        "cover": cover(item),
    }))
}

/// Only episodes with an audio or video file the service can load.
pub(crate) fn episode_result(item: &Value) -> Option<Value> {
    if item.get("wrapperType").and_then(Value::as_str) != Some("podcastEpisode") {
        return None;
    }
    let file = item.get("episodeUrl")?.as_str()?.parse::<Url>().ok()?;
    if !matches!(file.scheme(), "https" | "http") {
        return None;
    }
    let description = item
        .get("description")
        .and_then(Value::as_str)
        .map(|text| text.chars().take(DESCRIPTION_CHARS).collect::<String>());
    Some(json!({
        "id": item.get("trackId")?.as_u64()?,
        "kind": "episode",
        "title": item.get("trackName")?.as_str()?,
        "released": day(item),
        "seconds": item.get("trackTimeMillis").and_then(Value::as_u64).map(|ms| ms / 1000),
        "description": description,
    }))
}

/// GET /v1/music/search?kind=podcast
pub(crate) async fn search(state: &AppState, words: &str) -> Result<Json<Value>, ApiError> {
    let url = search_url(words).ok_or_else(unavailable)?;
    let items = crate::music_catalog::catalog(state, url)
        .await
        .ok_or_else(unavailable)?;
    let results: Vec<Value> = items.iter().filter_map(podcast_result).collect();
    Ok(Json(json!({ "results": results })))
}

#[derive(Deserialize)]
pub struct PodcastQuery {
    id: u64,
}

/// GET /v1/music/podcast?id=…: the podcast and its newest episodes.
pub async fn episodes(
    State(state): State<AppState>,
    Query(query): Query<PodcastQuery>,
) -> Result<Json<Value>, ApiError> {
    if crate::music::jobs_directory(&state).is_none() {
        return Err(ApiError::not_found());
    }
    let (podcast, episodes) = newest(&state, query.id).await?;
    Ok(Json(json!({ "podcast": podcast, "episodes": episodes })))
}

/// The podcast and its newest episodes, newest first.
pub(crate) async fn newest(state: &AppState, id: u64) -> Result<(Value, Vec<Value>), ApiError> {
    let url = episodes_url(id).ok_or_else(unavailable)?;
    let items = crate::music_catalog::catalog_within(state, url, EPISODE_AGE)
        .await
        .ok_or_else(unavailable)?;
    let podcast = items
        .iter()
        .find_map(podcast_result)
        .ok_or_else(ApiError::not_found)?;
    let mut episodes: Vec<Value> = items.iter().filter_map(episode_result).collect();
    // Whatever order the catalog used.
    episodes.sort_by(|a, b| {
        b["released"]
            .as_str()
            .unwrap_or("")
            .cmp(a["released"].as_str().unwrap_or(""))
    });
    Ok((podcast, episodes))
}

fn unavailable() -> ApiError {
    ApiError(
        axum::http::StatusCode::BAD_GATEWAY,
        "music catalog unreachable",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn podcasts_and_episodes_keep_only_what_can_load() {
        let podcast = json!({"wrapperType": "track", "kind": "podcast", "collectionId": 7, "collectionName": "Marktplausch",
            "artistName": "Zwei Leute", "trackCount": 3, "releaseDate": "2026-11-28T04:00:00Z",
            "artworkUrl600": "https://is1-ssl.mzstatic.com/a/600x600bb.jpg"});
        let shown = podcast_result(&podcast).unwrap();
        assert_eq!(shown["id"], 7);
        assert_eq!(shown["released"], "2026-11-28");
        assert_eq!(
            shown["cover"],
            "https://is1-ssl.mzstatic.com/a/600x600bb.jpg"
        );
        let foreign = json!({"kind": "podcast", "collectionId": 8, "collectionName": "X", "artworkUrl600": "https://example.com/a.jpg"});
        assert!(podcast_result(&foreign).unwrap()["cover"].is_null());
        let episode = json!({"wrapperType": "podcastEpisode", "trackId": 11, "trackName": "Folge 1",
            "releaseDate": "2026-11-21T04:00:00Z", "trackTimeMillis": 4_546_000, "episodeUrl": "https://cdn.example/1.mp3",
            "description": "x".repeat(500)});
        let shown = episode_result(&episode).unwrap();
        assert_eq!(shown["seconds"], 4546);
        assert_eq!(
            shown["description"].as_str().unwrap().chars().count(),
            DESCRIPTION_CHARS
        );
        let without_file =
            json!({"wrapperType": "podcastEpisode", "trackId": 12, "trackName": "Folge 2"});
        assert!(episode_result(&without_file).is_none());
        let odd_scheme = json!({"wrapperType": "podcastEpisode", "trackId": 13, "trackName": "F", "episodeUrl": "file:///etc/passwd"});
        assert!(episode_result(&odd_scheme).is_none());
    }
}
