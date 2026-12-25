//! `zwa`: build and publish a ZWA CMS site from the command line, e.g. on a
//! schedule in GitHub Actions (which also publishes scheduled posts).
//!
//! ```text
//! zwa build   --site <site-id> [--theme <dir>] [--out <dir>] [--drafts]
//! zwa publish --site <site-id> [--theme <dir>]
//! zwa serve   [--idle-minutes <minutes>] [--config-dir <dir>] [--runtime-dir <dir>]
//! zwa config  request|import [--config-dir <dir>]
//! zwa update  [--check | --rollback] [--runtime-dir <dir>]
//! zwa --version
//! ```
//!
//! `serve` is a local API server for scripts and agents (see `serve`).
//!
//! `--theme` is the site repository's `theme/` folder (files there override
//! the built-in theme's). Without it, or when it does not exist, the
//! built-in theme is used.
//!
//! Credentials come from the environment:
//! - `CLOUDFLARE_API_TOKEN`: an API token with D1 / Workers R2 Storage /
//!   Workers Scripts edit permissions (an account API token suits CI)
//! - `CLOUDFLARE_ACCOUNT_ID`

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use zwa_core::cloudflare::Client;
use zwa_core::d1::D1;
use zwa_core::{Error, Result};
use zwa_site::BuildOptions;

#[cfg(feature = "serve")]
mod serve;
mod update;

const USAGE: &str = "使い方:
  zwa build   --site <サイトID> [--theme <テーマのフォルダ>] [--out <出力先>] [--drafts]
  zwa publish --site <サイトID> [--theme <テーマのフォルダ>]
  zwa serve   [--idle-minutes <分>] [--config-dir <フォルダ>] [--runtime-dir <フォルダ>]
              ローカルの API サーバー（build・publish と違い、環境変数は使いません）
  zwa config request | import
              API サーバー用のサイトと資格情報を、アプリから受け取ります
  zwa update  [--check | --rollback] [--runtime-dir <フォルダ>]
              新しい版を確認する（--check）・更新する・元の版に戻す（--rollback）
  zwa --version

環境変数（build・publish）:
  CLOUDFLARE_API_TOKEN   Cloudflare の API トークン
  CLOUDFLARE_ACCOUNT_ID  Cloudflare のアカウント ID";

struct Args {
    command: String,
    site: String,
    out: PathBuf,
    drafts: bool,
    theme: Option<PathBuf>,
}

fn parse_args() -> std::result::Result<Args, String> {
    let mut it = std::env::args().skip(1);
    let command = it.next().ok_or("コマンドを指定してください")?;
    if !matches!(command.as_str(), "build" | "publish") {
        return Err(format!("不明なコマンドです: {command}"));
    }
    let mut site = None;
    let mut out = PathBuf::from("dist");
    let mut drafts = false;
    let mut theme = None;
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--site" => site = it.next(),
            "--out" => out = it.next().ok_or("--out の値がありません")?.into(),
            "--drafts" => drafts = true,
            "--theme" => theme = Some(it.next().ok_or("--theme の値がありません")?.into()),
            _ => return Err(format!("不明な引数です: {arg}")),
        }
    }
    Ok(Args {
        command,
        site: site.ok_or("--site を指定してください")?,
        out,
        drafts,
        theme,
    })
}

fn env(name: &str) -> Result<String> {
    std::env::var(name)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .ok_or_else(|| Error::Invalid(format!("環境変数 {name} を設定してください")))
}

/// Cloudflare resources of a site, found from its site ID.
struct Site {
    database_id: String,
    r2_bucket: String,
    worker_name: String,
}

