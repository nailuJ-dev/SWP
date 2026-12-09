//! Offline operator command. The source must first be verified by the Go import workflow.
use sqlx::postgres::PgPoolOptions;
use std::{env, path::Path};
use swp_api::catalogue_store::{admit, Snapshot};

#[tokio::main]
async fn main() {
    if let Err(message) = run().await {
        eprintln!("Catalogue admission refused: {message}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), &'static str> {
    let tenant = env::var("SWP_CELL_TENANT").map_err(|_| "explicit tenant required")?;
    let path = env::var("SWP_CATALOGUE_IMPORT_PATH").map_err(|_| "snapshot path required")?;
    let pin = env::var("SWP_CATALOGUE_IMPORT_SHA256").map_err(|_| "independent pin required")?;
    let expected = env::var("SWP_CATALOGUE_EXPECTED_HEAD").map_err(|_| "expected head required")?;
    let snapshot = Snapshot::from_file(Path::new(&path), &pin, &tenant)?;
    let url = env::var("SWP_CATALOGUE_ADMIN_DATABASE_URL")
        .map_err(|_| "operator database credential required")?;
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(&url)
        .await
        .map_err(|_| "operator database connection failed")?;
    let allowed: bool = sqlx::query_scalar("SELECT public.swp_catalogue_identity($1,'admitter')")
        .bind(&tenant)
        .fetch_one(&pool)
        .await
        .map_err(|_| "catalogue admission identity denied")?;
    if !allowed {
        return Err("catalogue admission identity denied");
    }
    let outcome = admit(&pool, &snapshot, &expected).await?;
    println!("CATALOGUE {outcome:?} {pin}");
    Ok(())
}
