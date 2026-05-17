use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    process::Stdio,
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use axum::{
    body::{Body, Bytes},
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path, Query, State as AxumState,
    },
    http::{
        header::{CACHE_CONTROL, CONTENT_TYPE},
        StatusCode,
    },
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use rand::{distributions::Alphanumeric, Rng};
use serde::{Deserialize, Serialize};
use tokio::{
    io::AsyncReadExt,
    net::TcpListener,
    sync::{watch, Mutex},
    task::JoinHandle,
};

use crate::{
    client,
    display::{CaptureSource, VirtualDisplayRequest},
    network,
    streaming::{self, Codec, StreamingPlan},
};

const MJPEG_READ_BUFFER_BYTES: usize = 128 * 1024;
const TOKEN_TTL: Duration = Duration::from_secs(10 * 60);
const PREFERRED_SERVICE_PORT: u16 = 38207;

#[derive(Debug, Clone, Serialize)]
pub struct SessionInfo {
    pub token: String,
    pub url: String,
    pub bind_addr: IpAddr,
    pub port: u16,
    pub expires_at_epoch_ms: u128,
    pub codec: String,
    pub bitrate_kbps: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct ViewerRequest {
    pub viewer_id: String,
    pub user_agent: String,
    pub status: ViewerStatus,
    pub requested_at_epoch_ms: u128,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ViewerStatus {
    Pending,
    Approved,
    Denied,
}

#[derive(Debug, Clone)]
pub struct PeerSession {
    pub token: String,
    pub resolution: VirtualDisplayRequest,
    pub codec: Codec,
    pub capture_source: CaptureSource,
    pub expires_at: Instant,
    pub expires_at_epoch_ms: u128,
    pub streaming_plan: StreamingPlan,
}

impl PeerSession {
    pub async fn new(resolution: VirtualDisplayRequest, codec: Codec) -> Result<Self, String> {
        let prepared = crate::display::prepare_capture_source(&resolution).await?;
        Ok(Self::with_capture_source(
            resolution,
            codec,
            prepared.source,
        ))
    }

    fn with_capture_source(
        resolution: VirtualDisplayRequest,
        codec: Codec,
        capture_source: CaptureSource,
    ) -> Self {
        let token = generate_token();
        let expires_at = Instant::now() + TOKEN_TTL;
        let expires_at_epoch_ms = SystemTime::now()
            .checked_add(TOKEN_TTL)
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_millis())
            .unwrap_or_default();
        let streaming_plan = streaming::plan_pipeline(&capture_source, &resolution, codec);

        Self {
            token,
            resolution,
            codec,
            capture_source,
            expires_at,
            expires_at_epoch_ms,
            streaming_plan,
        }
    }

    pub fn is_expired(&self) -> bool {
        Instant::now() >= self.expires_at
    }
}

#[derive(Default)]
pub struct SessionManager {
    registry: Arc<SessionRegistry>,
    runtime: Mutex<Option<ServiceRuntime>>,
}

struct ServiceRuntime {
    handle: JoinHandle<()>,
    shutdown_tx: watch::Sender<bool>,
}

impl SessionManager {
    pub async fn start(
        &self,
        interface_name: Option<&str>,
        peer_session: PeerSession,
    ) -> Result<SessionInfo, String> {
        self.stop().await;

        let interfaces = network::list_network_interfaces()?;
        let bind_addr = network::select_bind_address(&interfaces, interface_name)?;
        let listener = bind_session_listener(bind_addr).await?;
        let port = listener
            .local_addr()
            .map_err(|err| format!("failed to read local server address: {err}"))?
            .port();

        let (shutdown_tx, _) = watch::channel(false);
        self.registry.set(peer_session.clone()).await;
        let app = router(AppState {
            registry: self.registry.clone(),
            shutdown_tx: shutdown_tx.clone(),
        });
        let handle = tokio::spawn(async move {
            if let Err(err) = axum::serve(listener, app).await {
                eprintln!("Virtual Screen local service stopped with error: {err}");
            }
        });

        let url = format!(
            "http://{}:{}/client",
            network::format_url_host(bind_addr),
            port
        );
        *self.runtime.lock().await = Some(ServiceRuntime {
            handle,
            shutdown_tx,
        });

        Ok(SessionInfo {
            token: peer_session.token,
            url,
            bind_addr,
            port,
            expires_at_epoch_ms: peer_session.expires_at_epoch_ms,
            codec: peer_session.codec.as_str().to_string(),
            bitrate_kbps: peer_session.streaming_plan.bitrate_kbps,
        })
    }

    pub async fn stop(&self) {
        if let Some(runtime) = self.runtime.lock().await.take() {
            let _ = runtime.shutdown_tx.send(true);
            runtime.handle.abort();
        }
        self.registry.clear().await;
    }

