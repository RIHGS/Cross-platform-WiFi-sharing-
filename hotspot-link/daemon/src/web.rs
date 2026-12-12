use crate::ipc::{self, Request};
use crate::pairing;
use crate::state::SharedState;
use crate::wifi;
use axum::extract::{ConnectInfo, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{Html, IntoResponse};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

const INDEX_HTML: &str = include_str!("web_index.html");

pub async fn serve(addr: SocketAddr, state: SharedState) -> std::io::Result<()> {
    let app = Router::new()
        .route("/", get(index))
        .route("/qr-scanner.min.js", get(qr_scanner_js))
        .route("/qr-scanner-worker.min.js", get(qr_scanner_worker_js))
        .route("/api/status", get(api_status))
        .route("/api/pair", post(api_pair))
        .route("/api/network", get(api_network))
        .route("/api/approve-share", post(api_approve_share))
        .route("/api/connect", post(api_connect))
        .route("/api/connect-local", post(api_connect_local))
        .route("/api/forget", post(api_forget))
        .with_state(state)
        .layer(axum::middleware::from_fn(local_peer_only))
        .layer(axum::middleware::from_fn(no_store_api))
        .layer(axum::middleware::from_fn(security_headers))
        .layer(axum::middleware::from_fn(native_cors));

    let listener = tokio::net::TcpListener::bind(addr).await?;
    println!("Phone web UI listening on http://{addr}");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
}

async fn local_peer_only(
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    if let Some(info) = req.extensions().get::<ConnectInfo<SocketAddr>>() {
        let ip = info.0.ip();
        if !is_local_address(ip) {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "ok": false, "error": "remote address is not on the local network" })),
            )
                .into_response();
        }
    }

    if let Some(host) = req.headers().get(header::HOST) {
        let allowed = host.to_str().is_ok_and(is_allowed_host);
        if !allowed {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "ok": false, "error": "unexpected host header" })),
            )
                .into_response();
        }
    }

    next.run(req).await
}

async fn no_store_api(
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let is_api = req.uri().path().starts_with("/api/");
    let mut response = next.run(req).await;
    if is_api {
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    response
}

const NATIVE_ORIGINS: [&str; 3] = [
    "capacitor://localhost",
    "http://localhost",
    "https://localhost",
];

fn native_origin(value: &str) -> Option<&'static str> {
    NATIVE_ORIGINS
        .iter()
        .copied()
        .find(|origin| origin.eq_ignore_ascii_case(value))
}

async fn native_cors(
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    if !req.uri().path().starts_with("/api/") {
        return next.run(req).await;
    }

    let origin = req
        .headers()
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        .and_then(native_origin);
    let preflight = req.method() == axum::http::Method::OPTIONS;

    let mut response = if preflight && origin.is_some() {
        StatusCode::NO_CONTENT.into_response()
    } else {
        next.run(req).await
    };

    if let Some(origin) = origin {
        let headers = response.headers_mut();
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_ORIGIN,
            HeaderValue::from_static(origin),
        );
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static("GET, POST, OPTIONS"),
        );
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            HeaderValue::from_static("authorization, content-type"),
        );
        headers.insert(
            header::ACCESS_CONTROL_MAX_AGE,
            HeaderValue::from_static("600"),
        );
        headers.insert(header::VARY, HeaderValue::from_static("Origin"));
    }

    response
}

async fn security_headers(
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let mut response = next.run(req).await;
    let headers = response.headers_mut();
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::HeaderName::from_static("content-security-policy"),
        HeaderValue::from_static(
            "frame-ancestors 'none'; base-uri 'none'; form-action 'self'; object-src 'none'",
        ),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::HeaderName::from_static("referrer-policy"),
        HeaderValue::from_static("no-referrer"),
    );
    response
}

fn host_without_port(value: &str) -> &str {
    let value = value.trim();
    if let Some(rest) = value.strip_prefix('[') {
        return rest.split_once(']').map_or(rest, |(host, _)| host);
    }
    match value.rsplit_once(':') {
        Some((host, port))
            if !host.is_empty() && port.chars().all(|character| character.is_ascii_digit()) =>
        {
            host
        }
        _ => value,
    }
}

fn is_allowed_host(value: &str) -> bool {
    let host = host_without_port(value).trim_end_matches('.');
    if host.is_empty() {
        return false;
    }
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        return is_local_address(ip);
    }
    false
}

