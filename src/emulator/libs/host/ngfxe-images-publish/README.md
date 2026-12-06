<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-images-publish

The publisher's side of `ngfxe-images`: pre-built flash images (dies) published to a folder ready to upload, or to an
S3 object store with presigned links. Layer `host-adapters`, native only.

- `publish`: a folder ready to upload: the gzip members, the stamps and the manifest, merged with what it holds.
- `objects`: dies in an object store: content-addressed files, a squatted key refused, the private index entry last;
  presigned links (`ngfxe.links/1`).
- `s3`: an S3 bucket over its REST API (Cloudflare R2, or a local stand-in): Signature Version 4 and presigned links,
  tested against AWS's documented examples.

The feature `stand-in` is for tests only: it sets up a local stand-in's buckets like the hosted ones.

Design: [the object store](../../../../../docs/formats/images-manifest.md#the-object-store).
