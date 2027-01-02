//! Checks whether the servers that accounts depend on work.

use api_types::auth::{AuthServer, AuthServerState};
use std::time::Duration;

/// A server that takes longer than this is as good as unreachable.
const TIMEOUT: Duration = Duration::from_secs(10);

/// The servers in the order in which signing in uses them. The last one is only needed to join online servers.
const SERVERS: [(&str, &str); 5] = [
    ("Microsoft sign-in", "https://login.microsoftonline.com/consumers/v2.0/.well-known/openid-configuration"),
    ("Xbox Live", "https://user.auth.xboxlive.com/user/authenticate"),
    ("Xbox security", "https://xsts.auth.xboxlive.com/xsts/authorize"),
    ("Minecraft services", "https://api.minecraftservices.com/minecraft/profile"),
    ("Minecraft sessions", "https://sessionserver.mojang.com/session/minecraft/profile/853c80ef3c3749fdaa49938b674adae6"),
];

pub async fn check_servers() -> Vec<AuthServer> {
    futures::future::join_all(SERVERS.map(|(name, url)| check_server(name, url))).await
}

async fn check_server(name: &str, url: &str) -> AuthServer {
    let state = match crate::system::net::http().get(url).timeout(TIMEOUT).send().await {
        Ok(response) if response.status().is_server_error() => AuthServerState::Failing,
        // Refusing a request without credentials is what a working server does.
        Ok(_) => AuthServerState::Online,
        Err(_) => AuthServerState::Unreachable,
    };
    let host = url::Url::parse(url).ok().and_then(|url| url.host_str().map(str::to_string)).unwrap_or_default();

    AuthServer { name: name.to_string(), host, state }
}
