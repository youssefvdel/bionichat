//! core: the built-in MCP server, as a standalone binary.
//!
//! The server itself lives in `bionichat_core::mcp_core`, because the app runs it
//! from its own executable (`bionichat --mcp-core <root> <skills>`). This binary
//! stays for one caller: the hub's tests, which spawn a real process.
//!
//! A leading `--mcp-core` is accepted and ignored, so one command line works for
//! both entry points.

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--mcp-core") {
        args.remove(0);
    }
    let (root, skills) = bionichat_core::mcp_core::config_from(&args)?;
    bionichat_core::mcp_core::serve(root, skills)
        .await
        .map_err(|error| -> Box<dyn std::error::Error> { error.into() })
}
