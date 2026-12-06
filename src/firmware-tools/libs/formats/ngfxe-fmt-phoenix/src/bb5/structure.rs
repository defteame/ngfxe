// SPDX-License-Identifier: MPL-2.0

//! A `B2` file's BB5 structure read: its tokens with their BB5 meanings ([`Tokens::of`]), then the whole of
//! [`Bb5::of`]: the embedded loaders, the blocks by type and device, the certificates, the TOC, the partitions with
//! their images, views and data hashes, the loose images.

use super::*;

impl Tokens {
    /// Reads the tokens of `p` (a `B2` container).
    #[must_use]
    pub fn of(p: &Phoenix) -> Tokens {
        let mut t = Tokens::default();
        for tok in &p.tokens.tokens {
            let v = tok.bytes(&p.head);
            t.order.push((tok.id, tok.value.end.saturating_sub(tok.value.start)));
            match tok.id {
                0xC2 => t.platform = Some(asciiz(v)),
                0xC3 => t.algorithm = Some(asciiz(v)),
                0xE6 if v.len() == 4 => t.time = be_u32(v, 0),
                0xF4 => t.tool.push(asciiz(v)),
                0xD4 => t.asic = sized_entries(v),
                0xC8 => match erase_entries(v) {
                    Some(e) => t.erase = e,
                    None => t.erase_raw = true,
                },
                0xF7 if v.len() == 6 => {
                    t.records =
                        be_u32(v, 0).map(|n| (n, v.get(4).copied().unwrap_or(0), v.get(5).copied().unwrap_or(0)));
                }
                0xF3 => t.loader = Some(tok.value.clone()),
                0xFA => t.algorithm_file = Some(tok.value.clone()),
                0xED => {
                    t.names = v
                        .get(1..)
                        .unwrap_or_default()
                        .chunks(13)
                        .map(asciiz)
                        .filter(|s| !s.is_empty())
                        .collect();
                }
                0xE7 => t.ape_type = Some(asciiz(v)),
                0xE8 => t.ape_algorithm = Some(asciiz(v)),
                0xE1 => t.ape_hw = sized_entries(v),
                _ => {}
            }
        }
        t
    }
}

fn space_of(p: &Phoenix, dev: Dev) -> Option<&SpaceView> {
    p.spaces.get(SpaceId::Bb5Dev(dev.asic))
}

