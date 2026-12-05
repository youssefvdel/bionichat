//! The HTTP transport against a real remote server.
//!
//! Ignored by default: it needs the network. Run it with
//! `BIONICHAT_NET_TESTS=1 cargo test -p bionichat-core --test mcp_http -- --ignored`.

use bionichat_core::registry::{ServerSpec, Transport};

#[tokio::test]
#[ignore = "needs the network"]
async fn context7_answers_a_tool_list_over_http() {
    if std::env::var("BIONICHAT_NET_TESTS").as_deref() != Ok("1") {
        return;
    }
    let spec = ServerSpec {
        name: "context7".into(),
        namespace: None,
        builtin: false,
        autorestart: false,
        transport: Transport::Http {
            url: "https://mcp.context7.com/mcp".into(),
            headers: Default::default(),
        },
    };
    let client = bionichat_core::mcp::connect(&spec)
        .await
        .expect("the streamable http handshake");
    let tools = bionichat_core::mcp::list_tools(&client)
        .await
        .expect("tools/list");
    assert!(!tools.is_empty(), "a working server lists at least one tool");
    assert!(
        tools.iter().any(|tool| tool.name.contains("docs") || tool.name.contains("library")),
        "context7's own tools: {:?}",
        tools.iter().map(|tool| &tool.name).collect::<Vec<_>>()
    );
}
