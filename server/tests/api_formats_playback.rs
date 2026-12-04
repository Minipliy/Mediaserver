//! Media formats and prepared playback copies.
mod common;
use common::*;

#[tokio::test]
async fn additional_media_formats_keep_their_kind_mime_and_byte_ranges() {
    let f = Fixture::new().await;
    let formats = [
        ("camera.MoV", "video", "video/quicktime"),
        ("legacy.MPEG", "video", "video/mpeg"),
        ("movie.MpG", "video", "video/mpeg"),
        ("camera.M2TS", "video", "video/vnd.dlna.mpeg-tts"),
        ("camera.MTS", "video", "video/vnd.dlna.mpeg-tts"),
        ("recording.TS", "video", "video/mp2t"),
        ("clip.OGV", "video", "video/ogg"),
        ("phone.3GP", "video", "video/3gpp"),
        ("phone.3G2", "video", "video/3gpp2"),
        ("windows.WMV", "video", "video/x-ms-wmv"),
        ("lossless.FLAC", "audio", "audio/flac"),
        ("recording.WAV", "audio", "audio/wav"),
        ("song.OGG", "audio", "audio/ogg"),
        ("recording.AIFC", "audio", "audio/aiff"),
        ("audiobook.M4B", "audio", "audio/mp4"),
        ("song.OGA", "audio", "audio/ogg"),
        ("lossless.APE", "audio", "audio/x-ape"),
        ("windows.WMA", "audio", "audio/x-ms-wma"),
        ("lossless.WV", "audio", "audio/wavpack"),
        ("surround.EAC3", "audio", "audio/eac3"),
        ("surround.DTS", "audio", "audio/vnd.dts"),
        ("voice.AMR", "audio", "audio/amr"),
        ("legacy.AU", "audio", "audio/basic"),
        ("legacy.SND", "audio", "audio/basic"),
    ];
    // The fixtures intentionally test transport and classification, not codec
    // support: an extension cannot establish whether AVPlayer can decode it.
    for (name, _, _) in formats {
        std::fs::write(f.root.join(name), b"0123456789").unwrap();
    }
    f.state.rescan().await.unwrap();
    let (status, _, body) = f
        .call("GET", "/v1/library?limit=500", true, None, &[])
        .await;
    assert_eq!(status, StatusCode::OK);
    let page: Value = serde_json::from_slice(&body).unwrap();
    for (name, kind, mime) in formats {
        let media = page["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["name"] == name)
            .unwrap_or_else(|| panic!("{name} was not indexed"));
        assert_eq!(media["kind"], kind, "{name}");
        let id = media["id"].as_str().unwrap();
        let ticket = f.ticket(id).await;
        let (status, headers, body) = f
            .call("GET", &ticket, false, None, &[("Range", "bytes=2-5")])
            .await;
        assert_eq!(status, StatusCode::PARTIAL_CONTENT, "{name}");
        assert_eq!(headers["content-type"], mime, "{name}");
        assert_eq!(headers["content-range"], "bytes 2-5/10", "{name}");
        assert_eq!(headers["content-length"], "4", "{name}");
        assert_eq!(headers["accept-ranges"], "bytes", "{name}");
        assert!(!headers.contains_key("content-disposition"), "{name}");
        assert_eq!(body, b"2345", "{name}");

        let (status, headers, body) = f.call("HEAD", &ticket, false, None, &[]).await;
        assert_eq!(status, StatusCode::OK, "{name}");
        assert_eq!(headers["content-type"], mime, "{name}");
        assert_eq!(headers["content-length"], "10", "{name}");
        assert!(body.is_empty(), "{name}");

        let (status, headers, body) = f
            .call(
                "GET",
                &format!("/v1/files/{id}/download"),
                true,
                None,
                &[("Range", "bytes=-3")],
            )
            .await;
        assert_eq!(status, StatusCode::PARTIAL_CONTENT, "{name}");
        assert_eq!(headers["content-type"], mime, "{name}");
        assert_eq!(headers["content-range"], "bytes 7-9/10", "{name}");
        assert!(
            headers["content-disposition"]
                .to_str()
                .unwrap()
                .starts_with("attachment;"),
            "{name}"
        );
        assert_eq!(body, b"789", "{name}");
    }
}

#[tokio::test]
async fn playlists_stay_files_instead_of_becoming_playable_media() {
    let f = Fixture::new().await;
    for name in ["Playlist.M3U", "Playlist.m3u8", "Playlist.pls"] {
        std::fs::write(f.root.join(name), b"#EXTM3U\nsong.mp3\n").unwrap();
    }
    f.state.rescan().await.unwrap();
    let (_, _, body) = f
        .call("GET", "/v1/library?search=Playlist", true, None, &[])
        .await;
    let page: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(page["total"], 3);
    for media in page["items"].as_array().unwrap() {
        assert_eq!(media["kind"], "file");
        let ticket = f.ticket(media["id"].as_str().unwrap()).await;
        let (status, headers, body) = f.call("GET", &ticket, false, None, &[]).await;
        assert_eq!(status, StatusCode::OK);
        assert!(headers.contains_key("content-disposition"));
        assert_eq!(body, b"#EXTM3U\nsong.mp3\n");
    }
    for kind in ["audio", "video"] {
        let (_, _, body) = f
            .call(
                "GET",
                &format!("/v1/library?kind={kind}&search=Playlist"),
                true,
                None,
                &[],
            )
            .await;
        assert_eq!(serde_json::from_slice::<Value>(&body).unwrap()["total"], 0);
    }
}

#[tokio::test]
async fn prepared_playback_is_selected_without_duplicating_original_media() {
    let f = Fixture::new().await;
    std::fs::rename(f.root.join("clip.mp4"), f.root.join("clip.MoV")).unwrap();
    f.state.rescan().await.unwrap();
    for (path, filename, extension, mime, original_mime, prepared, original) in [
        (
            "clip.MoV",
            "playback.mp4",
            "mp4",
            "video/mp4",
            "video/quicktime",
            b"PREPARED-VIDEO".as_slice(),
            b"abcdefghij".as_slice(),
        ),
        (
            "Album/song.mp3",
            "playback.m4a",
            "m4a",
            "audio/mp4",
            "audio/mpeg",
            b"PREPARED-AUDIO!".as_slice(),
            b"0123456789".as_slice(),
        ),
    ] {
        assert!(f.media(path).await.get("playback").is_none());
        f.prepare(path, filename, prepared);
        // The source has not changed, so this also covers the cached-tag path.
        f.state.rescan().await.unwrap();
        let media = f.media(path).await;
        assert_eq!(media["playback"]["file_extension"], extension);
        assert_eq!(media["playback"]["bytes"], prepared.len());
        assert!(media.get("playback_path").is_none());
        let id = media["id"].as_str().unwrap();
        let ticket = f.ticket(id).await;
        let (status, headers, body) = f
            .call("GET", &ticket, false, None, &[("Range", "bytes=2-5")])
            .await;
        assert_eq!(status, StatusCode::PARTIAL_CONTENT);
        assert_eq!(headers["content-type"], mime);
        assert_eq!(
            headers["content-range"],
            format!("bytes 2-5/{}", prepared.len())
        );
        assert_eq!(headers["content-length"], "4");
        assert_eq!(body, &prepared[2..6]);
        let (status, headers, body) = f.call("HEAD", &ticket, false, None, &[]).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers["content-length"], prepared.len().to_string());
        assert_eq!(headers["content-type"], mime);
        assert!(body.is_empty());

        let download = format!("/v1/files/{id}/download");
        let (status, headers, body) = f.call("GET", &download, true, None, &[]).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers["content-type"], original_mime);
        assert_eq!(body, original);
        let (status, headers, body) = f
            .call(
                "GET",
                &format!("{download}?playback=true"),
                true,
                None,
                &[("Range", "bytes=-3")],
            )
            .await;
        assert_eq!(status, StatusCode::PARTIAL_CONTENT);
        assert_eq!(headers["content-type"], mime);
        assert_eq!(body, &prepared[prepared.len() - 3..]);
        assert!(
            headers["content-disposition"]
                .to_str()
                .unwrap()
                .ends_with(&format!("%2E{extension}"))
        );
    }
    let (_, _, body) = f.call("GET", "/v1/library", true, None, &[]).await;
    assert_eq!(serde_json::from_slice::<Value>(&body).unwrap()["total"], 3);
    let (_, _, body) = f.call("GET", "/v1/files", true, None, &[]).await;
    let directory: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(directory["directories"], json!(["Album", "Empty"]));
    let (_, _, body) = f.call("GET", "/v1/storage", true, None, &[]).await;
    let storage: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(storage["file_count"], 3);
    assert_eq!(storage["indexed_bytes"], 20);
}