impl Bb5 {
    /// Reads the BB5 structure of `p`, a parsed `B2` container over `data` (the whole file).
    #[must_use]
    pub fn of(p: &Phoenix, data: &[u8]) -> Bb5 {
        let tokens = Tokens::of(p);
        let loader = tokens.loader.as_ref().and_then(|r| embedded(&p.head, r));
        let algorithm_file = tokens.algorithm_file.as_ref().and_then(|r| embedded(&p.head, r));
        let mut blocks: Vec<((u8, u8, Dev), usize, u64)> = Vec::new();
        let mut odd_headers = 0usize;
        let mut certs = Vec::new();
        for (i, r) in p.records().iter().enumerate() {
            let Some(h) = block_header(r) else {
                odd_headers = odd_headers.saturating_add(1);
                continue;
            };
            let key = (h.ctype, h.block, h.dev);
            match blocks.iter_mut().find(|b| b.0 == key) {
                Some(b) => {
                    b.1 = b.1.saturating_add(1);
                    b.2 = b.2.saturating_add(r.len());
                }
                None => blocks.push((key, 1, r.len())),
            }
            if let Body::Bb5Cert { .. } = r.body {
                let at = usize::try_from(r.at).unwrap_or(usize::MAX);
                let hdr = data.get(at..).unwrap_or_default();
                let payload = usize::try_from(r.payload.start)
                    .ok()
                    .zip(usize::try_from(r.payload.end).ok())
                    .and_then(|(a, b)| data.get(a..b))
                    .unwrap_or_default();
                certs.push(Cert {
                    record: i,
                    block: h.block,
                    name: hdr.get(0x18..0x24).map(asciiz).unwrap_or_default(),
                    dev: h.dev,
                    address: h.address,
                    len: h.len,
                    key: bytes_at(hdr, 4).unwrap_or([0; 20]),
                    content: cert_content(payload),
                    payload: r.payload.clone(),
                });
            }
        }
        blocks.sort_by_key(|b| b.0);
        let toc = find_toc(p, data, &certs);
        let mut partitions: Vec<Partition> = Vec::new();
        for c in &certs {
            if c.address == u32::MAX {
                continue;
            }
            if let Some(q) = partitions
                .iter_mut()
                .find(|q| q.dev == c.dev && q.address == u64::from(c.address))
            {
                q.certs = q.certs.saturating_add(1);
                continue;
            }
            let size = toc
                .as_ref()
                .and_then(|t| t.entries.iter().find(|e| e.address == u64::from(c.address)))
                .map(|e| e.size);
            partitions.push(Partition {
                name: c.name.clone(),
                dev: c.dev,
                address: u64::from(c.address),
                size,
                certs: 1,
                written: 0,
                image: Image::Empty,
                image_1000: Image::Empty,
                deflated: false,
                os: None,
                stored: Stored::Plain,
                sha1: Vec::new(),
                view: None,
            });
        }
        // a partition ends at its TOC size, else at the next partition of its device, else at the space's end
        let mut bounds: Vec<(Dev, u64)> = partitions.iter().map(|q| (q.dev, q.address)).collect();
        bounds.sort_unstable();
        for q in &mut partitions {
            let Some(v) = space_of(p, q.dev) else { continue };
            let cert = certs
                .iter()
                .find(|c| c.dev == q.dev && u64::from(c.address) == q.address);
            let common = cert.and_then(|c| match &c.content {
                CertContent::Common(x) => Some(x.clone()),
                _ => None,
            });
            let payload = cert
                .and_then(|c| {
                    let a = usize::try_from(c.payload.start).ok()?;
                    let b = usize::try_from(c.payload.end).ok()?;
                    data.get(a..b)
                })
                .unwrap_or_default();
            let pb = PartBytes {
                v,
                data,
                base: q.address,
                cert: payload,
            };
            // the data starts at the common header's `start` (inside the certificate part when below its length),
            // else past the certificate
            let cert_len = payload.len() as u64;
            let start = common.as_ref().map_or(cert_len, |c| u64::from(c.start));
            let data_at = q.address.saturating_add(start.max(cert_len));
            let limit = match q.size {
                Some(sz) => q.address.saturating_add(u64::from(sz)),
                None => bounds
                    .iter()
                    .find(|(d, a)| *d == q.dev && *a > q.address)
                    .map_or_else(|| v.base.saturating_add(v.len), |(_, a)| *a),
            };
            q.written = v
                .runs
                .iter()
                .map(|r| {
                    let lo = r.range.start.saturating_add(v.base).max(data_at);
                    let hi = r.range.end.saturating_add(v.base).min(limit.max(data_at));
                    hi.saturating_sub(lo)
                })
                .sum();
            q.image = Image::of(&pb.read(start, 0x200));
            q.image_1000 = Image::of(&v.read(data, q.address.saturating_add(0x1000), 0x200));
            q.deflated = q.name.contains('*') && looks_deflated(&pb.read(start, 64 << 10));
            if q.deflated {
                q.image = Image::Deflate;
            }
            q.stored = match (q.name.contains('*'), q.deflated) {
                (_, true) => Stored::Deflated,
                (true, false) => Stored::Other,
                (false, false) => Stored::Plain,
            };
            let mut took = None;
            if let Some(c) = &common {
                let input_max = limit.saturating_sub(q.address.saturating_add(start));
                (q.sha1, took) = verify(&pb, c, q.stored, input_max);
            }
            // an OS image at 0x1000 or at the end of the certificate, in the uncompressed data
            let head = if q.deflated {
                inflate_head(&pb.read(start, 64 << 10), 0x1200)
            } else {
                Vec::new()
            };
            let image_at = |o: u64| -> Image {
                if !q.deflated {
                    return Image::of(&pb.read(o, 0x200));
                }
                let from = usize::try_from(o.saturating_sub(start)).unwrap_or(usize::MAX);
                Image::of(head.get(from..).unwrap_or_default())
            };
            q.os = [0x1000, cert_len]
                .into_iter()
                .filter(|&o| o >= start)
                .map(|o| (o, image_at(o)))
                .find(|(_, k)| is_os(*k));
            // the certificate's bytes from `from`, when it lies inside the certificate
            let tail = |from: u64| {
                cert.filter(|_| from < cert_len)
                    .map(|c| c.payload.start.saturating_add(from)..c.payload.end)
            };
            let (at, prefix, skip) = match q.os {
                Some((o, _)) if !q.deflated => (q.address.saturating_add(o.max(cert_len)), tail(o), 0),
                Some((o, _)) => (data_at, tail(start), o.saturating_sub(start)),
                None => (data_at, tail(start), 0),
            };
            let inflated = q
                .deflated
                .then(|| {
                    common
                        .as_ref()
                        .filter(|c| c.last != 0)
                        .map(|c| u64::from(c.last).saturating_add(1).saturating_sub(u64::from(c.start)))
                })
                .flatten()
                .filter(|&n| n > skip);
            // without a TOC size, a partition ends where its certificate's hashes do (a compressed one where its
            // stream's input did), so an image written after it is not taken for its tail
            let certified = match took {
                Some(n) => Some(q.address.saturating_add(start).saturating_add(n)),
                None => q
                    .sha1
                    .iter()
                    .map(|h| q.address.saturating_add(u64::from(h.range.end)).saturating_add(1))
                    .max(),
            };
            let end = match certified {
                Some(e) if took.is_some() || q.size.is_none() => e.min(limit),
                _ => limit,
            };
            if q.written > 0 && end > at && (!q.deflated || inflated.is_some()) {
                q.view = Some(PartView {
                    prefix,
                    at,
                    len: end
                        .saturating_sub(at)
                        .min(v.base.saturating_add(v.len).saturating_sub(at)),
                    inflated,
                    skip,
                });
            }
        }
        let first_image = bb5_views(p)
            .map(|(asic, v)| (dev_of(p, asic), v.base, Image::of(&v.read(data, v.base, 0x200))))
            .collect();
        let images = loose_images(p, data, &partitions);
        Bb5 {
            tokens,
            loader,
            algorithm_file,
            blocks,
            odd_headers,
            certs,
            toc,
            partitions,
            first_image,
            images,
        }
    }
}
