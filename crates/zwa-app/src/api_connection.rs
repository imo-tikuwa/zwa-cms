//! Handing a site to the API server (`zwa serve`) on another machine.
//!
//! The app makes a "connection": a name, some sites of one Cloudflare
//! account, a Cloudflare account API token made for it alone, and a GitHub
//! token per site that the user made for it. None of the app's own tokens
//! go into it.
//!
//! The receiving machine runs `zwa config request`, which makes a key pair
//! and prints the public key and a confirmation code. The app encrypts the
//! connection to that key (age, post-quantum hybrid) and shows the result,
//! which can travel over any channel, a chat included. `zwa config import`
//! reads it from standard input, writes `settings.json` and `secrets.json`
//! and deletes the private key, so the same text cannot be imported twice.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};

use age::secrecy::ExposeSecret;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::context::{Context, Credential};
use crate::db::Db;
use crate::error::{Error, Result};
use crate::registry::{self, Site};

const FORMAT: &str = "zwa-api-connection/1";
/// How long the encrypted text and the receiving key can be used.
pub const VALID_SECS: u64 = 24 * 60 * 60;
/// The receiving side's private key, in the config directory.
pub const KEY_FILE: &str = "connection-key.json";
/// The API server's secrets file (`zwa serve` reads it).
pub const SECRETS_FILE: &str = "secrets.json";
/// `settings.json` key for the connections made on this PC.
const CONNECTIONS: &str = "api_connections";
/// `settings.json` key for Cloudflare tokens that could not be deleted yet.
const ORPHANS: &str = "api_connection_orphans";
/// `settings.json` key, on the receiving side, for the imported connection.
const IMPORTED: &str = "api_connection";
/// `settings.json` key, on the receiving side: GitHub token expiry by site ID.
const IMPORTED_GITHUB_EXPIRES: &str = "api_connection_github_expires";

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// What is encrypted and handed over.
#[derive(Serialize, Deserialize)]
pub struct Bundle {
    format: String,
    pub connection: ConnectionRef,
    pub expires_at: u64,
    pub account_id: String,
    pub sites: Vec<Site>,
    pub cloudflare: Credential,
    /// GitHub token per site, keyed by D1 database ID (as `secrets.json`).
    pub github: BTreeMap<String, String>,
    /// When each GitHub token expires (GitHub's header), by site ID. Absent
    /// from bundles made by older apps.
    #[serde(default)]
    pub github_expires: BTreeMap<String, Option<String>>,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
pub struct ConnectionRef {
    pub id: String,
    pub name: String,
}

/// Short code shown on both machines, so a swapped public key is noticed.
/// The connection imported on this machine (the receiving side), if any.
pub fn imported(config_dir: &Path) -> Option<ConnectionRef> {
    let bytes = std::fs::read(config_dir.join("settings.json")).ok()?;
    let settings: Map<String, Value> = serde_json::from_slice(&bytes).ok()?;
    serde_json::from_value(settings.get(IMPORTED)?.clone()).ok()
}

/// On the receiving side: when the imported GitHub token of a site
/// expires, as GitHub wrote it (e.g. `2027-12-23 10:00:00 +0900`). None
/// when it does not expire or the app that made the connection did not say.
pub fn github_expires(config_dir: &Path, site_id: &str) -> Option<String> {
    let bytes = std::fs::read(config_dir.join("settings.json")).ok()?;
    let settings: Map<String, Value> = serde_json::from_slice(&bytes).ok()?;
    settings.get(IMPORTED_GITHUB_EXPIRES)?.get(site_id)?.as_str().map(String::from)
}

pub fn confirm_code(recipient: &str) -> String {
    let hex: String = Sha256::digest(recipient.trim().as_bytes())
        .iter()
        .take(4)
        .map(|b| format!("{b:02X}"))
        .collect();
    format!("{}-{}", &hex[..4], &hex[4..])
}

fn parse_recipient(recipient: &str) -> Result<age::pq::Recipient> {
    age::pq::Recipient::from_str(recipient.trim()).map_err(|_| {
        Error::Invalid("外部ツールの環境の鍵として読めません。zwa config request が表示した鍵を、そのまま貼ってください".into())
    })
}

fn seal(bundle: &Bundle, recipient: &str) -> Result<String> {
    let recipient = parse_recipient(recipient)?;
    let plain = serde_json::to_vec(bundle)?;
    age::encrypt_and_armor(&recipient, &plain).map_err(|e| Error::Invalid(format!("暗号化できません: {e}")))
}

fn open(armored: &str, identity: &age::pq::Identity, now: u64) -> Result<Bundle> {
    let plain = age::decrypt(identity, armored.trim().as_bytes()).map_err(|_| {
        Error::Invalid(
            "復号できません。この環境で最後に zwa config request を実行したときの鍵で作った接続か確認してください"
                .into(),
        )
    })?;
    let bundle: Bundle = serde_json::from_slice(&plain)?;
    if bundle.format != FORMAT {
        return Err(Error::Invalid(format!("対応していない形式です: {}", bundle.format)));
    }
    if bundle.expires_at < now {
        return Err(Error::Invalid(
            "この文字列の期限が切れています。アプリで接続を作り直してください".into(),
        ));
    }
    Ok(bundle)
}

// ---------------------------------------------------------------------
// Files readable by their owner only

/// Writes through a temporary file, so a crash leaves the old file whole.
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(unix)]
fn check_private(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    if std::fs::metadata(path)?.permissions().mode() & 0o077 != 0 {
        return Err(Error::Invalid(format!(
            "{} を自分以外も読める設定になっているため、使いません。zwa config request からやり直してください",
            path.display()
        )));
    }
    Ok(())
}

