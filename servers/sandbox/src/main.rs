use anyhow::Result;
use her_sandbox::SandboxServer;

#[tokio::main]
async fn main() -> Result<()> {
    let server = SandboxServer::new();
    server.run_stdio().await
}
