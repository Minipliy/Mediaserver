//! Shared fixture and helpers for the API integration tests.
// Each test file is its own crate and uses only part of this module.
#![allow(dead_code, unused_imports)]

pub use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
pub use hmac::{Hmac, Mac};
pub use miniply_server::{AppState, router};
pub use serde_json::{Value, json};
pub use sha2::{Digest, Sha256};
pub use tempfile::TempDir;
pub use tower::ServiceExt;

pub const TOKEN: &str = "test-only-0123456789-abcdefghijklmnopqrstuvwxyz";

pub struct Fixture {
    pub _temp: TempDir,
    pub state: AppState,
    pub app: Router,
    pub root: std::path::PathBuf,
    pub database: std::path::PathBuf,
}
impl Fixture {
    pub async fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("media");
        let database = temp.path().join("state.sqlite");
        std::fs::create_dir_all(root.join("Album")).unwrap();
        std::fs::create_dir(root.join("Empty")).unwrap();
        std::fs::write(root.join("Album/song.mp3"), b"0123456789").unwrap();
        std::fs::write(root.join("clip.mp4"), b"abcdefghij").unwrap();
        std::fs::write(root.join("empty.txt"), []).unwrap();
        std::fs::write(root.join(".secret"), b"hidden").unwrap();
        let state = AppState::new(root.clone(), TOKEN, database.clone())
            .await
            .unwrap();
        Self {
            app: router(state.clone()),
            state,
            root,
            database,
            _temp: temp,
        }
    }
    pub async fn call(
        &self,
        method: &str,
        uri: &str,
        authenticated: bool,
        body: Option<Value>,
        headers: &[(&str, &str)],
    ) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
        call(&self.app, method, uri, authenticated, body, headers).await
    }
    pub async fn id(&self, kind: &str) -> String {
        let (_, _, body) = self
            .call("GET", &format!("/v1/library?kind={kind}"), true, None, &[])
            .await;
        let page: Value = serde_json::from_slice(&body).unwrap();
        page["items"][0]["id"].as_str().unwrap().to_owned()
    }
    pub async fn ticket(&self, id: &str) -> String {
        let (status, _, body) = self
            .call("POST", &format!("/v1/media/{id}/ticket"), true, None, &[])
            .await;
        assert_eq!(status, StatusCode::OK);
        serde_json::from_slice::<Value>(&body).unwrap()["path"]
            .as_str()
            .unwrap()
            .to_owned()
    }
    pub async fn media(&self, path: &str) -> Value {
        let (_, _, body) = self
            .call("GET", "/v1/library?limit=500", true, None, &[])
            .await;
        let page: Value = serde_json::from_slice(&body).unwrap();
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["path"] == path)
            .unwrap_or_else(|| panic!("{path} was not indexed"))
            .clone()
    }
    pub fn prepare(&self, path: &str, filename: &str, data: &[u8]) -> (std::path::PathBuf, Value) {
        let id = hex::encode(Sha256::digest(path.as_bytes()));
        let directory = self.root.join(".miniply-playback").join(id);
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join(filename), data).unwrap();
        let metadata = std::fs::metadata(self.root.join(path)).unwrap();
        let modified_ns = metadata
            .modified()
            .unwrap()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let manifest = json!({
            "version": 1,
            "source_path": path,
            "source_bytes": metadata.len(),
            "source_modified_ns": modified_ns,
            "filename": filename,
            "bytes": data.len(),
        });
        std::fs::write(directory.join("manifest.json"), manifest.to_string()).unwrap();
        (directory, manifest)
    }
}
pub async fn call(
    app: &Router,
    method: &str,
    uri: &str,
    authenticated: bool,
    body: Option<Value>,
    headers: &[(&str, &str)],
) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let mut builder = Request::builder().method(method).uri(uri);
    if authenticated {
        builder = builder.header("Authorization", format!("Bearer {TOKEN}"));
    }
    if body.is_some() {
        builder = builder.header("Content-Type", "application/json");
    }
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let response = app
        .clone()
        .oneshot(
            builder
                .body(Body::from(body.map(|b| b.to_string()).unwrap_or_default()))
                .unwrap(),
        )
        .await
        .unwrap();
    let (parts, body) = response.into_parts();
    (
        parts.status,
        parts.headers,
        to_bytes(body, 1024 * 1024).await.unwrap().to_vec(),
    )
}
