//! Local file-engine process. Hayden's aloud-core remains the official shell.
//! Point `ALOUD_CORE_URL` at it to forward hand-off, and `ALOUD_NOLAN_BASE` at
//! the listen service for stats and scrobble.

use aloud_file_engine::{default_core_library_db, serve_on, EngineOptions, FileEngine};
use std::path::{Path, PathBuf};

fn library_db_from_env() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("ALOUD_DB_PATH") {
        let path = path.trim();
        if path.is_empty() {
            return default_core_library_db();
        }
        if path == ":memory:" {
            return None;
        }
        return Some(PathBuf::from(path));
    }
    default_core_library_db()
}

#[tokio::main]
async fn main() {
    let db =
        std::env::var("ALOUD_FILE_ENGINE_DB").unwrap_or_else(|_| "aloud-file-engine.sqlite".into());
    let addr = std::env::var("ALOUD_FILE_ENGINE_ADDR").unwrap_or_else(|_| "127.0.0.1:8742".into());
    let mut options = EngineOptions::default();
    options.nolan_base = std::env::var("ALOUD_NOLAN_BASE").ok();
    options.core_base = std::env::var("ALOUD_CORE_URL").ok();
    options.library_db = library_db_from_env();
    options.clock = true;
    let engine = match FileEngine::open(Path::new(&db), options).await {
        Ok(engine) => engine,
        Err(err) => {
            eprintln!("aloud-file-engine failed to open {db}: {err}");
            std::process::exit(1);
        }
    };
    match serve_on(engine, &addr).await {
        Ok(bound) => {
            eprintln!("aloud-file-engine listening on http://{bound}");
            std::future::pending::<()>().await;
        }
        Err(err) => {
            eprintln!("aloud-file-engine failed to bind {addr}: {err}");
            std::process::exit(1);
        }
    }
}
