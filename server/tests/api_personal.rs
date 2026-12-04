//! Playlists, positions and personal state synced between devices.
mod common;
use common::*;

#[tokio::test]
async fn playlists_and_progress_survive_restart() {
    let f = Fixture::new().await;
    let id = f.id("audio").await;
    let value = json!({"name":"Abendmusik","media_ids":[id]});
    let (status, _, body) = f
        .call("POST", "/v1/playlists", true, Some(value), &[])
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let playlist: Value = serde_json::from_slice(&body).unwrap();
    let playlist_id = playlist["id"].as_str().unwrap();
    assert_eq!(
        f.call(
            "PUT",
            &format!("/v1/progress/{id}"),
            true,
            Some(json!({"seconds":42.5})),
            &[]
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    let state = AppState::new(f.root.clone(), TOKEN, f.database.clone())
        .await
        .unwrap();
    let app = router(state);
    let (_, _, body) = call(&app, "GET", "/v1/playlists", true, None, &[]).await;
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap()[0]["name"],
        "Abendmusik"
    );
    let (_, _, body) = call(&app, "GET", &format!("/v1/progress/{id}"), true, None, &[]).await;
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap()["seconds"],
        42.5
    );
    assert_eq!(
        call(
            &app,
            "DELETE",
            &format!("/v1/playlists/{playlist_id}"),
            true,
            None,
            &[]
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        call(
            &app,
            "DELETE",
            &format!("/v1/playlists/{playlist_id}"),
            true,
            None,
            &[]
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn newest_position_wins_even_when_sent_late() {
    let f = Fixture::new().await;
    let id = f.id("video").await;
    let path = format!("/v1/progress/{id}");
    let put = |seconds: f64, at: u64| json!({"seconds": seconds, "updated_at": at});
    // The iPad saves minute 20 now; the iPhone sends its offline minute 14 from earlier.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    for (seconds, at) in [(1200.0, now - 60), (840.0, now - 600)] {
        let (status, _, _) = f
            .call("PUT", &path, true, Some(put(seconds, at)), &[])
            .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    }
    let (_, _, body) = f.call("GET", &path, true, None, &[]).await;
    let saved: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(saved["seconds"], 1200.0);
    // A newer one replaces it; a time in the future counts as now.
    f.call("PUT", &path, true, Some(put(1300.0, now + 86_400)), &[])
        .await;
    let (_, _, body) = f.call("GET", &path, true, None, &[]).await;
    let saved: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(saved["seconds"], 1300.0);
    assert!(saved["updated_at"].as_u64().unwrap() <= now + 5);
    // Older apps send no time: it counts as now.
    f.call("PUT", &path, true, Some(json!({"seconds": 1400.0})), &[])
        .await;
    let (_, _, body) = f.call("GET", &path, true, None, &[]).await;
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap()["seconds"],
        1400.0
    );
}

#[tokio::test]
async fn rejects_invalid_updates_and_keeps_database_private() {
    let f = Fixture::new().await;
    let id = f.id("audio").await;
    let video = f.id("video").await;
    for value in [
        json!({"name":" ","media_ids":[]}),
        json!({"name":"bad","media_ids":[video]}),
    ] {
        assert_eq!(
            f.call("POST", "/v1/playlists", true, Some(value), &[])
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(
        f.call(
            "PUT",
            &format!("/v1/progress/{id}"),
            true,
            Some(json!({"seconds":-1})),
            &[]
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert!(
        AppState::new(f.root.clone(), TOKEN, f.root.join("state.sqlite"))
            .await
            .is_err()
    );
    assert!(
        AppState::new(f.root.clone(), "short", f.database.clone())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn skipped_songs_are_shared_per_collection() {
    let f = Fixture::new().await;
    let a = "a".repeat(64);
    let sync = |body: Value| async {
        f.call("POST", "/v1/personal/sync", true, Some(body), &[])
            .await
    };
    // Left out of one album, but not of a playlist with the same song.
    let (status, _, _) = sync(json!({
        "device": "phone",
        "skipped": [
            {"collection": "Musik/Künstler/Album", "id": a, "on": true, "at": 100.0},
            {"collection": "playlist-1", "id": a, "on": true, "at": 100.0}
        ]
    }))
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, body) = sync(json!({
        "device": "web",
        "skipped": [{"collection": "playlist-1", "id": a, "on": false, "at": 200.0}]
    }))
    .await;
    assert_eq!(status, StatusCode::OK);
    let merged: Value = serde_json::from_slice(&body).unwrap();
    let skipped = merged["skipped"].as_array().unwrap();
    let on = |collection: &str| {
        skipped
            .iter()
            .find(|f| f["collection"] == collection && f["id"] == a)
            .unwrap()["on"]
            .clone()
    };
    assert_eq!(on("Musik/Künstler/Album"), true);
    assert_eq!(on("playlist-1"), false);
    // Skip marks are not favourites or watched episodes.
    assert!(merged["favorites"].as_array().unwrap().is_empty());
    assert!(merged["watched"].as_array().unwrap().is_empty());
    let (status, _, _) = sync(json!({
        "device": "phone",
        "skipped": [{"collection": "", "id": a, "on": true, "at": 1.0}]
    }))
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn personal_state_merges_between_devices() {
    let f = Fixture::new().await;
    let a = "a".repeat(64);
    let b = "b".repeat(64);
    let sync = |body: Value| async {
        f.call("POST", "/v1/personal/sync", true, Some(body), &[])
            .await
    };
    let (status, _, _) = f
        .call(
            "POST",
            "/v1/personal/sync",
            false,
            Some(json!({"device": "x"})),
            &[],
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _, _) = sync(json!({
        "device": "phone",
        "favorites": [{"id": a, "on": true, "at": 100.0}, {"id": b, "on": true, "at": 100.0}],
        "watched": [{"id": a, "on": true, "at": 50.0}],
        "plays": [{"id": a, "count": 3}],
        "last_played": [{"id": a, "at": 500.0}]
    }))
    .await;
    assert_eq!(status, StatusCode::OK);
    // The tablet removes a favourite later, has older data for the other and
    // counts its own plays. Its older last play time does not win.
    let (status, _, body) = sync(json!({
        "device": "tablet",
        "favorites": [{"id": a, "on": false, "at": 200.0}, {"id": b, "on": false, "at": 10.0}],
        "plays": [{"id": a, "count": 2}],
        "last_played": [{"id": a, "at": 400.0}]
    }))
    .await;
    assert_eq!(status, StatusCode::OK);
    let merged: Value = serde_json::from_slice(&body).unwrap();
    let flag = |list: &str, id: &str| {
        merged[list]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"] == id)
            .unwrap()
            .clone()
    };
    assert_eq!(flag("favorites", &a)["on"], false);
    assert_eq!(flag("favorites", &b)["on"], true);
    assert_eq!(flag("watched", &a)["on"], true);
    assert_eq!(flag("plays", &a)["count"], 5);
    assert_eq!(flag("last_played", &a)["at"], 500.0);
    // Syncing again changes nothing, and a device never loses plays.
    let (_, _, body) = sync(json!({"device": "phone", "plays": [{"id": a, "count": 1}]})).await;
    let again: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(again["plays"][0]["count"], 5);
    // Only changes since the last answer come back.
    let cursor = again["cursor"].as_i64().unwrap();
    let (_, _, body) = sync(json!({"device": "phone", "since": cursor})).await;
    let quiet: Value = serde_json::from_slice(&body).unwrap();
    assert!(quiet["cursor"].as_i64().unwrap() > cursor);
    for list in ["favorites", "watched", "plays", "last_played"] {
        assert_eq!(quiet[list].as_array().unwrap().len(), 0, "{list}");
    }
    let cursor = quiet["cursor"].as_i64().unwrap();
    sync(json!({"device": "tablet", "plays": [{"id": a, "count": 4}],
                "watched": [{"id": b, "on": true, "at": 300.0}]}))
    .await;
    let (_, _, body) = sync(json!({"device": "phone", "since": cursor})).await;
    let changed: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(changed["plays"], json!([{"id": a, "count": 7}]));
    assert_eq!(changed["watched"][0]["id"], json!(b));
    assert_eq!(changed["favorites"].as_array().unwrap().len(), 0);
    // A clock far in the future cannot block all later changes.
    let (_, _, body) =
        sync(json!({"device": "phone", "watched": [{"id": b, "on": true, "at": 9e15}]})).await;
    let clamped: Value = serde_json::from_slice(&body).unwrap();
    assert!(
        clamped["watched"]
            .as_array()
            .unwrap()
            .iter()
            .all(|w| w["at"].as_f64().unwrap() < 1e12)
    );
    for bad in [
        json!({"device": "../x"}),
        json!({"device": "ok", "plays": [{"id": "../../etc", "count": 1}]}),
        json!({"device": "ok", "favorites": [{"id": "ABC", "on": true, "at": 1.0}]}),
    ] {
        assert_eq!(sync(bad).await.0, StatusCode::BAD_REQUEST);
    }
}
