// SPDX-License-Identifier: MPL-2.0

//! Pre-built dies published: a folder ready to upload, and an S3 object store with presigned links; `ngfxe-images`'
//! publisher side. The object store is Cloudflare R2's S3 API or a local stand-in. `ngfxe-images` is the read side,
//! which every frontend links; a frontend that only reads does not link this crate.
//!
//! The feature `stand-in` is for tests only; nothing that ships turns it on. It makes a local stand-in's buckets and
//! sets their CORS and policy as OpenTofu sets the hosted ones (`objects::stand_in`, `s3::Bucket::create` and
//! `configure`), and reads a presigned link back (`s3::get_presigned`).
//!
//! Layer `host-adapters` (`repo-policy.toml`), native only.

#![cfg(not(target_arch = "wasm32"))]

pub mod objects;
pub mod publish;
pub mod s3;