#[cfg(not(unix))]
fn check_private(_: &Path) -> Result<()> {
    Ok(())
}

// ---------------------------------------------------------------------
// Receiving side (`zwa config request` / `import`)

#[derive(Serialize, Deserialize)]
struct KeyFile {
    identity: String,
    created_at: u64,
}

pub struct Request {
    pub recipient: String,
    pub code: String,
    pub key_path: PathBuf,
}

/// Makes a new key pair, replacing any earlier one.
pub fn request(config_dir: &Path) -> Result<Request> {
    let identity = age::pq::Identity::generate();
    let recipient = identity.to_public().to_string();
    let key = KeyFile {
        identity: identity.to_string().expose_secret().to_string(),
        created_at: now(),
    };
    let key_path = config_dir.join(KEY_FILE);
    write_private(&key_path, &serde_json::to_vec(&key)?)?;
    Ok(Request {
        code: confirm_code(&recipient),
        recipient,
        key_path,
    })
}

pub struct Imported {
    pub connection: ConnectionRef,
    pub sites: Vec<String>,
    /// A different connection that was there before and is now replaced.
    pub replaced: Option<ConnectionRef>,
}

/// Decrypts what the app exported and replaces the API server's sites and
/// secrets with it. One connection per machine: whatever was there before
/// (sites, tokens) is replaced, so no old token is left behind.
pub fn import(config_dir: &Path, armored: &str) -> Result<Imported> {
    import_at(config_dir, armored, now())
}