    pub async fn viewer_requests(&self) -> Vec<ViewerRequest> {
        self.registry.viewer_requests().await
    }

    pub async fn approve_viewer(&self, viewer_id: &str) -> Result<(), String> {
        self.registry
            .set_viewer_status(viewer_id, ViewerStatus::Approved)
            .await
    }

    pub async fn deny_viewer(&self, viewer_id: &str) -> Result<(), String> {
        self.registry
            .set_viewer_status(viewer_id, ViewerStatus::Denied)
            .await
    }
}

async fn bind_session_listener(bind_addr: IpAddr) -> Result<TcpListener, String> {
    match TcpListener::bind(SocketAddr::new(bind_addr, PREFERRED_SERVICE_PORT)).await {
        Ok(listener) => Ok(listener),
        Err(preferred_err) => TcpListener::bind(SocketAddr::new(bind_addr, 0))
            .await
            .map_err(|fallback_err| {
                format!(
                    "failed to bind local server on {bind_addr}:{PREFERRED_SERVICE_PORT} ({preferred_err}) or a random port ({fallback_err})"
                )
            }),
    }
}

#[derive(Default)]
struct SessionRegistry {
    active: Mutex<Option<PeerSession>>,
    viewers: Mutex<HashMap<String, ViewerRequest>>,
}

impl SessionRegistry {
    async fn set(&self, session: PeerSession) {
        *self.active.lock().await = Some(session);
    }

    async fn clear(&self) {
        *self.active.lock().await = None;
        self.viewers.lock().await.clear();
    }

    async fn get_valid(&self, token: &str) -> Option<PeerSession> {
        let active = self.active.lock().await;
        active
            .as_ref()
            .filter(|session| session.token == token && !session.is_expired())
            .cloned()
    }

    async fn get_active_valid(&self) -> Option<PeerSession> {
        let active = self.active.lock().await;
        active
            .as_ref()
            .filter(|session| !session.is_expired())
            .cloned()
    }

    async fn register_viewer(&self, viewer_id: String, user_agent: String) -> ViewerRequest {
        let mut viewers = self.viewers.lock().await;
        viewers
            .entry(viewer_id.clone())
            .or_insert_with(|| ViewerRequest {
                viewer_id,
                user_agent,
                status: ViewerStatus::Pending,
                requested_at_epoch_ms: current_epoch_ms(),
            })
            .clone()
    }

    async fn viewer_request(&self, viewer_id: &str) -> Option<ViewerRequest> {
        self.viewers.lock().await.get(viewer_id).cloned()
    }

    async fn viewer_requests(&self) -> Vec<ViewerRequest> {
        let mut requests: Vec<_> = self.viewers.lock().await.values().cloned().collect();
        requests.sort_by_key(|request| request.requested_at_epoch_ms);
        requests
    }

    async fn set_viewer_status(&self, viewer_id: &str, status: ViewerStatus) -> Result<(), String> {
        let mut viewers = self.viewers.lock().await;
        let Some(request) = viewers.get_mut(viewer_id) else {
            return Err("Viewer request was not found.".to_string());
        };
        request.status = status;
        Ok(())
    }

    async fn is_viewer_approved(&self, viewer_id: &str) -> bool {
        self.viewer_request(viewer_id)
            .await
            .is_some_and(|request| request.status == ViewerStatus::Approved)
    }
}

#[derive(Clone)]
struct AppState {
    registry: Arc<SessionRegistry>,
    shutdown_tx: watch::Sender<bool>,
}

fn router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/viewer/request", post(register_viewer_handler))
        .route("/viewer/:viewer_id/status", get(viewer_status_handler))
        .route("/client", get(client_handler))
        .route("/client/:token", get(token_client_handler))
        .route("/stream", get(stream_handler))
        .route("/stream/:token", get(token_stream_handler))
        .route("/signal", get(signal_handler))
        .route("/signal/:token", get(token_signal_handler))
        .with_state(state)
}

async fn register_viewer_handler(
    AxumState(state): AxumState<AppState>,
    Json(request): Json<RegisterViewerRequest>,
) -> Response {
    if state.registry.get_active_valid().await.is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }

    let viewer_id = request.viewer_id.trim();
    if viewer_id.is_empty() || viewer_id.len() > 128 {
        return (StatusCode::BAD_REQUEST, "invalid viewer id").into_response();
    }

    let viewer = state
        .registry
        .register_viewer(
            viewer_id.to_string(),
            request
                .user_agent
                .unwrap_or_else(|| "unknown viewer".to_string()),
        )
        .await;
    Json(viewer).into_response()
}

