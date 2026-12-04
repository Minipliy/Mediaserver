//! Authentication, tickets, byte ranges and path safety.
mod common;
use common::*;

#[tokio::test]
async fn all_private_routes_require_bearer() {
    let f = Fixture::new().await;
    for (method, path) in [
        ("GET", "/v1/library"),
        ("GET", "/v1/files"),
        ("GET", "/v1/storage"),
        ("GET", "/v1/playlists"),
        ("POST", "/v1/scan"),
        ("POST", "/v1/media/id/ticket"),
        ("GET", "/v1/files/id/download"),
        ("PUT", "/v1/progress/id"),
        ("DELETE", "/v1/playlists/id"),
    ] {
        let (status, headers, _) = f.call(method, path, false, None, &[]).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{path}");
        assert_eq!(headers["cache-control"], "private, no-store");
    }
    assert_eq!(
        f.call(
            "GET",
            &format!("/v1/library?token={TOKEN}"),
            false,
            None,
            &[]
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        f.call(
            "GET",
            "/v1/library",
            false,
            None,
            &[("Authorization", "Bearer incorrect")]
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        f.call("GET", "/healthz", false, None, &[]).await.0,
        StatusCode::OK
    );
}

#[tokio::test]
async fn streaming_ranges_head_and_download() {
    let f = Fixture::new().await;
    let id = f.id("audio").await;
    let ticket = f.ticket(&id).await;
    for (range, expected, content_range) in [
        ("bytes=2-5", "2345", "bytes 2-5/10"),
        ("bytes=-3", "789", "bytes 7-9/10"),
        ("bytes=8-", "89", "bytes 8-9/10"),
        ("bytes=8-100", "89", "bytes 8-9/10"),
    ] {
        let (status, headers, body) = f
            .call("GET", &ticket, false, None, &[("Range", range)])
            .await;
        assert_eq!(status, StatusCode::PARTIAL_CONTENT);
        assert_eq!(body, expected.as_bytes());
        assert_eq!(headers["content-range"], content_range);
        assert_eq!(headers["content-length"], expected.len().to_string());
        assert_eq!(headers["accept-ranges"], "bytes");
        assert_eq!(headers["content-type"], "audio/mpeg");
    }
    let (status, headers, body) = f
        .call("HEAD", &ticket, false, None, &[("Range", "bytes=2-3")])
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.is_empty());
    assert_eq!(headers["content-length"], "10");
    let (_, _, body) = f
        .call(
            "GET",
            &ticket,
            false,
            None,
            &[("Range", "bytes=2-3"), ("If-Range", "unknown")],
        )
        .await;
    assert_eq!(body, b"0123456789");
    // Resuming a download: the validator from the first response keeps the range valid.
    let (_, headers, _) = f.call("GET", &ticket, false, None, &[]).await;
    let etag = headers["etag"].to_str().unwrap().to_owned();
    assert!(etag.starts_with('"') && etag.ends_with('"') && !etag.starts_with("W/"));
    let (status, _, body) = f
        .call(
            "GET",
            &ticket,
            false,
            None,
            &[("Range", "bytes=2-3"), ("If-Range", &etag)],
        )
        .await;
    assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(body, b"23");
    for range in ["bytes=10-", "bytes=-0", "bytes=0-1,4-5"] {
        let (status, headers, _) = f
            .call("GET", &ticket, false, None, &[("Range", range)])
            .await;
        assert_eq!(status, StatusCode::RANGE_NOT_SATISFIABLE);
        assert_eq!(headers["content-range"], "bytes */10");
    }
    let (status, headers, body) = f
        .call("GET", &format!("/v1/files/{id}/download"), true, None, &[])
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, b"0123456789");
    assert!(
        headers["content-disposition"]
            .to_str()
            .unwrap()
            .starts_with("attachment;")
    );
}

