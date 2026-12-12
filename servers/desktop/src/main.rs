use aanya_desktop::{default_apps_toml_path, DesktopServer};
use aanya_platform::default_backend;
use anyhow::Result;
use std::env;

#[tokio::main]
async fn main() -> Result<()> {
    if env::args().any(|a| a == "--version" || a == "-V") {
        println!("aanya-desktop {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    let backend = default_backend();
    let apps_toml = default_apps_toml_path();
    let server = DesktopServer::new(backend, apps_toml);
    server.run_stdio().await?;
    Ok(())
}