async fn viewer_status_handler(
    Path(viewer_id): Path<String>,
    AxumState(state): AxumState<AppState>,
) -> Response {
    if state.registry.get_active_valid().await.is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }

    match state.registry.viewer_request(&viewer_id).await {
        Some(request) => Json(request).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn health(AxumState(state): AxumState<AppState>) -> Json<HealthResponse> {
    let active = state.registry.active.lock().await;
    Json(HealthResponse {
        ok: true,
        active_session: active.as_ref().is_some_and(|session| !session.is_expired()),
    })
}

async fn client_handler(AxumState(state): AxumState<AppState>) -> Response {
    if state.registry.get_active_valid().await.is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }

    client_response()
}

async fn token_client_handler(
    Path(token): Path<String>,
    AxumState(state): AxumState<AppState>,
) -> Response {
    if state.registry.get_valid(&token).await.is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }

    client_response()
}

fn client_response() -> Response {
    Response::builder()
        .header(CACHE_CONTROL, "no-store")
        .header(CONTENT_TYPE, "text/html; charset=utf-8")
        .body(Body::from(client::client_html()))
        .unwrap_or_else(|err| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("failed to build client response: {err}"),
            )
                .into_response()
        })
}

async fn stream_handler(
    Query(query): Query<ViewerQuery>,
    AxumState(state): AxumState<AppState>,
) -> Response {
    if !state.registry.is_viewer_approved(&query.viewer_id).await {
        return StatusCode::FORBIDDEN.into_response();
    }

    let Some(session) = state.registry.get_active_valid().await else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    stream_response(session, state.shutdown_tx.subscribe())
}

async fn token_stream_handler(
    Path(token): Path<String>,
    Query(query): Query<ViewerQuery>,
    AxumState(state): AxumState<AppState>,
) -> Response {
    if !state.registry.is_viewer_approved(&query.viewer_id).await {
        return StatusCode::FORBIDDEN.into_response();
    }

    let Some(session) = state.registry.get_valid(&token).await else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    stream_response(session, state.shutdown_tx.subscribe())
}

fn stream_response(session: PeerSession, mut shutdown_rx: watch::Receiver<bool>) -> Response {
    let stream = async_stream::stream! {
        let mut command = match streaming::mjpeg_command(&session.capture_source, &session.resolution) {
            Ok(command) => command,
            Err(err) => {
            yield Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                err,
            ));
            return;
            }
        };

        command
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);

        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(err) => {
                yield Err(err);
                return;
            }
        };

        let Some(mut stdout) = child.stdout.take() else {
            let _ = child.kill().await;
            yield Err(std::io::Error::other("GStreamer stream did not expose stdout"));
            return;
        };

        let mut buffer = vec![0_u8; MJPEG_READ_BUFFER_BYTES];
        loop {
            tokio::select! {
                changed = shutdown_rx.changed() => {
                    if changed.is_ok() && *shutdown_rx.borrow() {
                        break;
                    }
                }
                read_result = stdout.read(&mut buffer) => {
                    match read_result {
                        Ok(0) => break,
                        Ok(bytes_read) => {
                            yield Ok::<Bytes, std::io::Error>(Bytes::copy_from_slice(&buffer[..bytes_read]));
                        }
                        Err(err) => {
                            yield Err(err);
                            break;
                        }
                    }
                }
            }
        }

        let _ = child.kill().await;
        let _ = child.wait().await;
    };

    Response::builder()
        .header(CONTENT_TYPE, "multipart/x-mixed-replace; boundary=frame")
        .header(CACHE_CONTROL, "no-store")
        .body(Body::from_stream(stream))
        .unwrap_or_else(|err| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("failed to build stream response: {err}"),
            )
                .into_response()
        })
}

async fn signal_handler(
    Query(query): Query<ViewerQuery>,
    ws: WebSocketUpgrade,
    AxumState(state): AxumState<AppState>,
) -> Response {
    if !state.registry.is_viewer_approved(&query.viewer_id).await {
        return StatusCode::FORBIDDEN.into_response();
    }

    let Some(session) = state.registry.get_active_valid().await else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let shutdown_rx = state.shutdown_tx.subscribe();

    ws.on_upgrade(move |socket| handle_socket(socket, session, shutdown_rx))
}

async fn token_signal_handler(
    Path(token): Path<String>,
    Query(query): Query<ViewerQuery>,
    ws: WebSocketUpgrade,
    AxumState(state): AxumState<AppState>,
) -> Response {
    if !state.registry.is_viewer_approved(&query.viewer_id).await {
        return StatusCode::FORBIDDEN.into_response();
    }

    let Some(session) = state.registry.get_valid(&token).await else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let shutdown_rx = state.shutdown_tx.subscribe();

    ws.on_upgrade(move |socket| handle_socket(socket, session, shutdown_rx))
}

