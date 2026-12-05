//! macOS has no portal that says whether the connection is metered: the connection never counts
//! as metered, and the engine's own retries find the network when it comes back.

/// Reports nothing: see the module.
pub async fn watch_network(_changed: impl Fn(bool, bool) + Send) {}
