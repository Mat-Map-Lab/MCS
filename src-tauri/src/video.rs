//! The Video panel's commands (mcs-video receives; the WebView decodes), and `mcsvideo://`, which
//! gives a `<video>` element the parts of a video file it asks for.

use std::sync::Arc;

use mcs_video::{VideoSource, Videos};
use tauri::State;
use tauri::http::{Response as HttpResponse, StatusCode, header};
use tauri::ipc::Response;

/// The open streams (managed state).
#[derive(Default)]
pub(crate) struct VideoApp(pub Arc<Videos>);

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

/// Start receiving a stream; its number. How it goes is in what `video_take` brings.
#[tauri::command]
pub async fn video_open(videos: State<'_, VideoApp>, source: VideoSource) -> Result<u32, String> {
    Ok(videos.0.open(source))
}

/// What arrived since the last call (records: `mcs_video`'s session.rs); waits up to a second.
#[tauri::command]
pub async fn video_take(videos: State<'_, VideoApp>, id: u32) -> Result<Response, String> {
    Ok(Response::new(videos.0.take(id).await?))
}

#[tauri::command]
pub async fn video_close(videos: State<'_, VideoApp>, id: u32) -> Result<(), String> {
    videos.0.close(id);
    Ok(())
}

/// A playlist or a piece of an HLS stream (bytes `first` to `last`, both included), after its
/// head (`Fetched::into_bytes`).
#[tauri::command]
pub async fn video_fetch(videos: State<'_, VideoApp>, id: u32, url: String, first: Option<u32>, last: Option<u32>) -> Result<Response, String> {
    let videos = videos.0.clone();
    let fetched = blocking(move || videos.fetch(id, &url, first.map(u64::from), last.map(u64::from))).await?;
    Ok(Response::new(fetched.into_bytes()))
}

/// The server's answer (SDP) to a WebRTC offer.
#[tauri::command]
pub async fn video_whep(videos: State<'_, VideoApp>, id: u32, offer: String) -> Result<String, String> {
    let videos = videos.0.clone();
    blocking(move || videos.whep(id, &offer)).await
}

/// `mcsvideo://localhost/<stream>` (on Windows: `http://mcsvideo.localhost/<stream>`).
pub(crate) fn file_response(videos: &Videos, path: &str, range: Option<&str>) -> HttpResponse<Vec<u8>> {
    let part = path
        .trim_matches('/')
        .parse()
        .map_err(|_| "no such stream".to_string())
        .and_then(|id| videos.file_part(id, range));
    let response = match part {
        Ok(p) => HttpResponse::builder()
            .status(StatusCode::PARTIAL_CONTENT)
            .header(header::CONTENT_TYPE, p.content_type)
            .header(header::CONTENT_RANGE, p.content_range)
            .header(header::ACCEPT_RANGES, "bytes")
            .header(header::CACHE_CONTROL, "no-store")
            .body(p.bytes),
        Err(e) => {
            log::debug!("video file: {e}");
            HttpResponse::builder().status(StatusCode::NOT_FOUND).body(Vec::new())
        }
    };
    response.unwrap_or_else(|_| HttpResponse::new(Vec::new()))
}
