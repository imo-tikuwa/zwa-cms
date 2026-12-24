//! `zwa config request` / `zwa config import`: receive the sites and
//! tokens for `zwa serve` from the desktop app without the tokens ever
//! appearing in plain text on the way (`zwa_app::api_connection`).
//!
//! The encrypted text is read from standard input, not from an argument,
//! so it does not end up in the process list or the shell history.

use std::io::Read;
use std::path::PathBuf;
use std::process::ExitCode;

use zwa_app::api_connection;

pub const USAGE: &str = "  zwa config request [--config-dir <フォルダ>]
              アプリから受け取るための鍵を作り、公開鍵と確認コードを表示します
  zwa config import  [--config-dir <フォルダ>] < <アプリが出した文字列のファイル>
              アプリが出した文字列を標準入力から読み、サイト一覧と資格情報を置き換えます";

pub fn main(mut args: impl Iterator<Item = String>) -> ExitCode {
    let command = args.next().unwrap_or_default();
    let mut config_dir: Option<PathBuf> = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--config-dir" => match args.next() {
                Some(d) => config_dir = Some(d.into()),
                None => return usage("--config-dir の値がありません"),
            },
            _ => return usage(&format!("不明な引数です: {arg}")),
        }
    }
    let dir = match config_dir.map(Ok).unwrap_or_else(|| super::dirs::Dirs::from_env().map(|d| d.config)) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("エラー: {e}");
            return ExitCode::FAILURE;
        }
    };
    let result = match command.as_str() {
        "request" => request(&dir),
        "import" => import(&dir),
        _ => return usage(&format!("不明なコマンドです: config {command}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("エラー: {e}");
            ExitCode::FAILURE
        }
    }
}

fn usage(msg: &str) -> ExitCode {
    eprintln!("{msg}\n\n使い方:\n{USAGE}");
    ExitCode::from(2)
}

fn request(dir: &std::path::Path) -> Result<(), String> {
    let req = api_connection::request(dir).map_err(|e| e.to_string())?;
    // The key alone on stdout, so it can be piped or copied whole.
    eprintln!("次の公開鍵を、アプリの「外部ツール連携」の「外部ツールの環境の鍵」に貼ってください。");
    eprintln!("確認コード: {}", req.code);
    eprintln!("アプリに表示される確認コードが同じか確かめてください。");
    eprintln!("鍵の有効期限は {} 時間です。秘密鍵: {}", api_connection::VALID_SECS / 3600, req.key_path.display());
    println!("{}", req.recipient);
    Ok(())
}

fn import(dir: &std::path::Path) -> Result<(), String> {
    let mut text = String::new();
    std::io::stdin()
        .read_to_string(&mut text)
        .map_err(|e| format!("標準入力を読めません: {e}"))?;
    if text.trim().is_empty() {
        return Err("アプリが出した文字列を標準入力から渡してください".into());
    }
    let imported = api_connection::import(dir, &text).map_err(|e| e.to_string())?;
    if let Some(old) = imported.replaced {
        eprintln!("以前の接続「{}」を置き換えました。", old.name);
    }
    eprintln!(
        "接続「{}」を取り込みました。サイト: {}",
        imported.connection.name,
        imported.sites.join(", ")
    );
    eprintln!("設定のフォルダ: {}", dir.display());
    Ok(())
}