#[tokio::test]
async fn tickets_reject_expiry_tampering_and_wrong_file() {
    let f = Fixture::new().await;
    let audio = f.id("audio").await;
    let video = f.id("video").await;
    let ticket = f.ticket(&audio).await;
    let tampered = ticket.replace(&audio, &video);
    assert_eq!(
        f.call("GET", &tampered, false, None, &[]).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        f.call("GET", &(ticket.clone() + "0"), false, None, &[])
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    let expires = miniply_server::catalog::now() - 1;
    let mut mac = Hmac::<Sha256>::new_from_slice(&Sha256::digest(TOKEN)).unwrap();
    mac.update(format!("miniply-stream-v1\n{audio}\n{expires}").as_bytes());
    let signature = hex::encode(mac.finalize().into_bytes());
    assert_eq!(
        f.call(
            "GET",
            &format!("/stream/{audio}?expires={expires}&signature={signature}"),
            false,
            None,
            &[]
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    // Rotating the master token immediately revokes existing playback tickets.
    let new_state = AppState::new(
        f.root.clone(),
        "rotated-0123456789-abcdefghijklmnopqrstuvwxyz",
        f.database.clone(),
    )
    .await
    .unwrap();
    assert_eq!(
        call(&router(new_state), "GET", &ticket, false, None, &[])
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
}

#[cfg(unix)]
#[tokio::test]
async fn symlinks_cannot_escape_even_after_indexing() {
    use std::os::unix::fs::symlink;
    let f = Fixture::new().await;
    let outside = f._temp.path().join("private.mp3");
    std::fs::write(&outside, b"private-secret").unwrap();
    symlink(&outside, f.root.join("link.mp3")).unwrap();
    f.state.rescan().await.unwrap();
    let (_, _, body) = f
        .call("GET", "/v1/library?search=link", true, None, &[])
        .await;
    assert_eq!(serde_json::from_slice::<Value>(&body).unwrap()["total"], 0);
    let id = f.id("audio").await;
    let ticket = f.ticket(&id).await;
    std::fs::remove_file(f.root.join("Album/song.mp3")).unwrap();
    symlink(&outside, f.root.join("Album/song.mp3")).unwrap();
    let (status, _, body) = f.call("GET", &ticket, false, None, &[]).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(!String::from_utf8_lossy(&body).contains("private-secret"));
    std::fs::remove_file(f.root.join("Album/song.mp3")).unwrap();
    std::fs::remove_dir(f.root.join("Album")).unwrap();
    symlink(f._temp.path(), f.root.join("Album")).unwrap();
    assert_eq!(
        f.call("GET", &ticket, false, None, &[]).await.0,
        StatusCode::NOT_FOUND
    );
}

#[cfg(unix)]
#[tokio::test]
async fn replacing_indexed_files_with_a_fifo_does_not_block_streaming() {
    use std::{ffi::CString, os::unix::ffi::OsStrExt, os::unix::fs::OpenOptionsExt};

    let f = Fixture::new().await;
    let id = f.id("audio").await;
    let ticket = f.ticket(&id).await;
    let path = f.root.join("Album/song.mp3");
    std::fs::remove_file(&path).unwrap();
    let c_path = CString::new(path.as_os_str().as_bytes()).unwrap();
    // SAFETY: c_path is a live, NUL-terminated path; mkfifo retains no pointer.
    assert_eq!(unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) }, 0);

    for (method, uri) in [
        ("GET", ticket.clone()),
        ("HEAD", ticket),
        ("GET", format!("/v1/files/{id}/download")),
    ] {
        let result = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            f.call(method, &uri, true, None, &[]),
        )
        .await;
        if result.is_err() {
            // Unblock a regressed blocking open so the test runtime can shut down.
            let _ = std::fs::OpenOptions::new()
                .write(true)
                .custom_flags(libc::O_NONBLOCK)
                .open(&path);
        }
        assert_eq!(
            result
                .expect("opening a replaced media file must not wait for a FIFO writer")
                .0,
            StatusCode::NOT_FOUND,
        );
    }
}

#[tokio::test]
async fn zero_byte_files() {
    let f = Fixture::new().await;
    let id = f.id("file").await;
    let ticket = f.ticket(&id).await;
    let (status, headers, body) = f.call("GET", &ticket, false, None, &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["content-length"], "0");
    assert!(body.is_empty());
    assert_eq!(
        f.call("GET", &ticket, false, None, &[("Range", "bytes=0-")])
            .await
            .0,
        StatusCode::RANGE_NOT_SATISFIABLE
    );
}

#[tokio::test]
async fn adaptive_copies_are_served_only_with_a_valid_ticket() {
    use std::os::unix::fs::MetadataExt;
    let f = Fixture::new().await;
    let id = f.id("video").await;
    let source = std::fs::metadata(f.root.join("clip.mp4")).unwrap();
    let copy = f.root.join(".miniply-hls").join(&id);
    std::fs::create_dir_all(copy.join("v0")).unwrap();
    std::fs::write(copy.join("master.m3u8"), b"#EXTM3U\n").unwrap();
    std::fs::write(copy.join("v0/index.m3u8"), b"#EXTM3U\n").unwrap();
    std::fs::write(copy.join("v0/seg00000.ts"), b"segment").unwrap();
    std::fs::write(copy.join("v0/other.bin"), b"nope").unwrap();
    let nanos = source.mtime() as u128 * 1_000_000_000 + source.mtime_nsec() as u128;
    let write_manifest =
        |bytes: u64| {
            std::fs::write(
            copy.join("manifest.json"),
            json!({"version": 1, "revision": 1, "source_path": "clip.mp4", "source_bytes": bytes,
                   "source_modified_ns": 0})
                .to_string()
                .replace("\"source_modified_ns\":0", &format!("\"source_modified_ns\":{nanos}")),
        )
        .unwrap();
        };
    let ticket = |f: &Fixture, id: String| {
        let app = f.app.clone();
        async move {
            let (_, _, body) = call(
                &app,
                "POST",
                &format!("/v1/media/{id}/ticket"),
                true,
                None,
                &[],
            )
            .await;
            serde_json::from_slice::<Value>(&body).unwrap()
        }
    };
    // A manifest of another file version counts as no copy.
    write_manifest(9);
    assert_eq!(
        f.call("POST", "/v1/scan", true, None, &[]).await.0,
        StatusCode::NO_CONTENT
    );
    assert!(ticket(&f, id.clone()).await.get("hls_path").is_none());
    write_manifest(10);
    assert_eq!(
        f.call("POST", "/v1/scan", true, None, &[]).await.0,
        StatusCode::NO_CONTENT
    );
    let (_, _, body) = f
        .call("GET", "/v1/library?kind=video", true, None, &[])
        .await;
    let page: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(page["items"][0]["hls"], true);
    assert_eq!(page["total"], 1, "the copy must not appear in the library");

    let ticketed = ticket(&f, id.clone()).await;
    let master = ticketed["hls_path"].as_str().unwrap().to_owned();
    let (status, headers, body) = f.call("GET", &master, false, None, &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["content-type"], "application/vnd.apple.mpegurl");
    assert_eq!(body, b"#EXTM3U\n");
    let base = master.strip_suffix("master.m3u8").unwrap();
    let (status, headers, body) = f
        .call("GET", &format!("{base}v0/seg00000.ts"), false, None, &[])
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["content-type"], "video/mp2t");
    assert_eq!(body, b"segment");
    for name in [
        "manifest.json",
        "v0/other.bin",
        "..%2F..%2Fclip.mp4",
        "v0/../../manifest.json",
    ] {
        let (status, _, _) = f
            .call("GET", &format!("{base}{name}"), false, None, &[])
            .await;
        assert_ne!(status, StatusCode::OK, "{name}");
    }
    // Tampered or expired tickets get nothing.
    let mut parts: Vec<&str> = master.split('/').collect();
    let signature = parts[5].to_owned();
    let other = if signature.starts_with('0') { "1" } else { "0" }.to_owned() + &signature[1..];
    parts[5] = &other;
    assert_eq!(
        f.call("GET", &parts.join("/"), false, None, &[]).await.0,
        StatusCode::UNAUTHORIZED
    );
    parts[5] = &signature;
    parts[4] = "1";
    assert_eq!(
        f.call("GET", &parts.join("/"), false, None, &[]).await.0,
        StatusCode::UNAUTHORIZED
    );
    // The signature of one video opens no other.
    let song = f.id("audio").await;
    let foreign = master.replace(&id, &song);
    assert_eq!(
        f.call("GET", &foreign, false, None, &[]).await.0,
        StatusCode::UNAUTHORIZED
    );
}
