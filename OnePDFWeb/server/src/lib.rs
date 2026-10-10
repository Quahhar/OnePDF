//! OnePDF's server: signing in with a TensorActivity account, and keeping the
//! files of whoever is signed in. README.md is the place to start.

pub mod base;
pub mod blobs;
pub mod config;
pub mod crypto;
pub mod moving;
pub mod oidc;
pub mod routes;
pub mod s3;
pub mod store;