#[tokio::test]
async fn obsolete_or_malformed_playback_manifests_fall_back_to_the_original() {
    let f = Fixture::new().await;
    let path = "clip.mp4";
    let (directory, valid) = f.prepare(path, "playback.mp4", b"PREPARED-VIDEO");
    f.state.rescan().await.unwrap();
    let id = f.media(path).await["id"].as_str().unwrap().to_owned();
    let ticket = f.ticket(&id).await;
    for (field, bad_value) in [
        ("version", json!(2)),
        ("source_path", json!("different.mp4")),
        ("source_bytes", json!(11)),
        ("source_modified_ns", json!(0)),
        ("filename", json!("../escape.mp4")),
        ("filename", json!("playback.m4a")),
        ("bytes", json!(999)),
        ("bytes", json!(0)),
    ] {
        let mut invalid = valid.clone();
        invalid[field] = bad_value;
        std::fs::write(directory.join("manifest.json"), invalid.to_string()).unwrap();
        // Streaming revalidates even before a rescan removes stale metadata.
        let (status, _, body) = f.call("GET", &ticket, false, None, &[]).await;
        assert_eq!(status, StatusCode::OK, "{field}");
        assert_eq!(body, b"abcdefghij", "{field}");
        f.state.rescan().await.unwrap();
        assert!(f.media(path).await.get("playback").is_none(), "{field}");
    }
    for invalid in [b"not JSON".as_slice(), &vec![b' '; 64 * 1024 + 1]] {
        std::fs::write(directory.join("manifest.json"), invalid).unwrap();
        f.state.rescan().await.unwrap();
        assert!(f.media(path).await.get("playback").is_none());
    }
    std::fs::write(directory.join("manifest.json"), valid.to_string()).unwrap();
    f.state.rescan().await.unwrap();
    assert!(f.media(path).await.get("playback").is_some());
    let source = std::fs::File::open(f.root.join(path)).unwrap();
    let changed_time =
        source.metadata().unwrap().modified().unwrap() + std::time::Duration::from_secs(1);
    source
        .set_times(std::fs::FileTimes::new().set_modified(changed_time))
        .unwrap();
    let (_, _, body) = f.call("GET", &ticket, false, None, &[]).await;
    assert_eq!(body, b"abcdefghij");
    f.state.rescan().await.unwrap();
    assert!(f.media(path).await.get("playback").is_none());
    let (_, headers, body) = f
        .call(
            "GET",
            &format!("/v1/files/{id}/download?playback=true"),
            true,
            None,
            &[],
        )
        .await;
    assert_eq!(headers["content-length"], "10");
    assert_eq!(body, b"abcdefghij");
}

