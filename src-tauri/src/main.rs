mod client;
mod compatibility;
mod display;
mod network;
mod service;
mod streaming;

use std::sync::Arc;

use compatibility::CompatibilityCheck;
use display::VirtualDisplayRequest;
use network::NetworkInterface;
use serde::Deserialize;
use service::{PeerSession, SessionInfo, SessionManager, ViewerRequest};
use tauri::State;

#[derive(Clone)]
struct MonitorState {
    sessions: Arc<SessionManager>,
}

#[derive(Debug, Deserialize)]
struct SessionRequest {
    interface_name: Option<String>,
    resolution: VirtualDisplayRequest,
    codec: String,
}

#[tauri::command]
async fn list_network_interfaces() -> Result<Vec<NetworkInterface>, String> {
    network::list_network_interfaces().map_err(|err| err.to_string())
}

#[tauri::command]
async fn run_compatibility_check() -> Result<CompatibilityCheck, String> {
    compatibility::run_compatibility_check().await
}

#[tauri::command]
async fn start_session(
    request: SessionRequest,
    state: State<'_, MonitorState>,
) -> Result<SessionInfo, String> {
    let check = compatibility::run_compatibility_check().await?;
    if !check.capture_available {
        let warning_summary = if check.warnings.is_empty() {
            "Compatibility checks did not report additional details.".to_string()
        } else {
            check.warnings.join(" ")
        };
        return Err(format!(
            "Cannot start session because capture is not ready. {warning_summary}"
        ));
    }

    let codec = streaming::Codec::parse(&request.codec)?;
    let peer_session = PeerSession::new(request.resolution, codec).await?;
    state
        .sessions
        .start(request.interface_name.as_deref(), peer_session)
        .await
}

#[tauri::command]
async fn stop_session(state: State<'_, MonitorState>) -> Result<(), String> {
    state.sessions.stop().await;
    Ok(())
}

#[tauri::command]
async fn list_viewer_requests(
    state: State<'_, MonitorState>,
) -> Result<Vec<ViewerRequest>, String> {
    Ok(state.sessions.viewer_requests().await)
}

#[tauri::command]
async fn approve_viewer(viewer_id: String, state: State<'_, MonitorState>) -> Result<(), String> {
    state.sessions.approve_viewer(&viewer_id).await
}

#[tauri::command]
async fn deny_viewer(viewer_id: String, state: State<'_, MonitorState>) -> Result<(), String> {
    state.sessions.deny_viewer(&viewer_id).await
}

fn main() {
    let state = MonitorState {
        sessions: Arc::new(SessionManager::default()),
    };

    tauri::Builder::default()
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            list_network_interfaces,
            run_compatibility_check,
            start_session,
            stop_session,
            list_viewer_requests,
            approve_viewer,
            deny_viewer
        ])
        .run(tauri::generate_context!())
        .expect("failed to run Virtual Screen");
}