fn import_at(config_dir: &Path, armored: &str, now: u64) -> Result<Imported> {
    let key_path = config_dir.join(KEY_FILE);
    let bytes = match std::fs::read(&key_path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(Error::Invalid(
                "受け取るための鍵がありません。先に zwa config request を実行してください。一度取り込んだ文字列は、もう使えません".into(),
            ));
        }
        Err(e) => return Err(e.into()),
    };
    check_private(&key_path)?;
    let key: KeyFile = serde_json::from_slice(&bytes)?;
    if key.created_at + VALID_SECS < now {
        let _ = std::fs::remove_file(&key_path);
        return Err(Error::Invalid(
            "受け取るための鍵の期限が切れています。zwa config request からやり直してください".into(),
        ));
    }
    let identity = age::pq::Identity::from_str(&key.identity)
        .map_err(|_| Error::Invalid(format!("{} の鍵を読めません", key_path.display())))?;
    let bundle = open(armored, &identity, now)?;

    let settings_path = config_dir.join("settings.json");
    let mut settings: Map<String, Value> = match std::fs::read(&settings_path) {
        Ok(b) => serde_json::from_slice(&b)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Map::new(),
        Err(e) => return Err(e.into()),
    };
    let replaced = settings
        .get(IMPORTED)
        .and_then(|v| serde_json::from_value::<ConnectionRef>(v.clone()).ok())
        .filter(|c| c.id != bundle.connection.id);
    settings.insert(IMPORTED.into(), serde_json::to_value(&bundle.connection)?);
    settings.insert("account_id".into(), json!(bundle.account_id));
    settings.insert("sites".into(), serde_json::to_value(&bundle.sites)?);
    settings.insert(IMPORTED_GITHUB_EXPIRES.into(), serde_json::to_value(&bundle.github_expires)?);
    settings.remove("current_site");

    let secrets = json!({
        "connection": bundle.connection,
        "cloudflare": bundle.cloudflare,
        "github": bundle.github,
    });
    // Secrets first: a site listed without its tokens fails clearly, while
    // tokens without the site are never used.
    write_private(&config_dir.join(SECRETS_FILE), &serde_json::to_vec_pretty(&secrets)?)?;
    write_private(&settings_path, &serde_json::to_vec_pretty(&settings)?)?;
    std::fs::remove_file(&key_path)?;
    Ok(Imported {
        sites: bundle.sites.iter().map(|s| s.id.clone()).collect(),
        connection: bundle.connection,
        replaced,
    })
}

// ---------------------------------------------------------------------
// Sending side (the app)

/// A connection made on this PC, kept in its `settings.json`.
#[derive(Clone, Serialize, Deserialize)]
pub struct Connection {
    pub id: String,
    pub name: String,
    pub account_id: String,
    /// Site IDs.
    pub sites: Vec<String>,
    pub cf_token_id: String,
    /// Unix time, seconds.
    pub created_at: u64,
    /// When each site's GitHub token expires (GitHub's header), by site ID.
    #[serde(default)]
    pub github_expires: BTreeMap<String, Option<String>>,
}

#[derive(Serialize, Deserialize, Clone)]
struct Orphan {
    account_id: String,
    token_id: String,
}

fn read_list<T: serde::de::DeserializeOwned>(ctx: &Context, key: &str) -> Result<Vec<T>> {
    let object = registry::read_object(ctx)?;
    Ok(match object.get(key) {
        Some(v) => serde_json::from_value(v.clone())?,
        None => Vec::new(),
    })
}

fn write_list<T: Serialize>(ctx: &Context, key: &str, list: &[T]) -> Result<()> {
    let mut object = registry::read_object(ctx)?;
    if list.is_empty() {
        object.remove(key);
    } else {
        object.insert(key.into(), serde_json::to_value(list)?);
    }
    registry::write_object(ctx, &object)
}

pub fn list(ctx: &Context) -> Result<Vec<Connection>> {
    read_list(ctx, CONNECTIONS)
}

/// What the GitHub token check found.
#[derive(Serialize)]
pub struct GitHubCheck {
    pub repo: String,
    pub login: String,
    pub expires_at: Option<String>,
}

/// Checks a token the user made for a connection: fine-grained, reaches
/// the site's repository, and can write there (the theme is saved with it).
pub async fn check_github(ctx: &Context, site_id: &str, token: &str) -> Result<GitHubCheck> {
    use crate::github::client::{GitHub, api_error, str_field};
    use reqwest::Method;

    let token = token.trim();
    if !token.starts_with("github_pat_") {
        return Err(Error::Invalid(
            "fine-grained のトークン（github_pat_ で始まるもの）を使ってください".into(),
        ));
    }
    let db = Db::for_site(ctx, site_id)?;
    let repo = crate::github::setting(&db, crate::github::keys::REPO)
        .await?
        .ok_or_else(|| Error::Invalid(format!("{} は GitHub のリポジトリと連携していません", db.site.title)))?;
    let gh = GitHub::new(token);
    let (status, user, expires_at) = gh.user().await?;
    if !status.is_success() {
        return Err(Error::Invalid(format!(
            "トークンを確認できません。コピーし損ねていないか確認してください（{}）",
            api_error(status, &user)
        )));
    }
    let (status, body) = gh.send(Method::GET, &format!("/repos/{repo}"), None).await?;
    if !status.is_success() {
        return Err(Error::Invalid(format!(
            "{repo} を読めません。トークンの Repository access に {repo} が入っているか確認してください（{}）",
            api_error(status, &body)
        )));
    }
    // A blob no commit refers to, which GitHub cleans up.
    let (status, body) = gh
        .send(
            Method::POST,
            &format!("/repos/{repo}/git/blobs"),
            Some(json!({ "content": "", "encoding": "utf-8" })),
        )
        .await?;
    if !status.is_success() {
        return Err(Error::Invalid(format!(
            "{}\nトークンに Contents（Read and write）の権限があるか確認してください",
            api_error(status, &body)
        )));
    }
    Ok(GitHubCheck {
        repo,
        login: str_field(&user, "login")?,
        expires_at,
    })
}