fn is_local_address(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || is_private_ipv4(v4),
        IpAddr::V6(v6) => {
            if v6.is_loopback() {
                return true;
            }
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_private_ipv4(v4);
            }
            let segments = v6.segments();
            segments[0] & 0xFE00 == 0xFC00 || segments[0] & 0xFFC0 == 0xFE80
        }
    }
}

fn is_private_ipv4(v4: std::net::Ipv4Addr) -> bool {
    let o = v4.octets();
    let n = (u32::from(o[0]) << 24)
        | (u32::from(o[1]) << 16)
        | (u32::from(o[2]) << 8)
        | u32::from(o[3]);
    let (prefix, mask) = if n & 0xFF000000 == 0x0A000000 {
        (0x0A000000u32, 0xFF000000u32)
    } else if n & 0xFFF00000 == 0xAC100000 {
        (0xAC100000u32, 0xFFF00000u32)
    } else if n & 0xFFFF0000 == 0xC0A80000 {
        (0xC0A80000u32, 0xFFFF0000u32)
    } else {
        return false;
    };
    n & mask == prefix
}

async fn index() -> impl IntoResponse {
    ([(header::CACHE_CONTROL, "no-cache")], Html(INDEX_HTML))
}

async fn qr_scanner_js() -> impl IntoResponse {
    (
        [
            (
                header::CONTENT_TYPE,
                "application/javascript; charset=utf-8",
            ),
            (header::CACHE_CONTROL, "public, max-age=86400"),
        ],
        include_str!("qr-scanner.min.js"),
    )
}

async fn qr_scanner_worker_js() -> impl IntoResponse {
    (
        [
            (
                header::CONTENT_TYPE,
                "application/javascript; charset=utf-8",
            ),
            (header::CACHE_CONTROL, "public, max-age=86400"),
        ],
        include_str!("qr-scanner-worker.min.js"),
    )
}

async fn api_status(State(state): State<SharedState>) -> impl IntoResponse {
    response_json(ipc::handle_request(Request::Status, &state))
}

#[derive(Deserialize)]
struct PairBody {
    pin: String,
    #[serde(default)]
    device: Option<String>,
}

async fn api_pair(
    State(state): State<SharedState>,
    Json(body): Json<PairBody>,
) -> impl IntoResponse {
    let pin = body.pin.trim().to_string();
    if pin.is_empty() {
        return error_json(StatusCode::BAD_REQUEST, "PIN is required");
    }

    response_json(ipc::handle_request(
        Request::PairConfirm {
            pin,
            device: body.device,
        },
        &state,
    ))
}

#[derive(Deserialize)]
struct NetworkQuery {
    #[serde(default)]
    ssid: Option<String>,
}

async fn api_network(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Query(query): Query<NetworkQuery>,
) -> impl IntoResponse {
    if !authorized(&headers, &state) {
        return error_json(StatusCode::UNAUTHORIZED, "pair this phone first");
    }
    if state.share_access_remaining().is_none() {
        return error_json(
            StatusCode::FORBIDDEN,
            "saved network approval required; open http://localhost:8787 on the PC and allow access",
        );
    }

    let selected = query.ssid;
    match tokio::task::spawn_blocking(move || wifi::share_info(selected.as_deref())).await {
        Ok(Ok(info)) => match serde_json::to_value(info) {
            Ok(value) => success_json(value),
            Err(error) => error_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("cannot encode network info: {error}"),
            ),
        },
        Ok(Err(error)) => error_json(StatusCode::BAD_REQUEST, error),
        Err(error) => error_json(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("network lookup failed: {error}"),
        ),
    }
}

async fn api_approve_share(
    State(state): State<SharedState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Json(_body): Json<Value>,
) -> impl IntoResponse {
    if !peer.ip().is_loopback() {
        return error_json(
            StatusCode::FORBIDDEN,
            "share approval is only available on the PC",
        );
    }

    let paired = {
        let config = state
            .config
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        config.paired
    };
    if !paired {
        return error_json(StatusCode::BAD_REQUEST, "no phone is linked");
    }

    let expires_in = state.approve_share_access();
    success_json(json!({
        "approved": true,
        "expiresInSecs": expires_in.as_secs(),
    }))
}

#[derive(Deserialize)]
struct ConnectBody {
    ssid: String,
    #[serde(default)]
    password: Option<String>,
    #[serde(default)]
    security: Option<String>,
}

