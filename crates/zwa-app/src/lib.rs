//! Site editing for ZWA CMS without a UI: the registered sites, posts and
//! pages, taxonomies, media, themes, building and publishing.
//!
//! The desktop app wraps these in Tauri commands; a headless front end can
//! call them directly. Cloudflare access itself is `zwa-core`, static
//! generation is `zwa-site`.

pub mod api_connection;
pub mod external_change;
pub mod cf_tokens;
pub mod context;
pub mod db;
pub mod error;
pub mod form_notify;
pub mod forms;
pub mod github;
pub mod images;
pub mod media;
pub mod migrations;
pub mod moved;
pub mod preview;
pub mod posts;
pub mod redirects;
pub mod publish;
pub mod registry;
pub mod site_settings;
pub mod sitebuild;
pub mod sites;
pub mod taxonomy;
pub mod theme;
pub mod theme_draft;

pub use context::{Context, Credential, Secrets};
pub use error::{Error, Result};
