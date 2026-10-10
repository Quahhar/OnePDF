//! `onepdf-server`           serve, configured from the environment (config.rs)
//! `onepdf-server keygen F`  write a new master key to F, unless F exists
//! `onepdf-server move-to-s3` copy files and thumbnails into the bucket
//!                            (moving.rs); run once, with the server stopped

use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use onepdf_server::base::Base;
use onepdf_server::blobs::Blobs;
use onepdf_server::config::Config;
use onepdf_server::crypto::MasterKey;
use onepdf_server::oidc::Provider;
use onepdf_server::routes::{self, AppState};
use onepdf_server::store::Store;

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("keygen") {
        return keygen(args.get(2).map(String::as_str));
    }
    if args.get(1).map(String::as_str) == Some("move-to-s3") {
        return match move_to_s3().await {
            Ok(code) => code,
            Err(error) => {
                eprintln!("move-to-s3: {error}");
                ExitCode::FAILURE
            }
        };
    }

    match serve().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!("{error}");
            ExitCode::FAILURE
        }
    }
}

/// Writes a master key, and never over one: replacing the key would make every
/// file already stored unreadable, so an existing file is left exactly as it is.
fn keygen(path: Option<&str>) -> ExitCode {
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt as _;

    let Some(path) = path else {
        eprintln!("usage: onepdf-server keygen <file>");
        return ExitCode::FAILURE;
    };
    let file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path);
    match file {
        Ok(mut file) => match file
            .write_all(MasterKey::generate_base64().as_bytes())
            .and_then(|()| file.sync_all())
        {
            Ok(()) => {
                println!("wrote a new master key to {path}. Back it up: without it no stored file can be read.");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("could not write {path}: {error}");
                ExitCode::FAILURE
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            println!("{path} exists, and was left alone");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("could not create {path}: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Copies what is on disk, and thumbnails in the database, into the bucket,
/// and says what it did. Deletes nothing local (moving.rs says why).
async fn move_to_s3() -> Result<ExitCode, Box<dyn std::error::Error>> {
    let config = Config::from_env()?;
    if !matches!(config.storage, onepdf_server::config::Storage::S3(_)) {
        return Err("ONEPDF_STORAGE is not s3: there is nowhere to move to".into());
    }
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent(concat!("onepdf-server/", env!("CARGO_PKG_VERSION")))
        .build()?;
    let store = Store::open(&config.data_dir.join("onepdf.sqlite3")).await?;
    let from = Blobs::disk(config.data_dir.join("blobs")).await?;
    let to = Blobs::from_config(&config, http).await?;
    let moved = onepdf_server::moving::move_all(&store, &from, &to, onepdf_server::oidc::unix_now()).await?;
    println!(
        "moved {} files ({} bytes) and {} thumbnails; {} files were already in the bucket",
        moved.files, moved.bytes, moved.thumbnails, moved.already
    );
    for problem in &moved.problems {
        println!("PROBLEM {problem}");
    }
    println!("the copies on disk are untouched, in {}", config.data_dir.join("blobs").display());
    Ok(if moved.problems.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

async fn serve() -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::from_env()?;
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent(concat!("onepdf-server/", env!("CARGO_PKG_VERSION")))
        .build()?;

    // Strict at start, like Base: a server that cannot find its provider can
    // sign nobody in, and should fail now rather than at the first sign-in.
    let provider = Provider::discover(&http, &config.issuer).await?;
    // SQLite makes its file but not the folder it goes in.
    std::fs::create_dir_all(&config.data_dir)?;
    let store = Store::open(&config.data_dir.join("onepdf.sqlite3")).await?;
    let blobs = Blobs::from_config(&config, http.clone()).await?;
    if let Blobs::S3(_) = &blobs {
        tracing::info!("files are kept in the bucket");
    }
    let base = Base::new(
        http.clone(),
        provider.token_endpoint.clone(),
        config.directory_url.clone(),
        config.usage_client_id.clone(),
        config.usage_client_secret.clone(),
        &config.base_project_id,
    );
    let bind = config.bind;
    let state = Arc::new(AppState::new(config, store, blobs, base, provider, http));
    routes::spawn_background(Arc::clone(&state));

    let listener = tokio::net::TcpListener::bind(bind).await?;
    tracing::info!(%bind, "listening");
    axum::serve(listener, routes::router(state))
        .with_graceful_shutdown(async {
            let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("a SIGTERM handler");
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = terminate.recv() => {}
            }
        })
        .await?;
    Ok(())
}
