//! Run the hub with no window: `bionichat-core --port 8787 --root DIR`.
//!
//! The setup itself lives in `app::prepare`, so the window and this binary
//! cannot drift apart.

use std::path::PathBuf;

fn flag(name: &str) -> Option<String> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == name {
            return args.next();
        }
    }
    None
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let port: u16 = flag("--port").unwrap_or_else(|| "8787".into()).parse()?;
    // `--root` is the operator's word; without it, the same rule the window
    // uses — environment, then settings, then home — so both entry points put
    // a relative path in the same directory.
    let root = match flag("--root") {
        Some(dir) => PathBuf::from(dir),
        None => bionichat_core::app::file_root(&std::env::current_dir()?),
    };
    // Skills live in the project, not in the path base: `--skills` names them,
    // then the working directory this launch came from.
    let skills = match flag("--skills") {
        Some(dir) => PathBuf::from(dir),
        None => std::env::current_dir()?,
    };
    if !root.is_absolute() {
        return Err(format!(
            "--root must be an absolute path (got `{}`); the tool server refuses a relative base",
            root.display()
        )
        .into());
    }
    let prepared = bionichat_core::app::prepare(root.clone(), skills, port, flag("--public-url"))?;
    println!("root      {}", root.display());
    // The secret is the credential: printing it by default would put it in a
    // scrollback and a journal. Opt-in, and the window always shows it masked.
    match prepared.hub.token() {
        None => println!("mcp       http://127.0.0.1:{port}/mcp"),
        Some(_) if std::env::var("BIONICHAT_PRINT_URL").is_ok_and(|v| v == "1") => {
            let secret = prepared.hub.token().unwrap_or_default();
            println!("mcp       http://127.0.0.1:{port}/s/{secret}/mcp");
        }
        Some(_) => println!(
            "mcp       http://127.0.0.1:{port}/s/<secret>/mcp  (BIONICHAT_PRINT_URL=1 prints it)"
        ),
    }
    prepared.hub.serve().await.map_err(|e| e.into())
}
