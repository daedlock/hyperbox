//! Proton cryptography helpers, adapted from protonmail-rs (MIT).

mod err;
mod kdf;
pub mod keys;
mod message;

pub use message::{
    SessionKeyMaterial, Verdict, algo_name, decrypt_attachment, decrypt_body, encrypt_attachment,
    encrypt_for_transport, encrypt_self_draft, wrap_session_key, wrap_session_key_to_self,
};

/// Obtain the pure-Rust PGP provider (no cgo).
pub fn provider() -> impl proton_crypto::crypto::PGPProviderSync {
    proton_crypto::new_pgp_provider()
}
