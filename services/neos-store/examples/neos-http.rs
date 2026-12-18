//! Synthetic-only loopback compatibility server. Never run against live state.
fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    neo_neos_store::http::run_synthetic()
}
