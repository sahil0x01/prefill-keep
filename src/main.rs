mod auth;
mod config;
mod content;
mod forms;
mod http;
mod labels;
mod media;
mod media_api;
mod notes;
mod state;
mod ui;
mod web;

use std::{env, time::Duration};

use sqlx::postgres::PgPoolOptions;
use tracing_subscriber::EnvFilter;

use crate::{auth::purge_auth_records, config::Config, media::MediaStore, state::AppState};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenvy::dotenv().ok();

    if env::args()
        .skip(1)
        .any(|argument| argument == "--healthcheck")
    {
        return healthcheck().await;
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("prefill_keep=info,sqlx=warn")),
        )
        .init();

    let config = Config::from_env()?;
    tracing::info!(
        public_base_url = %config.public_base_url,
        secure_cookies = config.secure_cookies,
        "starting keep"
    );

    let pool = PgPoolOptions::new()
        .max_connections(10)
        .acquire_timeout(Duration::from_secs(10))
        .connect(&config.database_url)
        .await?;
    sqlx::migrate!("./migrations").run(&pool).await?;

    let media = MediaStore::from_config(&config.media).await?;
    let state = AppState::new(pool.clone(), config, media);

    let purge_pool = pool.clone();
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(6 * 60 * 60));
        loop {
            ticker.tick().await;
            if let Err(error) = purge_auth_records(&purge_pool).await {
                tracing::warn!(%error, "could not purge expired auth records");
            }
        }
    });

    let router = web::router(state);
    topcoat::start(router).await?;
    Ok(())
}

async fn healthcheck() -> Result<(), Box<dyn std::error::Error>> {
    let port = env::var("PORT").unwrap_or_else(|_| "3000".to_string());
    let url = format!("http://127.0.0.1:{port}/healthz");
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()?;
    let response = client.get(&url).send().await?;
    if response.status().is_success() {
        Ok(())
    } else {
        Err(format!("health check at {url} answered {}", response.status()).into())
    }
}