async fn handle_socket(
    mut socket: WebSocket,
    session: PeerSession,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    let _ = send_status(
        &mut socket,
        format!(
            "Paired. Planned {} stream at {}x{} {} fps.",
            session.codec.as_str(),
            session.resolution.width,
            session.resolution.height,
            session.resolution.refresh_rate
        ),
    )
    .await;

    let _ = send_json(
        &mut socket,
        &ServerSignal::Session {
            codec: session.codec.as_str().to_string(),
            bitrate_kbps: session.streaming_plan.bitrate_kbps,
            pipeline: session.streaming_plan.pipeline.clone(),
        },
    )
    .await;

    loop {
        tokio::select! {
            changed = shutdown_rx.changed() => {
                if changed.is_ok() && *shutdown_rx.borrow() {
                    let _ = socket.send(Message::Close(None)).await;
                    break;
                }
            }
            message = socket.recv() => {
                let Some(Ok(message)) = message else {
                    break;
                };

                match message {
                    Message::Text(text) => {
                        let parsed = serde_json::from_str::<ClientSignal>(&text);
                        match parsed {
                            Ok(ClientSignal::ViewerReady { user_agent }) => {
                                let viewer = user_agent.unwrap_or_else(|| "unknown viewer".to_string());
                                let _ = send_status(
                                    &mut socket,
                                    format!("Viewer ready from {viewer}. Media sender pending."),
                                )
                                .await;
                            }
                            Ok(ClientSignal::Offer { sdp }) => {
                                let _ = send_status(
                                    &mut socket,
                                    format!(
                                        "Offer received ({} bytes). GStreamer WebRTC sender is not attached yet.",
                                        sdp.len()
                                    ),
                                )
                                .await;
                            }
                            Ok(ClientSignal::IceCandidate { candidate }) => {
                                let _ = candidate;
                            }
                            Err(err) => {
                                let _ =
                                    send_status(&mut socket, format!("Invalid signaling message: {err}"))
                                        .await;
                            }
                        }
                    }
                    Message::Close(_) => break,
                    _ => {}
                }
            }
        }
    }
}

async fn send_status(socket: &mut WebSocket, message: String) -> Result<(), axum::Error> {
    send_json(socket, &ServerSignal::Status { message }).await
}

async fn send_json(socket: &mut WebSocket, signal: &ServerSignal) -> Result<(), axum::Error> {
    socket
        .send(Message::Text(
            serde_json::to_string(signal).unwrap_or_else(|_| "{}".to_string()),
        ))
        .await
}

fn generate_token() -> String {
    rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(32)
        .map(char::from)
        .collect()
}

fn current_epoch_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or_default()
}

#[derive(Debug, Deserialize)]
struct RegisterViewerRequest {
    #[serde(rename = "viewerId")]
    viewer_id: String,
    #[serde(rename = "userAgent")]
    user_agent: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ViewerQuery {
    #[serde(rename = "viewerId")]
    viewer_id: String,
}

#[derive(Debug, Serialize)]
struct HealthResponse {
    ok: bool,
    active_session: bool,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
enum ClientSignal {
    ViewerReady {
        #[serde(rename = "userAgent")]
        user_agent: Option<String>,
    },
    Offer {
        sdp: String,
    },
    IceCandidate {
        candidate: serde_json::Value,
    },
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
enum ServerSignal {
    Status {
        message: String,
    },
    Session {
        codec: String,
        bitrate_kbps: u32,
        pipeline: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::DisplayPosition;

    #[test]
    fn token_expires() {
        let mut session = PeerSession::with_capture_source(
            VirtualDisplayRequest {
                width: 1920,
                height: 1080,
                refresh_rate: 60,
                position: DisplayPosition::Right,
            },
            Codec::Vp8,
            CaptureSource::X11Rectangle {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
                framebuffer_width: 1920,
                framebuffer_height: 1080,
            },
        );
        session.expires_at = Instant::now() - Duration::from_secs(1);

        assert!(session.is_expired());
    }

    #[tokio::test]
    async fn registry_rejects_wrong_token() {
        let registry = SessionRegistry::default();
        let session = PeerSession::with_capture_source(
            VirtualDisplayRequest {
                width: 1920,
                height: 1080,
                refresh_rate: 60,
                position: DisplayPosition::Right,
            },
            Codec::H264,
            CaptureSource::X11Rectangle {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
                framebuffer_width: 1920,
                framebuffer_height: 1080,
            },
        );
        registry.set(session).await;

        assert!(registry.get_valid("wrong").await.is_none());
    }
}
