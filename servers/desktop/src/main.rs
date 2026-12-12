use anyhow::Result;
use her_desktop::{default_apps_toml_path, DesktopServer};
use her_platform::default_backend;
use std::env;

#[tokio::main]
async fn main() -> Result<()> {
    if env::args().any(|a| a == "--version" || a == "-V") {
        println!("her-desktop {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    let backend = default_backend();
    let apps_toml = default_apps_toml_path();
    let server = DesktopServer::new(backend, apps_toml);
    server.run_stdio().await?;
    Ok(())
}