async fn find_site(client: &Client, account: &str, site_id: &str) -> Result<Site> {
    let name = format!("zwa-{site_id}");
    let db = client
        .d1_list(account)
        .await?
        .into_iter()
        .find(|d| d.name == name)
        .ok_or_else(|| Error::Invalid(format!("D1 データベース {name} が見つかりません")))?;
    let d1 = D1 {
        client,
        account_id: account,
        database_id: &db.uuid,
    };
    let mut values = Vec::new();
    for key in ["zwa.r2_bucket", "zwa.worker_name"] {
        values.push(d1.setting(key).await?.ok_or_else(|| {
            Error::Invalid(format!(
                "{name} は ZWA CMS のサイトではありません（{key} がありません）"
            ))
        }).and_then(zwa_core::checked_id)?);
    }
    let [r2_bucket, worker_name] = <[String; 2]>::try_from(values).unwrap();
    Ok(Site {
        r2_bucket,
        worker_name,
        database_id: db.uuid.clone(),
    })
}

/// Builds the site into `out` (replacing it). Returns the number of files
/// and each post's path.
async fn build(
    client: &Client,
    account: &str,
    site: &Site,
    out: &Path,
    options: BuildOptions,
) -> Result<(usize, BTreeMap<i64, String>)> {
    let d1 = D1 {
        client,
        account_id: account,
        database_id: &site.database_id,
    };
    let data = d1.load_site_data().await?;
    let output = zwa_site::build(&data, &options)
        .await
        .map_err(|e| Error::Invalid(e.to_string()))?;
    for w in &output.warnings {
        eprintln!("警告: {w}");
    }

    if out.exists() {
        std::fs::remove_dir_all(out)?;
    }
    for (path, bytes) in &output.files {
        zwa_core::write_file(out, path, bytes)?;
    }
    let max_width = zwa_core::images::max_width(&data.settings);
    for key in &output.media {
        if zwa_core::safe_join(out, key).is_none() {
            eprintln!("警告: /{key} は使えないパスのため、公開に含めません");
            continue;
        }
        match client.r2_get(account, &site.r2_bucket, key).await {
            Ok(bytes) => {
                let k = key.clone();
                let bytes = tokio::task::spawn_blocking(move || {
                    zwa_core::images::resize(&k, &bytes, max_width).unwrap_or(bytes)
                })
                .await
                .map_err(|e| Error::Invalid(e.to_string()))?;
                zwa_core::write_file(out, key, &bytes)?;
            }
            Err(e) => eprintln!("警告: /{key} を取得できません: {e}"),
        }
    }
    Ok((output.files.len() + output.media.len(), output.paths))
}

/// The theme folder's files, or none (the built-in theme).
fn theme_files(dir: Option<&Path>) -> Result<BTreeMap<String, Vec<u8>>> {
    let Some(dir) = dir.filter(|d| d.is_dir()) else {
        println!("テーマ: 既定のテーマ");
        return Ok(BTreeMap::new());
    };
    let files = zwa_core::theme::read_dir(dir)?;
    if !files.is_empty() {
        zwa_core::theme::check(&files)?;
    }
    println!("テーマ: {}（{} ファイル）", dir.display(), files.len());
    Ok(files)
}