#[tokio::test]
async fn deleting_prepared_files_removes_the_variant_on_the_next_scan() {
    let f = Fixture::new().await;
    let (directory, _) = f.prepare("Album/song.mp3", "playback.m4a", b"PREPARED-AUDIO");
    f.state.rescan().await.unwrap();
    let media = f.media("Album/song.mp3").await;
    assert!(media.get("playback").is_some());
    let id = media["id"].as_str().unwrap();
    let ticket = f.ticket(id).await;
    std::fs::remove_file(directory.join("playback.m4a")).unwrap();
    let (status, headers, body) = f.call("GET", &ticket, false, None, &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["content-type"], "audio/mpeg");
    assert_eq!(body, b"0123456789");
    f.state.rescan().await.unwrap();
    assert!(f.media("Album/song.mp3").await.get("playback").is_none());
    let (status, headers, body) = f
        .call(
            "GET",
            &format!("/v1/files/{id}/download?playback=true"),
            true,
            None,
            &[],
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["content-type"], "audio/mpeg");
    assert_eq!(body, b"0123456789");
}

#[cfg(unix)]
#[tokio::test]
async fn prepared_cache_fifos_cannot_block_scans_or_playback() {
    use std::{ffi::CString, os::unix::ffi::OsStrExt, os::unix::fs::OpenOptionsExt};
    for name in ["manifest.json", "playback.mp4"] {
        let f = Fixture::new().await;
        let (directory, _) = f.prepare("clip.mp4", "playback.mp4", b"PREPARED-VIDEO");
        f.state.rescan().await.unwrap();
        let ticket = f.ticket(&f.id("video").await).await;
        let path = directory.join(name);
        std::fs::remove_file(&path).unwrap();
        let c_path = CString::new(path.as_os_str().as_bytes()).unwrap();
        // SAFETY: c_path is NUL-terminated and lives through mkfifo.
        assert_eq!(unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) }, 0);
        let response = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            f.call("GET", &ticket, false, None, &[]),
        )
        .await;
        if response.is_err() {
            let _ = std::fs::OpenOptions::new()
                .write(true)
                .custom_flags(libc::O_NONBLOCK)
                .open(&path);
        }
        let (status, _, body) = response.expect("cache FIFO must not block streaming");
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, b"abcdefghij");
        let scan = tokio::time::timeout(std::time::Duration::from_secs(2), f.state.rescan()).await;
        if scan.is_err() {
            let _ = std::fs::OpenOptions::new()
                .write(true)
                .custom_flags(libc::O_NONBLOCK)
                .open(&path);
        }
        scan.expect("cache FIFO must not block scanning").unwrap();
        assert!(f.media("clip.mp4").await.get("playback").is_none());
    }
}