#[derive(Deserialize)]
pub struct CreateInput {
    /// Set to make an existing connection again (new tokens, same name).
    pub id: Option<String>,
    pub name: String,
    /// Site IDs, all in one Cloudflare account.
    pub sites: Vec<String>,
    /// GitHub token per site ID.
    pub github: BTreeMap<String, String>,
    /// The receiving machine's public key (`zwa config request`).
    pub recipient: String,
}

#[derive(Serialize)]
pub struct Created {
    pub connection: Connection,
    /// The encrypted text for `zwa config import`.
    pub sealed: String,
}

fn new_id() -> Result<String> {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).map_err(|e| Error::Invalid(format!("乱数を作れません: {e}")))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Makes the connection's Cloudflare token and returns the encrypted text.
/// If anything fails after the token was made, the token is deleted (or,
/// failing that, deleted on a later create or delete).
/// Longest connection name (it goes into the Cloudflare token's name).
const NAME_MAX: usize = 50;

pub async fn create(ctx: &Context, input: CreateInput) -> Result<Created> {
    let name = input.name.trim().to_string();
    if name.is_empty() {
        return Err(Error::Invalid("接続の名前を入力してください".into()));
    }
    if name.chars().count() > NAME_MAX {
        return Err(Error::Invalid(format!("接続の名前は {NAME_MAX} 文字までにしてください")));
    }
    if input.sites.is_empty() {
        return Err(Error::Invalid("サイトを選んでください".into()));
    }
    parse_recipient(&input.recipient)?;
    let registry = registry::load(ctx)?;
    let mut sites = Vec::new();
    for id in &input.sites {
        let site = registry
            .sites
            .iter()
            .find(|s| &s.id == id)
            .ok_or_else(|| Error::Invalid(format!("サイト {id} は登録されていません")))?;
        sites.push(site.clone());
    }
    let account_id = sites[0].account_id.clone();
    if sites.iter().any(|s| s.account_id != account_id) {
        return Err(Error::Invalid(
            "別の Cloudflare アカウントのサイトは、同じ接続に入れられません".into(),
        ));
    }

    // GitHub first: nothing is made on Cloudflare if a token is wrong.
    let mut github = BTreeMap::new();
    let mut github_expires = BTreeMap::new();
    for site in &sites {
        let token = input
            .github
            .get(&site.id)
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .ok_or_else(|| Error::Invalid(format!("{} の GitHub のトークンを入力してください", site.title)))?;
        let check = check_github(ctx, &site.id, &token).await?;
        github_expires.insert(site.id.clone(), check.expires_at);
        github.insert(site.d1_database_id.clone(), token);
    }

    let mut forms = false;
    for site in &sites {
        let db = Db::for_site(ctx, &site.id)?;
        forms |= crate::github::setting(&db, zwa_core::turnstile::SITEKEY).await?.is_some();
    }
    let client = ctx.client()?;
    clean_orphans(ctx, &client).await;
    let token = crate::cf_tokens::create(&client, &account_id, &format!("ZWA CMS API ({name})"), forms).await?;

    let finish = || -> Result<Created> {
        let mut connections = list(ctx)?;
        let previous = input.id.as_ref().and_then(|id| connections.iter().position(|c| &c.id == id));
        let id = match (&input.id, previous) {
            (Some(id), Some(_)) => id.clone(),
            _ => new_id()?,
        };
        let connection = Connection {
            id: id.clone(),
            name: name.clone(),
            account_id: account_id.clone(),
            sites: sites.iter().map(|s| s.id.clone()).collect(),
            cf_token_id: token.id.clone(),
            created_at: now(),
            github_expires: github_expires.clone(),
        };
        let bundle = Bundle {
            format: FORMAT.into(),
            connection: ConnectionRef { id, name: name.clone() },
            expires_at: now() + VALID_SECS,
            account_id: account_id.clone(),
            sites: sites.clone(),
            cloudflare: Credential::ApiToken { token: token.value.clone() },
            github: github.clone(),
            github_expires: github_expires.clone(),
        };
        let sealed = seal(&bundle, &input.recipient)?;
        // The token it replaces is deleted afterwards.
        let old = match previous {
            Some(i) => Some(std::mem::replace(&mut connections[i], connection.clone())),
            None => {
                connections.push(connection.clone());
                None
            }
        };
        write_list(ctx, CONNECTIONS, &connections)?;
        if let Some(old) = old {
            add_orphan(ctx, &old.account_id, &old.cf_token_id)?;
        }
        Ok(Created { connection, sealed })
    };
    match finish() {
        Ok(created) => {
            clean_orphans(ctx, &client).await;
            Ok(created)
        }
        Err(e) => {
            if let Err(del) = crate::cf_tokens::delete(&client, &account_id, &token.id).await {
                log::warn!("api connection: could not delete the token just made: {del}");
                let _ = add_orphan(ctx, &account_id, &token.id);
            }
            Err(e)
        }
    }
}