async fn api_connect(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Json(body): Json<ConnectBody>,
) -> impl IntoResponse {
    if !authorized(&headers, &state) {
        return error_json(StatusCode::UNAUTHORIZED, "pair this phone first");
    }

    connect_network(state, body).await
}

async fn api_connect_local(
    State(state): State<SharedState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Json(body): Json<ConnectBody>,
) -> impl IntoResponse {
    if !peer.ip().is_loopback() {
        return error_json(
            StatusCode::FORBIDDEN,
            "local connect is only available on the PC",
        );
    }

    connect_network(state, body).await
}

struct WifiBusyGuard(Arc<AtomicBool>);

impl Drop for WifiBusyGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

async fn connect_network(state: SharedState, body: ConnectBody) -> (StatusCode, Json<Value>) {
    let ssid = body.ssid;
    if ssid.trim().is_empty() {
        return error_json(StatusCode::BAD_REQUEST, "network name is required");
    }

    if state
        .wifi_busy
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return error_json(
            StatusCode::CONFLICT,
            "another Wi-Fi change is already in progress",
        );
    }
    let busy = WifiBusyGuard(state.wifi_busy.clone());

    let password = body.password.unwrap_or_default();
    let security = body.security.unwrap_or_else(|| "wpa2".to_string());
    let reply_ssid = ssid.clone();

    match tokio::task::spawn_blocking(move || {
        let _busy = busy;
        wifi::connect(&ssid, &password, &security)
    })
    .await
    {
        Ok(Ok(())) => success_json(json!({ "ssid": reply_ssid, "connected": true })),
        Ok(Err(error)) => error_json(StatusCode::BAD_REQUEST, error),
        Err(error) => error_json(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("connect task failed: {error}"),
        ),
    }
}

async fn api_forget(State(state): State<SharedState>, headers: HeaderMap) -> impl IntoResponse {
    if !authorized(&headers, &state) {
        return error_json(StatusCode::UNAUTHORIZED, "pair this phone first");
    }

    response_json(ipc::handle_request(Request::Forget, &state))
}

fn authorized(headers: &HeaderMap, state: &SharedState) -> bool {
    let Some(header) = headers.get(header::AUTHORIZATION) else {
        return false;
    };
    let Ok(value) = header.to_str() else {
        return false;
    };
    let Some(token) = value.strip_prefix("Bearer ") else {
        return false;
    };

    let config = state
        .config
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if !config.paired {
        return false;
    }
    let Some(secret) = config.shared_secret.as_deref() else {
        return false;
    };

    pairing::constant_time_eq(secret.as_bytes(), token.trim().as_bytes())
}

fn response_json(response: ipc::Response) -> (StatusCode, Json<Value>) {
    let status = if response.ok {
        StatusCode::OK
    } else {
        StatusCode::BAD_REQUEST
    };
    let value = serde_json::to_value(response)
        .unwrap_or_else(|_| json!({ "ok": false, "error": "failed to encode response" }));
    (status, Json(value))
}

fn success_json(data: Value) -> (StatusCode, Json<Value>) {
    (StatusCode::OK, Json(json!({ "ok": true, "data": data })))
}

