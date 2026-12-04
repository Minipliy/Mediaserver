//! Subtitles, lyrics, uploads, music requests and deleting.
mod common;
use common::*;

#[tokio::test]
async fn subtitles_lyrics_and_uploads() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("media");
    std::fs::create_dir_all(root.join("Filme")).unwrap();
    std::fs::create_dir_all(root.join("Musik/Album")).unwrap();
    std::fs::write(root.join("Filme/Film.mp4"), b"video").unwrap();
    std::fs::write(
        root.join("Filme/Film.de.srt"),
        b"1\n00:00:01,000 --> 00:00:02,000\nGr\xFC\xDFe\n",
    )
    .unwrap();
    std::fs::write(root.join("Musik/Album/01 Lied.mp3"), b"audio").unwrap();
    std::fs::write(
        root.join("Musik/Album/01 Lied.lrc"),
        "[00:01.00] eins\n[00:02.00] zwei\n[00:03.00] drei\n",
    )
    .unwrap();
    // SAFETY: tests in this file do not read MINIPLY_* variables concurrently
    // except this one, which only enables uploads and disables online lookups.
    unsafe {
        std::env::set_var("MINIPLY_UPLOADS", "1");
        std::env::set_var("MINIPLY_ONLINE_METADATA", "0");
    }
    let state = AppState::new(root.clone(), TOKEN, temp.path().join("db.sqlite"))
        .await
        .unwrap();
    let app = router(state.clone());
    let (_, _, body) = call(&app, "GET", "/v1/library?limit=500", true, None, &[]).await;
    let page: Value = serde_json::from_slice(&body).unwrap();
    let find = |path: &str| {
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["path"] == path)
            .unwrap()
            .clone()
    };
    let film = find("Filme/Film.mp4");
    assert_eq!(film["subtitles"][0]["language"], "de");
    assert_eq!(film["subtitles"][0]["label"], "Deutsch");
    let subtitle_id = film["subtitles"][0]["id"].as_str().unwrap().to_owned();
    let (status, headers, body) = call(
        &app,
        "GET",
        &format!("/v1/subtitles/{subtitle_id}"),
        true,
        None,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["content-type"], "text/vtt; charset=utf-8");
    let text = String::from_utf8(body).unwrap();
    assert!(text.starts_with("WEBVTT"));
    assert!(text.contains("00:00:01.000 --> 00:00:02.000"));
    assert!(text.contains("Grüße"));

    let song = find("Musik/Album/01 Lied.mp3");
    assert_eq!(song["has_lyrics"], true);
    let id = song["id"].as_str().unwrap();
    let (status, _, body) = call(&app, "GET", &format!("/v1/lyrics/{id}"), true, None, &[]).await;
    assert_eq!(status, StatusCode::OK);
    let lyrics: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(lyrics["source"], "file");
    assert!(
        lyrics["synced"]
            .as_str()
            .unwrap()
            .contains("[00:02.00] zwei")
    );
    let film_id = film["id"].as_str().unwrap();
    assert_eq!(
        call(
            &app,
            "GET",
            &format!("/v1/lyrics/{film_id}"),
            true,
            None,
            &[]
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );

    let upload = |path: &str, data: &'static [u8], authenticated: bool| {
        let mut request = Request::builder().method("POST").uri(path);
        if authenticated {
            request = request.header("Authorization", format!("Bearer {TOKEN}"));
        }
        let request = request.body(Body::from(data)).unwrap();
        let app = app.clone();
        async move { app.oneshot(request).await.unwrap().status() }
    };
    let target = "/v1/upload?path=Musik%2FNeues%20Album&name=01%20Neu.mp3";
    assert_eq!(upload(target, b"x", false).await, StatusCode::UNAUTHORIZED);
    // Larger than the normal 64 KiB JSON limit.
    let big: &'static [u8] = Box::leak(vec![7u8; 200 * 1024].into_boxed_slice());
    assert_eq!(upload(target, big, true).await, StatusCode::CREATED);
    assert_eq!(
        std::fs::read(root.join("Musik/Neues Album/01 Neu.mp3"))
            .unwrap()
            .len(),
        200 * 1024
    );
    assert_eq!(upload(target, b"replace", true).await, StatusCode::CONFLICT);
    assert_eq!(
        std::fs::read(root.join("Musik/Neues Album/01 Neu.mp3"))
            .unwrap()
            .len(),
        200 * 1024
    );
    for bad in [
        "/v1/upload?path=..%2F..&name=x.mp3",
        "/v1/upload?path=Musik&name=.hidden.mp3",
        "/v1/upload?path=Musik&name=a%2Fb.mp3",
    ] {
        assert_eq!(
            upload(bad, b"x", true).await,
            StatusCode::BAD_REQUEST,
            "{bad}"
        );
    }
    assert!(!temp.path().join("x.mp3").exists());

    // Resumable upload in parts, with a dropped connection in between.
    let id = "6f1c2a10-7b1e-4a53-9c11-2f6f3f1d0a01";
    let put = |offset: usize, data: &'static [u8]| {
        let app = app.clone();
        let uri =
            format!("/v1/uploads/{id}?offset={offset}&bytes=10&path=Musik%2FTeile&name=teile.mp3");
        async move {
            let request = Request::builder()
                .method("PUT")
                .uri(uri)
                .header("authorization", format!("Bearer {TOKEN}"))
                .body(Body::from(data))
                .unwrap();
            app.oneshot(request).await.unwrap().status()
        }
    };
    let received = |app: Router| async move {
        let (status, _, body) =
            call(&app, "GET", &format!("/v1/uploads/{id}"), true, None, &[]).await;
        assert_eq!(status, StatusCode::OK);
        serde_json::from_slice::<Value>(&body).unwrap()["received"]
            .as_u64()
            .unwrap()
    };
    assert_eq!(received(app.clone()).await, 0);
    let (status, _, _) = call(&app, "GET", &format!("/v1/uploads/{id}"), false, None, &[]).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(put(0, b"0123").await, StatusCode::OK);
    assert_eq!(received(app.clone()).await, 4);
    assert!(!root.join("Musik/Teile/teile.mp3").exists());
    assert_eq!(put(2, b"xx").await, StatusCode::PRECONDITION_FAILED);
    assert_eq!(received(app.clone()).await, 4);
    assert_eq!(put(4, b"456789").await, StatusCode::CREATED);
    assert_eq!(
        std::fs::read(root.join("Musik/Teile/teile.mp3")).unwrap(),
        b"0123456789"
    );
    assert_eq!(received(app.clone()).await, 0);
    // The answer to the last part got lost: asking again hears "done".
    assert_eq!(put(0, b"0123").await, StatusCode::CREATED);
    assert_eq!(
        std::fs::read(root.join("Musik/Teile/teile.mp3")).unwrap(),
        b"0123456789"
    );
    // Another upload to the same name is a real conflict.
    let rival = "6f1c2a10-7b1e-4a53-9c11-2f6f3f1d0a03";
    let request = Request::builder()
        .method("PUT")
        .uri(format!(
            "/v1/uploads/{rival}?offset=0&bytes=10&path=Musik%2FTeile&name=teile.mp3"
        ))
        .header("authorization", format!("Bearer {TOKEN}"))
        .body(Body::from("0"))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(request).await.unwrap().status(),
        StatusCode::CONFLICT
    );
    // More than announced, a bad ID and a bad target change nothing.
    let other = "6f1c2a10-7b1e-4a53-9c11-2f6f3f1d0a02";
    let send = |uri: String| {
        let app = app.clone();
        async move {
            let request = Request::builder()
                .method("PUT")
                .uri(uri)
                .header("authorization", format!("Bearer {TOKEN}"))
                .body(Body::from("abc"))
                .unwrap();
            app.oneshot(request).await.unwrap().status()
        }
    };
    assert_eq!(
        send(format!(
            "/v1/uploads/{other}?offset=0&bytes=2&path=Musik&name=a.mp3"
        ))
        .await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        send("/v1/uploads/..%2F..%2Fx?offset=0&bytes=3&path=Musik&name=a.mp3".into()).await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        send(format!(
            "/v1/uploads/{other}?offset=0&bytes=3&path=..%2F..&name=a.mp3"
        ))
        .await,
        StatusCode::BAD_REQUEST
    );
    let (status, _, _) = call(
        &app,
        "DELETE",
        &format!("/v1/uploads/{other}"),
        true,
        None,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(!root.join("Musik/a.mp3").exists());

    let (status, _, _) = call(
        &app,
        "DELETE",
        &format!("/v1/uploads/{id}"),
        true,
        None,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let leftovers = std::fs::read_dir(root.join(".miniply-upload"))
        .unwrap()
        .count();
    assert_eq!(leftovers, 0);
    unsafe {
        std::env::remove_var("MINIPLY_UPLOADS");
        std::env::remove_var("MINIPLY_ONLINE_METADATA");
    }
}

#[tokio::test]
async fn music_requests_wait_for_the_service() {
    let f = Fixture::new().await;
    let new = json!({"kind": "album", "item_id": 42, "title": "Views", "artist": "Drake"});
    let (status, _, _) = f.call("GET", "/v1/music/jobs", true, None, &[]).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let jobs = f.database.parent().unwrap().join("music-jobs");
    std::fs::create_dir(&jobs).unwrap();
    let (status, _, _) = f.call("GET", "/v1/music/jobs", false, None, &[]).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _, body) = f
        .call("POST", "/v1/music/jobs", true, Some(new.clone()), &[])
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let job: Value = serde_json::from_slice(&body).unwrap();
    let id = job["id"].as_str().unwrap().to_owned();
    assert_eq!(job["state"], "queued");

    // The same request again is the same job.
    let (status, _, body) = f.call("POST", "/v1/music/jobs", true, Some(new), &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(serde_json::from_slice::<Value>(&body).unwrap()["id"], *id);
    let bad = json!({"kind": "playlist", "item_id": 1, "title": "x"});
    let (status, _, _) = f.call("POST", "/v1/music/jobs", true, Some(bad), &[]).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    // A podcast episode names its podcast, whose catalog entry lists the file.
    for bad in [
        json!({"kind": "episode", "item_id": 11, "title": "Folge"}),
        json!({"kind": "episode", "item_id": 11, "title": "Folge", "podcast_id": 0}),
        json!({"kind": "album", "item_id": 11, "title": "x", "podcast_id": 7}),
    ] {
        let (status, _, _) = f.call("POST", "/v1/music/jobs", true, Some(bad), &[]).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let episode = json!({"kind": "episode", "item_id": 11, "title": "Folge", "artist": "Podcast", "podcast_id": 7});
    let (status, _, body) = f
        .call("POST", "/v1/music/jobs", true, Some(episode), &[])
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let filed: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(filed["podcast_id"], 7);
    let (status, _, _) = f
        .call(
            "DELETE",
            &format!("/v1/music/jobs/{}", filed["id"].as_str().unwrap()),
            true,
            None,
            &[],
        )
        .await;
    assert!(status.is_success());

    // Progress from the service; a running job is only asked to stop.
    std::fs::write(
        jobs.join(format!("{id}.state.json")),
        json!({"state": "running", "done": 3, "total": 20, "current": "Hype", "missing": ["9"]})
            .to_string(),
    )
    .unwrap();
    std::fs::write(jobs.join("heartbeat"), []).unwrap();
    let (_, _, body) = f.call("GET", "/v1/music/jobs", true, None, &[]).await;
    let list: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(list["service_online"], true);
    assert_eq!(list["jobs"][0]["done"], 3);
    assert_eq!(list["jobs"][0]["title"], "Views");
    let path = format!("/v1/music/jobs/{id}");
    let (status, _, _) = f.call("DELETE", &path, true, None, &[]).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert!(jobs.join(format!("{id}.cancel")).exists());

    // A finished job is forgotten; other names never reach the file system.
    std::fs::write(
        jobs.join(format!("{id}.state.json")),
        json!({"state": "done"}).to_string(),
    )
    .unwrap();
    let (status, _, _) = f.call("DELETE", &path, true, None, &[]).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(!jobs.join(format!("{id}.json")).exists());
    let (status, _, _) = f
        .call("DELETE", "/v1/music/jobs/..%2Fstate", true, None, &[])
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn deleting_moves_files_to_the_trash() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("media");
    let album = root.join("Musik/Künstler - Album");
    let show = root.join("Serien/Show/Staffel 1");
    std::fs::create_dir_all(&album).unwrap();
    std::fs::create_dir_all(&show).unwrap();
    std::fs::write(album.join("01 A.mp3"), b"a").unwrap();
    std::fs::write(album.join("01 A.lrc"), b"[00:01]a").unwrap();
    std::fs::write(album.join("02 B.mp3"), b"b").unwrap();
    std::fs::write(album.join("cover.jpg"), b"c").unwrap();
    std::fs::write(album.join(".DS_Store"), b"d").unwrap();
    std::fs::write(show.join("S01E01.mp4"), b"e").unwrap();
    std::fs::write(show.join("S01E01.de.srt"), b"f").unwrap();
    std::fs::write(root.join("Serien/Show/notes.pdf"), b"g").unwrap();
    let state = AppState::new(root.clone(), TOKEN, temp.path().join("db.sqlite"))
        .await
        .unwrap();

    let id = |path: &str| hex::encode(Sha256::digest(path.as_bytes()));
    let call = |app: Router, ids: Vec<String>, token: &'static str| async move {
        let request = Request::builder()
            .method("POST")
            .uri("/v1/media/delete")
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .body(Body::from(json!({ "ids": ids }).to_string()))
            .unwrap();
        let response = app.oneshot(request).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), 1 << 16).await.unwrap();
        (
            status,
            serde_json::from_slice::<Value>(&body).unwrap_or(Value::Null),
        )
    };
    let a = id("Musik/Künstler - Album/01 A.mp3");
    let b = id("Musik/Künstler - Album/02 B.mp3");
    let episode = id("Serien/Show/Staffel 1/S01E01.mp4");

    // Off by default, and never without the token.
    let (status, _) = call(router(state.clone()), vec![a.clone()], TOKEN).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(album.join("01 A.mp3").exists());
    let app = router(state.with_deletes());
    let (status, _) = call(app.clone(), vec![a.clone()], "wrong-token").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(album.join("01 A.mp3").exists());

    // One song: the lyrics go with it, the album stays.
    let unknown = "0".repeat(64);
    let (status, body) = call(app.clone(), vec![a.clone(), unknown], TOKEN).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({"deleted": 1, "failed": 0}));
    assert!(!album.join("01 A.mp3").exists() && !album.join("01 A.lrc").exists());
    assert!(album.join("02 B.mp3").exists() && album.join("cover.jpg").exists());
    let trash = root.join(".miniply-papierkorb");
    let batch = std::fs::read_dir(&trash)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert!(batch.join("Musik/Künstler - Album/01 A.mp3").exists());

    // The last song takes the album folder and its cover along, not "Musik".
    let (_, body) = call(app.clone(), vec![b], TOKEN).await;
    assert_eq!(body["deleted"], 1);
    assert!(!album.exists());
    assert!(root.join("Musik").exists());

    // A folder with other files stays.
    let (_, body) = call(app.clone(), vec![episode], TOKEN).await;
    assert_eq!(body["deleted"], 1);
    assert!(!show.exists());
    assert!(root.join("Serien/Show/notes.pdf").exists());

    // A file that is no longer known is not an error, other kinds are refused.
    let (status, body) = call(app.clone(), vec![a], TOKEN).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["deleted"], 0);
    let pdf = id("Serien/Show/notes.pdf");
    let (_, body) = call(app, vec![pdf], TOKEN).await;
    assert_eq!(body["deleted"], 0);
    assert!(root.join("Serien/Show/notes.pdf").exists());
}

