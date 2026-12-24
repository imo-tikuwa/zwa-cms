//! Builds a site with `zwa-site` into a directory, with its media from R2.

use std::path::PathBuf;

use serde::Serialize;
use zwa_core::cloudflare::Client;
use zwa_site::{BuildOptions, SiteData};

use crate::context::Context;
use crate::db::Db;
use crate::error::{Error, Result};
use crate::media;
use crate::registry::Site;

#[derive(Serialize)]
pub struct BuildResult {
    pub dir: PathBuf,
    pub files: usize,
    pub warnings: Vec<String>,
    /// Post ID to its path on the built site.
    pub paths: std::collections::BTreeMap<i64, String>,
}

pub fn output_dir(ctx: &Context, site: &Site, name: &str) -> PathBuf {
    ctx.data_dir
        .join("sites")
        .join(&site.d1_database_id)
        .join(name)
}

/// Builds into `<data dir>/sites/<db id>/<name>`, replacing its contents,
/// and copies referenced media from R2 (via the local cache).
pub async fn build_to_dir(
    ctx: &Context,
    db: &Db,
    name: &str,
    options: &BuildOptions,
) -> Result<BuildResult> {
    let started = std::time::Instant::now();
    let data = db.d1().load_site_data().await?;
    log::info!("build {name}: loaded site data in {:.1}s", started.elapsed().as_secs_f32());
    build_data_to_dir(ctx, &db.client, &db.site, &data, name, options).await
}

/// `build_to_dir` with the site data already read.
pub async fn build_data_to_dir(
    ctx: &Context,
    client: &Client,
    site: &Site,
    data: &SiteData,
    name: &str,
    options: &BuildOptions,
) -> Result<BuildResult> {
    let started = std::time::Instant::now();
    let output = zwa_site::build(data, options)
        .await
        .map_err(|e| Error::Invalid(e.to_string()))?;
    log::info!(
        "build {name}: generated {} files, {} media to fetch ({:.1}s)",
        output.files.len(),
        output.media.len(),
        started.elapsed().as_secs_f32()
    );
    let dir = output_dir(ctx, site, name);
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    let mut warnings = output.warnings;
    let mut count = 0;
    for (path, bytes) in &output.files {
        zwa_core::write_file(&dir, path, bytes)?;
        count += 1;
    }
    let max_width = zwa_core::images::max_width(&data.settings);
    for key in &output.media {
        match media::read_object(ctx, client, site, key).await {
            Ok(bytes) => {
                let bytes = crate::images::for_site(ctx, site, key, bytes, max_width).await;
                zwa_core::write_file(&dir, key, &bytes)?;
                count += 1;
            }
            Err(e) => warnings.push(format!("/{key} を取得できません: {e}")),
        }
    }
    log::debug!("build {name}: {count} files in {} ({:.2}s)", dir.display(), started.elapsed().as_secs_f32());
    Ok(BuildResult {
        dir,
        files: count,
        warnings,
        paths: output.paths,
    })
}
