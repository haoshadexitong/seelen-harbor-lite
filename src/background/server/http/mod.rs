use std::sync::atomic::{AtomicU16, Ordering};

use crate::resources::RESOURCES;
use salvo::prelude::*;

/// Default local API port for Harbor Lite (isolated from Store Seelen UI's 37074).
pub const LOCAL_API_PORT: u16 = 37_075;

static ACTIVE_API_PORT: AtomicU16 = AtomicU16::new(LOCAL_API_PORT);

/// Returns the active loopback HTTP/WS port configured via `harbor-lite.json`.
pub fn active_api_port() -> u16 {
    ACTIVE_API_PORT.load(Ordering::Acquire)
}

#[derive(serde::Serialize)]
struct PingResponse {
    name: &'static str,
    version: &'static str,
}

/// Ping — returns the name and version of the application.
#[handler]
async fn ping(res: &mut Response) {
    res.render(Json(PingResponse {
        name: env!("CARGO_PKG_NAME"),
        version: env!("CARGO_PKG_VERSION"),
    }));
}

/// Themes — returns a list of all available themes.
#[handler]
async fn themes(res: &mut Response) {
    res.render(Json(RESOURCES.themes()));
}

/// Icon Packs — returns a list of all available icon packs.
#[handler]
async fn icon_packs(res: &mut Response) {
    res.render(Json(RESOURCES.icon_packs()));
}

/// Theme Tokens — returns merged design tokens resolved from all enabled themes.
#[handler]
async fn theme_tokens(req: &mut Request, res: &mut Response) {
    let dark = req.query::<bool>("dark").unwrap_or(false);
    let state = crate::state::FULL_STATE.load();

    let themes_by_id: std::collections::HashMap<_, _> = RESOURCES
        .themes()
        .into_iter()
        .map(|theme| (theme.id.clone(), theme))
        .collect();

    let tokens = state
        .settings
        .active_themes
        .iter()
        .filter_map(|id| themes_by_id.get(id))
        .filter_map(|theme| {
            if dark {
                theme.tokens_dark.as_ref().or(theme.tokens.as_ref())
            } else {
                theme.tokens.as_ref()
            }
        })
        .cloned()
        .fold(
            seelen_core::resource::ThemeTokens::default(),
            |acc, tokens| acc.merge(tokens),
        );

    res.render(Json(tokens));
}

/// Starts the background HTTP server on its own thread, with a dedicated single-threaded
/// runtime, so it never competes with the main runtime workers. Intended to be called once
/// at app startup.
pub fn start_http_server() {
    let spawned = std::thread::Builder::new()
        .name("http-server".into())
        .spawn(|| {
            let runtime = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(err) => {
                    log::error!("Failed to create HTTP server runtime: {err:?}");
                    return;
                }
            };
            runtime.block_on(run_http_server());
        });

    if let Err(err) = spawned {
        log::error!("Failed to spawn HTTP server thread: {err:?}");
    }
}

async fn run_http_server() {
    let harbor_cfg = crate::state::harbor_lite::get_config();
    let port = harbor_cfg.api_port;
    ACTIVE_API_PORT.store(port, Ordering::Release);

    // Harbor Lite: OpenAPI/Scalar CDN docs (`/api-doc`) and `salvo/oapi` are stripped;
    // `/ping`, `/resources/*`, and `/events` WebSocket stay 100% intact on loopback 127.0.0.1.
    let api = Router::new()
        .push(Router::with_path("ping").get(ping))
        .push(
            Router::with_path("resources")
                .push(Router::with_path("themes").get(themes))
                .push(Router::with_path("themes/tokens").get(theme_tokens))
                .push(Router::with_path("icon-packs").get(icon_packs)),
        );

    let mut router = Router::new()
        .push(api)
        .push(Router::with_path("events").goal(crate::server::events::events_ws));

    if harbor_cfg.api_enabled {
        if let Err(err) = crate::server::auth::init_boot_token() {
            log::error!("Failed to initialize Harbor Lite API token: {err}");
        }
        router = router.push(crate::server::api::build_api_router());
    } else {
        log::info!("Harbor Lite external /api/v1 & /dashboard disabled by harbor-lite.json");
    }

    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let acceptor = match TcpListener::new(addr).try_bind().await {
        Ok(acceptor) => acceptor,
        Err(err) => {
            log::error!("Failed to bind HTTP server on {addr}: {err:?}");
            return;
        }
    };

    log::info!("HTTP server listening on {addr}");
    Server::new(acceptor).serve(router).await;
}