#[tokio::test]
async fn podcasts_can_be_subscribed() {
    let f = Fixture::new().await;
    let (status, _, body) = f
        .call("GET", "/v1/music/podcasts/follows", true, None, &[])
        .await;
    assert_eq!(status, StatusCode::OK);
    let empty: Value = serde_json::from_slice(&body).unwrap();
    assert!(empty["podcasts"].as_array().unwrap().is_empty());
    // Without the music service the subscription is kept, nothing is loaded.
    assert_eq!(empty["loading"], false);
    let subscribe = json!({"id": 7, "title": "Marktplausch", "cover": "https://is1-ssl.mzstatic.com/a.jpg", "follow": true});
    let (status, _, body) = f
        .call(
            "POST",
            "/v1/music/podcasts/follows",
            true,
            Some(subscribe.clone()),
            &[],
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let list: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(list["podcasts"][0]["id"], 7);
    assert_eq!(list["podcasts"][0]["title"], "Marktplausch");
    // Again keeps one entry with the first date.
    let since = list["podcasts"][0]["since"].clone();
    let (_, _, body) = f
        .call(
            "POST",
            "/v1/music/podcasts/follows",
            true,
            Some(subscribe),
            &[],
        )
        .await;
    let again: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(again["podcasts"].as_array().unwrap().len(), 1);
    assert_eq!(again["podcasts"][0]["since"], since);
    for bad in [
        json!({"id": 0, "title": "x", "follow": true}),
        json!({"id": 8, "title": " ", "follow": true}),
    ] {
        let (status, _, _) = f
            .call("POST", "/v1/music/podcasts/follows", true, Some(bad), &[])
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let (_, _, body) = f
        .call(
            "POST",
            "/v1/music/podcasts/follows",
            true,
            Some(json!({"id": 7, "follow": false})),
            &[],
        )
        .await;
    let gone: Value = serde_json::from_slice(&body).unwrap();
    assert!(gone["podcasts"].as_array().unwrap().is_empty());
    let (status, _, _) = f
        .call("GET", "/v1/music/podcasts/follows", false, None, &[])
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}