fn error_json(status: StatusCode, message: impl Into<String>) -> (StatusCode, Json<Value>) {
    (
        status,
        Json(json!({ "ok": false, "error": message.into() })),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::ipc;
    use crate::state::DaemonState;
    use axum::body::Body;
    use axum::http::Request as HttpRequest;
    use tempfile::TempDir;
    use tower::ServiceExt;

    fn test_state() -> (SharedState, TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let state = DaemonState::with_path(Config::default(), path);
        (state, dir)
    }

    fn app(state: SharedState) -> Router {
        Router::new()
            .route("/", get(index))
            .route("/qr-scanner.min.js", get(qr_scanner_js))
            .route("/qr-scanner-worker.min.js", get(qr_scanner_worker_js))
            .route("/api/status", get(api_status))
            .route("/api/pair", post(api_pair))
            .route("/api/network", get(api_network))
            .route("/api/approve-share", post(api_approve_share))
            .route("/api/connect", post(api_connect))
            .route("/api/connect-local", post(api_connect_local))
            .route("/api/forget", post(api_forget))
            .with_state(state)
            .layer(axum::middleware::from_fn(local_peer_only))
            .layer(axum::middleware::from_fn(no_store_api))
            .layer(axum::middleware::from_fn(security_headers))
            .layer(axum::middleware::from_fn(native_cors))
    }

    async fn body_json(response: axum::response::Response) -> Value {
        let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    fn pair_phone(state: &SharedState) -> String {
        let response = ipc::handle_request(Request::PairStart, state);
        let pin = response.data.unwrap()["pin"].as_str().unwrap().to_string();
        let response = ipc::handle_request(
            Request::PairConfirm {
                pin,
                device: Some("Test Phone".into()),
            },
            state,
        );
        response.data.unwrap()["secret"]
            .as_str()
            .unwrap()
            .to_string()
    }

    fn approve_share_request(peer: SocketAddr) -> HttpRequest<Body> {
        let mut request = HttpRequest::post("/api/approve-share")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from("{}"))
            .unwrap();
        request.extensions_mut().insert(ConnectInfo(peer));
        request
    }

    #[tokio::test]
    async fn index_serves_phone_page() {
        let (state, _dir) = test_state();
        let response = app(state)
            .oneshot(HttpRequest::get("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
            .await
            .unwrap();
        assert!(String::from_utf8_lossy(&bytes).contains("HotspotLink"));
    }

    #[tokio::test]
    async fn native_cors_allows_capacitor_preflight() {
        let (state, _dir) = test_state();
        let request = HttpRequest::builder()
            .method("OPTIONS")
            .uri("/api/status")
            .header(header::ORIGIN, "capacitor://localhost")
            .header("access-control-request-method", "GET")
            .header("access-control-request-headers", "authorization")
            .body(Body::empty())
            .unwrap();
        let response = app(state).oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        assert_eq!(
            response.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN],
            "capacitor://localhost"
        );
        assert_eq!(
            response.headers()[header::ACCESS_CONTROL_ALLOW_HEADERS],
            "authorization, content-type"
        );
    }

    #[tokio::test]
    async fn native_cors_ignores_other_origins() {
        let (state, _dir) = test_state();
        let request = HttpRequest::get("/api/status")
            .header(header::ORIGIN, "http://evil.example")
            .body(Body::empty())
            .unwrap();
        let response = app(state).oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert!(
            !response
                .headers()
                .contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN)
        );
    }

    #[tokio::test]
    async fn pair_via_http_returns_secret() {
        let (state, _dir) = test_state();
        let response = ipc::handle_request(Request::PairStart, &state);
        let pin = response.data.unwrap()["pin"].as_str().unwrap().to_string();

        let body = json!({ "pin": pin, "device": "Test Phone" });
        let response = app(state)
            .oneshot(
                HttpRequest::post("/api/pair")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_json(response).await;
        assert_eq!(body["ok"], true);
        assert_eq!(body["data"]["device"], "Test Phone");
        assert_eq!(body["data"]["secret"].as_str().unwrap().len(), 64);
    }

    #[tokio::test]
    async fn network_requires_token() {
        let (state, _dir) = test_state();
        let response = app(state)
            .oneshot(
                HttpRequest::get("/api/network")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn network_requires_pc_approval() {
        let (state, _dir) = test_state();
        let secret = pair_phone(&state);

        let response = app(state.clone())
            .oneshot(
                HttpRequest::get("/api/network")
                    .header(header::AUTHORIZATION, format!("Bearer {secret}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        let body = body_json(response).await;
        assert!(
            body["error"]
                .as_str()
                .unwrap()
                .contains("approval required")
        );
        assert!(state.share_access_remaining().is_none());
    }

    #[tokio::test]
    async fn pc_can_approve_share_access() {
        let (state, _dir) = test_state();
        pair_phone(&state);

        let peer = SocketAddr::from(([127, 0, 0, 1], 5000));
        let response = app(state.clone())
            .oneshot(approve_share_request(peer))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_json(response).await;
        assert_eq!(body["data"]["approved"], true);
        assert!(state.share_access_remaining().is_some());
    }

    #[tokio::test]
    async fn share_approval_rejects_non_loopback() {
        let (state, _dir) = test_state();
        pair_phone(&state);

        let peer = SocketAddr::from(([192, 168, 1, 50], 5000));
        let response = app(state.clone())
            .oneshot(approve_share_request(peer))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert!(state.share_access_remaining().is_none());
    }

    #[tokio::test]
    async fn share_approval_requires_linked_phone() {
        let (state, _dir) = test_state();
        let peer = SocketAddr::from(([127, 0, 0, 1], 5000));
        let response = app(state.clone())
            .oneshot(approve_share_request(peer))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert!(state.share_access_remaining().is_none());
    }

    fn local_connect_request(peer: SocketAddr, body: Value) -> HttpRequest<Body> {
        let mut request = HttpRequest::post("/api/connect-local")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        request.extensions_mut().insert(ConnectInfo(peer));
        request
    }

    #[tokio::test]
    async fn qr_scanner_assets_are_served() {
        let (state, _dir) = test_state();
        for path in ["/qr-scanner.min.js", "/qr-scanner-worker.min.js"] {
            let response = app(state.clone())
                .oneshot(HttpRequest::get(path).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            let content_type = response.headers()[header::CONTENT_TYPE].to_str().unwrap();
            assert!(content_type.starts_with("application/javascript"));
        }
    }

    #[tokio::test]
    async fn local_connect_rejects_non_loopback() {
        let (state, _dir) = test_state();
        let body = json!({ "ssid": "Test", "password": "short", "security": "wpa2" });
        let peer = SocketAddr::from(([192, 168, 1, 50], 5000));
        let response = app(state)
            .oneshot(local_connect_request(peer, body))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        let body = body_json(response).await;
        assert!(body["error"].as_str().unwrap().contains("PC"));
    }

    #[tokio::test]
    async fn local_connect_validates_bad_input_on_loopback() {
        let (state, _dir) = test_state();
        let body = json!({ "ssid": "Test", "password": "short", "security": "wpa2" });
        let peer = SocketAddr::from(([127, 0, 0, 1], 5000));
        let response = app(state.clone())
            .oneshot(local_connect_request(peer, body))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let body = body_json(response).await;
        assert!(body["error"].as_str().unwrap().contains("password"));
        assert!(!state.wifi_busy.load(Ordering::Acquire));
    }

    #[tokio::test]
    async fn local_connect_rejects_concurrent_wifi_changes() {
        let (state, _dir) = test_state();
        state.wifi_busy.store(true, Ordering::Release);
        let body = json!({ "ssid": "Test", "password": "password123", "security": "wpa2" });
        let peer = SocketAddr::from(([127, 0, 0, 1], 5000));
        let response = app(state)
            .oneshot(local_connect_request(peer, body))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CONFLICT);
        let body = body_json(response).await;
        assert!(
            body["error"]
                .as_str()
                .unwrap()
                .contains("already in progress")
        );
    }

    #[test]
    fn host_guard_accepts_localhost_and_private_ips() {
        for host in [
            "localhost",
            "localhost:8787",
            "127.0.0.1:8787",
            "192.168.1.20:8787",
            "10.0.0.5",
            "[::1]:8787",
            "localhost.",
        ] {
            assert!(is_allowed_host(host), "{host} should be allowed");
        }
    }

    #[test]
    fn host_guard_rejects_external_domains() {
        for host in [
            "evil.example",
            "evil.example:8787",
            "8.8.8.8",
            "[2001:db8::1]:8787",
            "DESKTOP-ABC:8787",
            "desktop.local:8787",
        ] {
            assert!(!is_allowed_host(host), "{host} should be rejected");
        }
    }

    #[test]
    fn local_addresses_include_ipv6_and_mapped_ipv4() {
        for address in ["::1", "fc00::1", "fe80::1", "::ffff:192.168.1.20"] {
            assert!(
                is_local_address(address.parse().unwrap()),
                "{address} should be local"
            );
        }
        for address in ["8.8.8.8", "2001:db8::1", "::ffff:8.8.8.8"] {
            assert!(
                !is_local_address(address.parse().unwrap()),
                "{address} should be external"
            );
        }
    }

    #[tokio::test]
    async fn connect_rejects_bad_input_before_touching_wifi() {
        let (state, _dir) = test_state();
        let response = ipc::handle_request(Request::PairStart, &state);
        let pin = response.data.unwrap()["pin"].as_str().unwrap().to_string();
        let response = ipc::handle_request(
            Request::PairConfirm {
                pin,
                device: Some("Test Phone".into()),
            },
            &state,
        );
        let secret = response.data.unwrap()["secret"]
            .as_str()
            .unwrap()
            .to_string();

        let body = json!({ "ssid": "Test", "password": "short", "security": "wpa2" });
        let response = app(state)
            .oneshot(
                HttpRequest::post("/api/connect")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::AUTHORIZATION, format!("Bearer {secret}"))
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let body = body_json(response).await;
        assert!(body["error"].as_str().unwrap().contains("password"));
    }
}
