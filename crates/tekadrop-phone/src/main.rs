//! The TekaDrop engine inside the Android app.
//!
//! The app starts this program and talks to it over a socket. The interface
//! sends the same commands as on the desktop. What only Android can do is
//! asked for with `{"shell": ...}` messages. See `docs/ANDROID.md`.

#[cfg(target_os = "linux")]
mod commands;
#[cfg(target_os = "linux")]
mod line;

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("This program runs only inside the Android app.");
}

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::os::linux::net::SocketAddrExt;
    use std::os::unix::net::{SocketAddr, UnixStream};
    use std::path::PathBuf;
    use std::sync::Mutex;

    let get = |name: &str| std::env::var(name).map_err(|_| format!("{name} is missing"));
    let data = PathBuf::from(get("TEKADROP_DATA")?);
    std::fs::create_dir_all(&data)?;

    // One file, started afresh when it is a megabyte long.
    let path = data.join("tekadrop.log");
    let long = path.metadata().is_ok_and(|m| m.len() > 1 << 20);
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(!long)
        .write(true)
        .truncate(long)
        .open(path)?;
    tracing_subscriber::fmt()
        .with_ansi(false)
        .with_max_level(tracing::Level::INFO)
        .with_writer(Mutex::new(log))
        .init();

    tekadrop_core::system::describe(&get("TEKADROP_NAME")?, &get("TEKADROP_OS")?);
    let address = SocketAddr::from_abstract_name(get("TEKADROP_SOCKET")?)?;
    let stream = UnixStream::connect_addr(&address)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(3)
        .enable_all()
        .build()?;
    let result = runtime.block_on(commands::run(
        stream,
        data,
        PathBuf::from(get("TEKADROP_DOWNLOADS")?),
    ));
    if let Err(error) = &result {
        tracing::error!(%error, "the engine stopped");
    }
    Ok(result?)
}
