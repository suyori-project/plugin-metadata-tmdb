//! Official Suyori TMDB metadata and catalog plugin (non-anime Shows and Movies).

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod config;
pub mod service;
pub mod tmdb;

use std::sync::Arc;

use suyori_contracts::connectrpc::Router;
use suyori_contracts::suyori::plugin::v1::{
    CatalogPluginServiceExt, MetadataPluginServiceExt, RecommendationPluginServiceExt,
};
use suyori_plugin_sdk::PluginServer;

pub use config::{TmdbAuthMode, TmdbConfig, TmdbConfigError};
pub use service::{
    CATALOG_POPULAR_MOVIES, CATALOG_POPULAR_SHOWS, CATALOG_TRENDING_MOVIES, CATALOG_TRENDING_SHOWS,
    PLUGIN_ID, PLUGIN_LICENSE_SPDX, PLUGIN_NAME, TmdbMetadataPlugin,
};

/// Assemble a ConnectRPC [`Router`] exposing `PluginService`, `MetadataPluginService`,
/// `CatalogPluginService` and `RecommendationPluginService`.
///
/// Suitable for mounting in-process inside `plugin-runner` or testing in memory.
pub fn build_router(config: TmdbConfig) -> Router {
    build_server(config).into_router()
}

/// Serve the same RPCs and HTTP health endpoint in a multiplexed host.
pub fn build_axum_router(config: TmdbConfig) -> suyori_plugin_sdk::axum::Router {
    build_server(config).into_axum_router()
}

/// Create a shared plugin instance for lifecycle and category RPCs.
pub fn build_server(config: TmdbConfig) -> PluginServer {
    let plugin = TmdbMetadataPlugin::new(config);
    let shared = Arc::new(plugin.clone());
    PluginServer::with_lifecycle(plugin).register(|router| {
        let router = MetadataPluginServiceExt::register(Arc::clone(&shared), router);
        let router = CatalogPluginServiceExt::register(Arc::clone(&shared), router);
        RecommendationPluginServiceExt::register(shared, router)
    })
}