/// Deletes the connection and its Cloudflare token. Its GitHub tokens are
/// deleted by the user on GitHub. When the token cannot be deleted (it may
/// already be gone from the dashboard), the connection is still removed,
/// the token is retried later, and the error is returned as a warning.
pub async fn delete(ctx: &Context, id: &str) -> Result<Option<String>> {
    let mut connections = list(ctx)?;
    let Some(i) = connections.iter().position(|c| c.id == id) else {
        return Ok(None);
    };
    let connection = connections.remove(i);
    let client = ctx.client()?;
    let warning = match crate::cf_tokens::delete(&client, &connection.account_id, &connection.cf_token_id).await {
        Ok(()) => None,
        Err(e) => {
            add_orphan(ctx, &connection.account_id, &connection.cf_token_id)?;
            Some(e.to_string())
        }
    };
    write_list(ctx, CONNECTIONS, &connections)?;
    if warning.is_none() {
        clean_orphans(ctx, &client).await;
    }
    Ok(warning)
}

fn add_orphan(ctx: &Context, account_id: &str, token_id: &str) -> Result<()> {
    let mut orphans: Vec<Orphan> = read_list(ctx, ORPHANS)?;
    orphans.push(Orphan {
        account_id: account_id.into(),
        token_id: token_id.into(),
    });
    write_list(ctx, ORPHANS, &orphans)
}