async fn run(args: Args) -> Result<()> {
    let client = Client::new(env("CLOUDFLARE_API_TOKEN")?);
    let account = env("CLOUDFLARE_ACCOUNT_ID")?;
    let site = find_site(&client, &account, &args.site).await?;

    match args.command.as_str() {
        "build" => {
            let options = BuildOptions {
                include_drafts: args.drafts,
                theme_files: theme_files(args.theme.as_deref())?,
                ..Default::default()
            };
            let (files, _) = build(&client, &account, &site, &args.out, options).await?;
            println!("{files} ファイルを {} に出力しました", args.out.display());
        }
        _ => {
            let workers_dev =
                zwa_core::deploy::workers_dev_url(&client, &account, &site.worker_name).await?;
            let d1 = D1 {
                client: &client,
                account_id: &account,
                database_id: &site.database_id,
            };
            let lock = wait_for_lock(&d1).await?;
            let result = async {
                let site_url = d1
                    .setting(zwa_site::keys::URL)
                    .await?
                    .filter(|u| !u.is_empty());
                let hosts = zwa_core::turnstile::hosts(&workers_dev, site_url.as_deref());
                let forms = zwa_core::turnstile::backend(&client, &d1, &hosts).await?;
                let auth = zwa_core::basic_auth::load(&d1).await?;
                let options = BuildOptions {
                    base_url: site_url.is_none().then(|| workers_dev.clone()),
                    theme_files: theme_files(args.theme.as_deref())?,
                    ..Default::default()
                };
                let theme = zwa_core::theme::fingerprint(&options.theme_files);
                let snapshot_at = d1.now().await?;
                let (_, paths) = build(&client, &account, &site, &args.out, options).await?;
                let summary = zwa_core::deploy::deploy_dir(
                    &client,
                    &account,
                    &site.worker_name,
                    &args.out,
                    forms.as_ref(),
                    auth.as_ref(),
                    &|_| {},
                )
                .await?;
                d1.mark_published(&snapshot_at, &paths, &theme).await?;
                // For the next publish plan's list of changes (app or `zwa serve`).
                let manifest = zwa_core::published::Manifest {
                    published_at: snapshot_at,
                    files: zwa_core::published::files_of(&args.out)?.into_iter().collect(),
                    worker: zwa_core::published::worker_key(auth.as_ref(), forms.is_some()),
                };
                if let Err(e) = zwa_core::published::save(&d1, &manifest).await {
                    eprintln!("警告: 公開したファイルの一覧を記録できませんでした（次の公開の確認で、変わるページを出せません）: {e}");
                }
                println!(
                    "公開しました: {workers_dev}/（{} ファイル、うち {} 件を送信）",
                    summary.files, summary.uploaded
                );
                Ok::<(), zwa_core::Error>(())
            }
            .await;
            if let Err(e) = lock.release(&d1).await {
                eprintln!(
                    "公開中の印を消せませんでした（{} 分で自動的に無効になります）: {e}",
                    zwa_core::publish_lock::LEASE_MINUTES
                );
            }
            result?;
        }
    }
    Ok(())
}

/// Waits while the app (or another run) is publishing. A stale lock is
/// taken over after `LEASE_MINUTES`, so this ends by then.
async fn wait_for_lock(d1: &D1<'_>) -> Result<zwa_core::publish_lock::PublishLock> {
    use zwa_core::publish_lock::{Holder, PublishLock};
    let by = if std::env::var_os("GITHUB_ACTIONS").is_some() {
        Holder::GithubActions
    } else {
        Holder::Cli
    };
    loop {
        match PublishLock::acquire(d1, by).await? {
            Ok(lock) => return Ok(lock),
            Err(busy) => {
                let who = busy.by.map(|h| h.label()).unwrap_or("別の公開");
                println!(
                    "{who}がサイトを公開しています（{} UTC に開始）。30 秒後にもう一度確認します。",
                    busy.since
                );
                tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            }
        }
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    match std::env::args().nth(1).as_deref() {
        Some("--version" | "-V" | "version") => {
            println!("zwa {}", update::VERSION);
            return ExitCode::SUCCESS;
        }
        Some("--help" | "-h" | "help") => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Some("update") => return update::main(std::env::args().skip(2)).await,
        _ => {}
    }
    #[cfg(feature = "serve")]
    if std::env::args().nth(1).as_deref() == Some("serve") {
        return serve::main(std::env::args().skip(2)).await;
    }
    #[cfg(feature = "serve")]
    if std::env::args().nth(1).as_deref() == Some("config") {
        return serve::config::main(std::env::args().skip(2));
    }
    let args = match parse_args() {
        Ok(a) => a,
        Err(msg) => {
            eprintln!("{msg}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(args).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("エラー: {e}");
            ExitCode::FAILURE
        }
    }
}