#[cfg(unix)]
#[tokio::test]
async fn prepared_cache_symlinks_are_rejected_before_and_after_indexing() {
    use std::os::unix::fs::symlink;
    for component in ["manifest", "target", "folder", "cache"] {
        let f = Fixture::new().await;
        let (directory, _) = f.prepare("clip.mp4", "playback.mp4", b"PREPARED-VIDEO");
        f.state.rescan().await.unwrap();
        let id = f.media("clip.mp4").await["id"].as_str().unwrap().to_owned();
        assert!(f.media("clip.mp4").await.get("playback").is_some());
        let ticket = f.ticket(&id).await;
        match component {
            "manifest" | "target" => {
                let name = if component == "manifest" {
                    "manifest.json"
                } else {
                    "playback.mp4"
                };
                let outside = f._temp.path().join(name);
                std::fs::rename(directory.join(name), &outside).unwrap();
                symlink(outside, directory.join(name)).unwrap();
            }
            "folder" => {
                let outside = f._temp.path().join("prepared-folder");
                std::fs::rename(&directory, &outside).unwrap();
                symlink(outside, &directory).unwrap();
            }
            "cache" => {
                let cache = f.root.join(".miniply-playback");
                let outside = f._temp.path().join("prepared-cache");
                std::fs::rename(&cache, &outside).unwrap();
                symlink(outside, cache).unwrap();
            }
            _ => unreachable!(),
        }
        for uri in [&ticket, &format!("/v1/files/{id}/download?playback=true")] {
            let (status, headers, body) = f.call("GET", uri, true, None, &[]).await;
            assert_eq!(status, StatusCode::OK, "{component}");
            assert_eq!(headers["content-length"], "10", "{component}");
            assert_eq!(body, b"abcdefghij", "{component}");
        }
        f.state.rescan().await.unwrap();
        assert!(
            f.media("clip.mp4").await.get("playback").is_none(),
            "{component}"
        );
    }
    // Also reject links that stay within the media root, rather than relying
    // solely on the capability's protection against escaping that root.
    let f = Fixture::new().await;
    let (directory, _) = f.prepare("clip.mp4", "playback.mp4", b"PREPARED-VIDEO");
    let inside = f.root.join("inside.mp4");
    std::fs::rename(directory.join("playback.mp4"), &inside).unwrap();
    symlink(inside, directory.join("playback.mp4")).unwrap();
    f.state.rescan().await.unwrap();
    assert!(f.media("clip.mp4").await.get("playback").is_none());
}
