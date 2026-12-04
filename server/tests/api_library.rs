//! Browsing, scanning, albums, series and list caching.
mod common;
use common::*;

#[tokio::test]
async fn browsing_pagination_and_rescan() {
    let f = Fixture::new().await;
    let (_, _, body) = f
        .call("GET", "/v1/library?limit=1&offset=1", true, None, &[])
        .await;
    let page: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(page["total"], 3);
    assert_eq!(page["offset"], 1);
    assert_eq!(page["items"].as_array().unwrap().len(), 1);
    assert_eq!(page["items"][0]["path"], "clip.mp4");
    let (_, _, body) = f
        .call(
            "GET",
            "/v1/library?kind=audio&search=SONG&limit=1",
            true,
            None,
            &[],
        )
        .await;
    let page: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(page["total"], 1);
    assert_eq!(page["items"][0]["path"], "Album/song.mp3");
    let (_, _, body) = f.call("GET", "/v1/files", true, None, &[]).await;
    let page: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(page["directories"], json!(["Album", "Empty"]));
    assert_eq!(
        f.call("GET", "/v1/files?path=..", true, None, &[]).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        f.call("GET", "/v1/files?path=%2Fetc", true, None, &[])
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    std::fs::remove_file(f.root.join("clip.mp4")).unwrap();
    std::fs::write(f.root.join("new.mov"), b"new").unwrap();
    assert_eq!(
        f.call("POST", "/v1/scan", true, None, &[]).await.0,
        StatusCode::NO_CONTENT
    );
    let (_, _, body) = f
        .call("GET", "/v1/library?kind=video", true, None, &[])
        .await;
    let page: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(page["items"][0]["name"], "new.mov");
}

#[tokio::test]
async fn home_shortcut_is_off_unless_set_up() {
    let f = Fixture::new().await;
    assert_eq!(
        f.call("GET", "/v1/home", true, None, &[]).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        f.call("GET", "/v1/home", false, None, &[]).await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn unchanged_lists_answer_without_a_body() {
    let f = Fixture::new().await;
    for path in ["/v1/library?offset=0&limit=500", "/v1/playlists"] {
        let (status, headers, body) = f.call("GET", path, true, None, &[]).await;
        assert_eq!(status, StatusCode::OK);
        assert!(!body.is_empty());
        let tag = headers["etag"].to_str().unwrap().to_owned();
        assert_eq!(headers["cache-control"], "private, no-cache");
        let (status, headers, body) = f
            .call("GET", path, true, None, &[("If-None-Match", &tag)])
            .await;
        assert_eq!(status, StatusCode::NOT_MODIFIED, "{path}");
        assert!(body.is_empty());
        assert_eq!(headers["etag"].to_str().unwrap(), tag);
    }
    // A new scan without new files keeps the library's fingerprint.
    let path = "/v1/library?offset=0&limit=500";
    let (_, headers, _) = f.call("GET", path, true, None, &[]).await;
    let library = headers["etag"].to_str().unwrap().to_owned();
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    f.call("POST", "/v1/scan", true, None, &[]).await;
    let (status, _, _) = f
        .call("GET", path, true, None, &[("If-None-Match", &library)])
        .await;
    assert_eq!(status, StatusCode::NOT_MODIFIED, "a scan without changes");
    // A change gives a new fingerprint and the full answer again.
    let (_, headers, _) = f.call("GET", "/v1/playlists", true, None, &[]).await;
    let before = headers["etag"].to_str().unwrap().to_owned();
    f.call(
        "POST",
        "/v1/playlists",
        true,
        Some(json!({"name": "Neu", "media_ids": []})),
        &[],
    )
    .await;
    let (status, headers, body) = f
        .call(
            "GET",
            "/v1/playlists",
            true,
            None,
            &[("If-None-Match", &before)],
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_ne!(headers["etag"].to_str().unwrap(), before);
    assert!(!body.is_empty());
    // Without a token there is no fingerprint to compare against.
    let (status, _, _) = f
        .call(
            "GET",
            "/v1/playlists",
            false,
            None,
            &[("If-None-Match", &before)],
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn folders_become_albums_with_covers_and_series_get_seasons() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("media");
    let album = root.join("Musik/Linkin Park/Hybrid Theory");
    std::fs::create_dir_all(album.join("CD2")).unwrap();
    std::fs::write(album.join("01 Papercut.mp3"), b"audio-one").unwrap();
    std::fs::write(album.join("CD2/01 Bonus.mp3"), b"audio-two").unwrap();
    std::fs::write(album.join("IMG_0001.jpg"), b"other-image").unwrap();
    std::fs::write(album.join("cover.jpg"), b"\xFF\xD8cover-image").unwrap();
    std::fs::write(root.join("Musik/loose.mp3"), b"loose").unwrap();
    for season in ["Season 1", "Season 12", "Season 4"] {
        let dir = root.join("Serien/Two and a Half Men").join(season);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("S01E02 - Folge.mp4"), b"video").unwrap();
    }
    std::fs::write(root.join("Serien/Two and a Half Men/poster.png"), b"poster").unwrap();
    let state = AppState::new(root.clone(), TOKEN, temp.path().join("db.sqlite"))
        .await
        .unwrap();
    let app = router(state);
    let (_, _, body) = call(&app, "GET", "/v1/library?limit=500", true, None, &[]).await;
    let page: Value = serde_json::from_slice(&body).unwrap();
    let item = |path: &str| {
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["path"] == path)
            .unwrap_or_else(|| panic!("{path}"))
            .clone()
    };
    let cover_id = hex::encode(Sha256::digest(
        "Musik/Linkin Park/Hybrid Theory/cover.jpg".as_bytes(),
    ));
    let track = item("Musik/Linkin Park/Hybrid Theory/01 Papercut.mp3");
    assert_eq!(track["album"], "Hybrid Theory");
    assert_eq!(track["album_key"], "Musik/Linkin Park/Hybrid Theory");
    assert_eq!(track["artist"], "Linkin Park");
    assert_eq!(track["album_artist"], "Linkin Park");
    assert_eq!(track["cover_id"], cover_id.as_str());
    let bonus = item("Musik/Linkin Park/Hybrid Theory/CD2/01 Bonus.mp3");
    assert_eq!(bonus["album_key"], "Musik/Linkin Park/Hybrid Theory");
    assert_eq!(bonus["disc_number"], 2);
    let loose = item("Musik/loose.mp3");
    assert!(loose.get("album_key").is_none());
    for (season, number) in [("Season 1", 1), ("Season 12", 12), ("Season 4", 4)] {
        let episode = item(&format!(
            "Serien/Two and a Half Men/{season}/S01E02 - Folge.mp4"
        ));
        assert_eq!(episode["series_key"], "Serien/Two and a Half Men");
        assert_eq!(episode["season_folder"], season);
        assert_eq!(episode["season"], number);
        assert_eq!(episode["episode"], 2);
        assert_eq!(
            episode["cover_id"],
            hex::encode(Sha256::digest(
                "Serien/Two and a Half Men/poster.png".as_bytes()
            ))
            .as_str()
        );
    }

    let (status, _, body) = call(&app, "GET", "/v1/metadata", true, None, &[]).await;
    assert_eq!(status, StatusCode::OK);
    let metadata: Value = serde_json::from_slice(&body).unwrap();
    assert!(
        metadata["covers"].as_array().unwrap().contains(
            &json!({"directory": "Musik/Linkin Park/Hybrid Theory", "artwork": cover_id})
        )
    );
    assert!(metadata["albums"].as_array().unwrap().is_empty());

    let (status, headers, body) = call(
        &app,
        "GET",
        &format!("/v1/artwork/{cover_id}"),
        true,
        None,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["content-type"], "image/jpeg");
    assert_eq!(headers["cache-control"], "private, max-age=604800");
    assert_eq!(body, b"\xFF\xD8cover-image");
    let video_id = item("Serien/Two and a Half Men/Season 1/S01E02 - Folge.mp4")["id"]
        .as_str()
        .unwrap()
        .to_owned();
    for path in [
        format!("/v1/artwork/{video_id}"),
        "/v1/artwork/web-0123".into(),
        "/v1/artwork/web-0123456789abcdef0123456789abcdef".into(),
    ] {
        assert_eq!(
            call(&app, "GET", &path, true, None, &[]).await.0,
            StatusCode::NOT_FOUND,
            "{path}"
        );
    }
    assert_eq!(
        call(
            &app,
            "GET",
            &format!("/v1/artwork/{cover_id}"),
            false,
            None,
            &[]
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
}
