use aanya_sandbox::SandboxServer;
use anyhow::Result;

#[tokio::main]
async fn main() -> Result<()> {
    let server = SandboxServer::new();
    server.run_stdio().await
}
