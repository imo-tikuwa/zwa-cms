//! The current site's D1 database (`zwa_app::db`).

use tauri::AppHandle;

pub use zwa_app::db::{Db, NOW};

use crate::error::Result;

/// The site currently being edited.
pub fn open(app: &AppHandle) -> Result<Db> {
    Ok(Db::open(crate::ctx(app))?)
}
