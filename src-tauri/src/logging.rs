//! Logs hold events and error codes. Never message text, clipboard text, file
//! names or paths.

use std::path::Path;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{Builder, Rotation};
use tracing_subscriber::{fmt, layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

/// Keeps one file a day for a week. The guard must live as long as the app.
pub fn start(data_dir: &Path) -> Option<WorkerGuard> {
    let filter = EnvFilter::try_from_env("TEKADROP_LOG")
        .unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn"));
    let file = Builder::new()
        .rotation(Rotation::DAILY)
        .filename_prefix("tekadrop")
        .filename_suffix("log")
        .max_log_files(7)
        .build(data_dir.join("logs"));
    let (file_layer, guard) = match file {
        Ok(file) => {
            let (writer, guard) = tracing_appender::non_blocking(file);
            (
                Some(fmt::layer().with_ansi(false).with_writer(writer)),
                Some(guard),
            )
        }
        Err(error) => {
            eprintln!("The log file could not be created: {error}");
            (None, None)
        }
    };
    tracing_subscriber::registry()
        .with(filter)
        .with(file_layer)
        .with(cfg!(debug_assertions).then(fmt::layer))
        .init();
    guard
}