/// Best effort: tokens that could not be deleted earlier.
async fn clean_orphans(ctx: &Context, client: &zwa_core::cloudflare::Client) {
    let Ok(orphans) = read_list::<Orphan>(ctx, ORPHANS) else {
        return;
    };
    if orphans.is_empty() {
        return;
    }
    let mut left = Vec::new();
    for o in orphans {
        if let Err(e) = crate::cf_tokens::delete(client, &o.account_id, &o.token_id).await {
            log::warn!("api connection: could not delete token {}: {e}", o.token_id);
            left.push(o);
        }
    }
    let _ = write_list(ctx, ORPHANS, &left);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(id: &str) -> Site {
        Site {
            id: id.into(),
            title: id.into(),
            account_id: "acc".into(),
            d1_database_id: format!("d1-{id}"),
            d1_database_name: format!("zwa-{id}"),
            r2_bucket: format!("zwa-{id}-media"),
            worker_name: format!("zwa-{id}"),
        }
    }

    fn bundle(id: &str, sites: &[&str], expires_at: u64) -> Bundle {
        Bundle {
            format: FORMAT.into(),
            connection: ConnectionRef { id: id.into(), name: format!("name-{id}") },
            expires_at,
            account_id: "acc".into(),
            sites: sites.iter().map(|s| site(s)).collect(),
            cloudflare: Credential::ApiToken { token: format!("cf-{id}") },
            github: sites.iter().map(|s| (format!("d1-{s}"), format!("gh-{id}-{s}"))).collect(),
            github_expires: sites
                .iter()
                .map(|s| (s.to_string(), (*s == "a").then(|| "2027-12-23 10:00:00 +0900".to_string())))
                .collect(),
        }
    }

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("zwa-conn-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn read(path: PathBuf) -> Value {
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    }

    #[test]
    fn imports_once_and_replaces_everything() {
        let d = dir("import");
        std::fs::write(
            d.join("settings.json"),
            r#"{"sites":[{"id":"old"}],"current_site":"x","other":1}"#,
        )
        .unwrap();

        let req = request(&d).unwrap();
        assert_eq!(req.code, confirm_code(&req.recipient));
        let sealed = seal(&bundle("c1", &["a", "b"], now() + 60), &req.recipient).unwrap();
        assert!(sealed.starts_with("-----BEGIN AGE ENCRYPTED FILE-----"));
        assert!(!sealed.contains("cf-c1"));

        let imported = import(&d, &sealed).unwrap();
        assert_eq!(imported.sites, vec!["a", "b"]);
        assert_eq!(imported.replaced, None);
        let settings = read(d.join("settings.json"));
        assert_eq!(settings["other"], 1);
        assert_eq!(settings["sites"][1]["id"], "b");
        assert!(settings.get("current_site").is_none());
        let secrets = read(d.join(SECRETS_FILE));
        assert_eq!(secrets["cloudflare"]["token"], "cf-c1");
        assert_eq!(secrets["github"]["d1-b"], "gh-c1-b");
        assert_eq!(github_expires(&d, "a").as_deref(), Some("2027-12-23 10:00:00 +0900"));
        assert_eq!(github_expires(&d, "b"), None);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(d.join(SECRETS_FILE)).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }

        // The key is gone: the same text cannot be imported again.
        assert!(import(&d, &sealed).is_err());

        // Another connection replaces sites and tokens, leaving none behind.
        let req = request(&d).unwrap();
        let sealed = seal(&bundle("c2", &["a"], now() + 60), &req.recipient).unwrap();
        let imported = import(&d, &sealed).unwrap();
        assert_eq!(imported.replaced.map(|c| c.id).as_deref(), Some("c1"));
        let secrets = read(d.join(SECRETS_FILE));
        assert_eq!(secrets["github"].as_object().unwrap().len(), 1);
        assert_eq!(secrets["github"]["d1-a"], "gh-c2-a");
        assert_eq!(read(d.join("settings.json"))["sites"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn refuses_expired_or_foreign_text() {
        let d = dir("expired");
        let req = request(&d).unwrap();
        let sealed = seal(&bundle("c", &["a"], 100), &req.recipient).unwrap();
        assert!(import_at(&d, &sealed, 200).is_err());
        // Still there after a refusal (a fresh export can be imported).
        assert!(d.join(KEY_FILE).exists());

        let other = age::pq::Identity::generate().to_public().to_string();
        let sealed = seal(&bundle("c", &["a"], now() + 60), &other).unwrap();
        assert!(import(&d, &sealed).is_err());
        assert!(!d.join(SECRETS_FILE).exists());

        // An old key is refused and removed.
        let sealed = seal(&bundle("c", &["a"], u64::MAX), &req.recipient).unwrap();
        assert!(import_at(&d, &sealed, now() + VALID_SECS + 10).is_err());
        assert!(!d.join(KEY_FILE).exists());
    }

    #[test]
    fn rejects_bad_recipient() {
        assert!(seal(&bundle("c", &["a"], 0), "age1nope").is_err());
        assert_eq!(confirm_code(" x "), confirm_code("x"));
        assert_eq!(confirm_code("x").len(), 9);
    }
}
