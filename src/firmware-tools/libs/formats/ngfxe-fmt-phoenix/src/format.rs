// SPDX-License-Identifier: MPL-2.0

//! The registry handlers: one [`PhoenixFormat`] per container type (`phoenix.a0` … `phoenix.b3`) and the [`Container`]
//! they open.
//!
//! Probe: the header on the prefix (the type byte, `L ≥ 4`, `N ≤ 0xFFFF`, and the token walk where the prefix holds the
//! token area: `Exact` when it lands on `5 + L` with `N` tokens); `5 + L` past the end of a node is `Truncated`, never
//! "not this format". The 8-byte `algerase.fia` is `phoenix.a1`.
//!
//! Open: the whole container, bounded by the node limit, walked and checked. `A2`/`B2` carry no entries but one
//! `@flash:<space>` view per address space (`cpu`, `mm<n>`, `bt<k>`, `disk28-<id>`, `bb5-<asic>`), each a `Sparse` over
//! the container's own bytes with fill `0xFF`; a loader carries its `dataBin` as the entry `data.bin` (the Nokia
//! `A0`/`A1` payloads are the unbroken loader cipher, another format's business, never decrypted here).
//! A `B2` adds one `@part:<name>` view per BB5 partition that has an image ([`crate::bb5::PartView`]): its bytes from
//! where its image starts (the certificate's tail first when the data starts inside it, 0x3D0 measured; an OS image at
//! `+0x1000` or past the certificate from there), or, for a partition compressed in place, its bytes inflated, so
//! that a Symbian ROM or ROFS inside opens as its own format. A name two devices share is qualified with its space
//! (`@part:PRIMAPP.bb5-1`). An OS image or file system no certificate owns (a variant's ROFx, a core ROFS written
//! after the certified core, a user area's FAT, [`crate::bb5::Loose`]) is `@image:<space>.<address>`
//! (`@image:bb5-1.6f0000`).

use alloc::borrow::Cow;
use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use ngfxe_bytes::{Concat, Source, Window};
use ngfxe_fw_codec::deflate::{End, InflateFactory};
use ngfxe_fw_core::entry::{Entry, EntryOrigin, EntrySource, Name, PartRef, StreamSpec};
use ngfxe_fw_core::facet::{FacetKind, FacetSet};
use ngfxe_fw_core::format::{Candidate, Container, Format, Probe, ProbeFit, ViewContent, ViewDesc};
use ngfxe_fw_core::read;
use ngfxe_fw_core::{Check, CodecId, Diagnostic, Error, FormatId, OpCtx, Outcome};

use crate::bb5::{self, Bb5, PartView};
use crate::header::{ALGERASE, Kind, header_fields, walk_tokens};
use crate::model::Phoenix;
use crate::space::SpaceId;

/// The handler of one container type.
#[derive(Clone, Copy, Debug)]
pub struct PhoenixFormat(pub Kind);

/// A whole node's bytes: borrowed when the source is memory, whatever its length (`limit` bounds what is read into
/// memory here, and those bytes already are); read under `limit` otherwise (`ngfxe_fw_core::read::read_all`, which
/// holds a source in memory to the limit too).
///
/// # Errors
/// `Error::Limit` above the limit; `Error::NoMem`; what the source fails with.
pub(crate) fn whole_node(src: &Source, limit: u64) -> Result<Cow<'_, [u8]>, Error> {
    match src.as_slice() {
        Some(s) => Ok(Cow::Borrowed(s)),
        None => read::read_all(src, limit, "node bytes"),
    }
}

impl Format for PhoenixFormat {
    fn id(&self) -> FormatId {
        self.0.format_id()
    }

    fn priority(&self) -> i16 {
        10
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        if self.0 == Kind::A1 && p.len == ALGERASE.len() as u64 && p.head == ALGERASE {
            out.push(Candidate::new(self.id(), 90, ProbeFit::Exact).because("algerase.fia marker", Some(0..8)));
            return;
        }
        let Some(s) = header_fields(p.head) else { return };
        if s.kind != self.0 {
            return;
        }
        if s.payload_at() > p.len {
            out.push(
                Candidate::new(self.id(), 30, ProbeFit::Truncated)
                    .because("Phoenix header, 5 + L past the end", Some(0..9)),
            );
            return;
        }
        let cand = if s.payload_at() <= p.head.len() as u64 {
            let t = walk_tokens(p.head, &s);
            if t.count_ok && t.lands {
                Candidate::new(self.id(), 90, ProbeFit::Exact)
                    .because("N tokens walk onto 5 + L", Some(0..s.payload_at()))
            } else {
                Candidate::new(self.id(), 40, ProbeFit::Plausible)
                    .because("Phoenix header; the token walk does not land", Some(0..9))
            }
        } else {
            Candidate::new(self.id(), 60, ProbeFit::Plausible).because("Phoenix header", Some(0..9))
        };
        out.push(cand);
    }

    fn open(&self, src: &Source, _c: &Candidate, ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        let data = whole_node(src, ctx.limits.node_bytes)?;
        let model = Phoenix::parse(&data, ctx.limits)?;
        if model.kind != self.0 {
            return Err(read::bad_magic(self.id(), 0));
        }
        let bb5 = bb5::analyse(&model, &data);
        Ok(Box::new(PhoenixContainer::new(src.clone(), model).with_bb5(bb5)))
    }
}

/// An opened container.
struct PhoenixContainer {
    src: Source,
    model: Phoenix,
    entries: Vec<Entry>,
    views: Vec<ViewDesc>,
    /// The `@part:<name>` views after the `@flash` ones: `(name, ASIC, geometry)`; then the `@image:<space>.<address>`
    /// views of the images no certificate owns, as parts without a certificate prefix.
    parts: Vec<(String, u8, PartView)>,
    checks: Vec<Check>,
}

impl core::fmt::Debug for PhoenixContainer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("PhoenixContainer")
            .field("kind", &self.model.kind)
            .field("role", &self.model.role)
            .finish_non_exhaustive()
    }
}

/// The view argument of a space.
#[must_use]
pub fn space_arg(id: SpaceId) -> String {
    match id {
        SpaceId::Cpu => String::from("cpu"),
        SpaceId::MassMemory(d) => format!("mm{d}"),
        SpaceId::Bt(k) => format!("bt{k}"),
        SpaceId::Disk28(p) => format!("disk28-{p:02x}"),
        SpaceId::Bb5Dev(asic) => format!("bb5-{asic}"),
    }
}

impl PhoenixContainer {
    /// Wraps a parsed model over its source.
    #[must_use]
    fn new(src: Source, model: Phoenix) -> PhoenixContainer {
        let entries = model
            .data_bin()
            .map(|r| alloc::vec![Entry::file(Name::synthetic("data.bin"), r.end.saturating_sub(r.start))])
            .unwrap_or_default();
        let views = model
            .spaces
            .views
            .iter()
            .map(|v| ViewDesc {
                name: "flash",
                arg: Some(Cow::Owned(space_arg(v.id))),
                facets: FacetSet::EMPTY.with(FacetKind::Bytes).with(FacetKind::AddressSpace),
            })
            .collect();
        let checks = model.checks.clone();
        PhoenixContainer {
            src,
            model,
            entries,
            views,
            parts: Vec::new(),
            checks,
        }
    }

    /// Attaches a `B2` file's BB5 structure: its `@part:<name>` views and its checks (`Bb5F7Count`,
    /// `Bb5DataSha1`).
    #[must_use]
    fn with_bb5(mut self, bb5: Option<Box<Bb5>>) -> PhoenixContainer {
        if let Some(b) = &bb5 {
            for q in &b.partitions {
                if let Some(v) = &q.view {
                    // a name two devices share is qualified with its space (`@part:PRIMAPP.bb5-1`)
                    let shared = b.partitions.iter().filter(|o| o.name == q.name).count() > 1;
                    let arg = if shared {
                        format!("{}.{}", q.name, space_arg(SpaceId::Bb5Dev(q.dev.asic)))
                    } else {
                        q.name.clone()
                    };
                    self.parts.push((arg.clone(), q.dev.asic, v.clone()));
                    self.views.push(ViewDesc {
                        name: "part",
                        arg: Some(Cow::Owned(arg)),
                        facets: FacetSet::EMPTY.with(FacetKind::Bytes),
                    });
                }
            }
            for i in &b.images {
                let arg = format!("{}.{:x}", space_arg(SpaceId::Bb5Dev(i.dev.asic)), i.address);
                self.parts.push((
                    arg.clone(),
                    i.dev.asic,
                    PartView {
                        prefix: None,
                        at: i.address,
                        len: i.len,
                        inflated: None,
                        skip: 0,
                    },
                ));
                self.views.push(ViewDesc {
                    name: "image",
                    arg: Some(Cow::Owned(arg)),
                    facets: FacetSet::EMPTY.with(FacetKind::Bytes),
                });
            }
            self.checks.extend(b.checks());
        }
        self
    }

    /// The bytes of partition view `k`.
    fn part_view(&self, k: usize) -> Result<ViewContent, Error> {
        let (_, asic, pv) = self.parts.get(k).ok_or(Error::NotFound)?;
        let v = self.model.spaces.get(SpaceId::Bb5Dev(*asic)).ok_or(Error::NotFound)?;
        let space = v.source(&self.src)?;
        let off = pv.at.checked_sub(v.base).ok_or(Error::NotFound)?;
        let end = off.saturating_add(pv.len);
        let head = pv.prefix.clone().unwrap_or(0..0);
        let head_len = head.end.saturating_sub(head.start);
        let window: Source = if head_len == 0 {
            Arc::new(Window::new(space, off, pv.len)?)
        } else {
            Arc::new(Concat::new(alloc::vec![
                (self.src.clone(), head.clone()),
                (space, off..end)
            ])?)
        };
        let mut parts = Vec::new();
        if head_len > 0 {
            parts.push((PartRef::SelfSource, head, 0));
        }
        parts.extend(
            v.runs
                .iter()
                .filter(|r| r.range.end > off && r.range.start < end)
                .map(|r| {
                    let lo = r.range.start.max(off);
                    let hi = r.range.end.min(end);
                    (
                        PartRef::SelfSource,
                        r.file_off.saturating_add(lo.saturating_sub(r.range.start))
                            ..r.file_off.saturating_add(hi.saturating_sub(r.range.start)),
                        lo.saturating_sub(off).saturating_add(head_len),
                    )
                }),
        );
        let origin = EntryOrigin::Assembled { parts };
        let source = match pv.inflated {
            None => EntrySource::Bytes(window),
            Some(len) => EntrySource::Stream(StreamSpec {
                len: len.saturating_sub(pv.skip),
                codec: CodecId::DEFLATE,
                // the partition's stated length, the bytes before the view's start dropped
                factory: Box::new(InflateFactory::new(
                    window,
                    len,
                    End::Cut { skip: pv.skip },
                    "bb5.inflate",
                )),
            }),
        };
        Ok(ViewContent {
            source: Some(source),
            origin,
            container: None,
        })
    }
}

impl Container for PhoenixContainer {
    fn entries(&self) -> &[Entry] {
        &self.entries
    }

    fn open_entry(&self, i: usize, _ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error> {
        let r = self.model.data_bin().filter(|_| i == 0).ok_or(Error::NotFound)?;
        let w: Source = Arc::new(Window::new(self.src.clone(), r.start, r.end.saturating_sub(r.start))?);
        Ok((EntrySource::Bytes(w), EntryOrigin::Window { offset: r.start }))
    }

    fn diagnostics(&self) -> &[Diagnostic] {
        &self.model.diagnostics
    }

    fn checks(&self) -> &[Check] {
        &self.checks
    }

    fn views(&self) -> &[ViewDesc] {
        &self.views
    }

    fn open_view(&self, i: usize, arg: Option<&str>, _ctx: &OpCtx<'_>) -> Result<ViewContent, Error> {
        let flash = self.model.spaces.views.len();
        if let Some(k) = i.checked_sub(flash) {
            if let (Some(a), Some((name, _, _))) = (arg, self.parts.get(k))
                && a != name
            {
                return Err(Error::NotFound);
            }
            return self.part_view(k);
        }
        let v = self.model.spaces.views.get(i).ok_or(Error::NotFound)?;
        if let Some(a) = arg
            && a != space_arg(v.id)
        {
            return Err(Error::NotFound);
        }
        let source = v.source(&self.src)?;
        let parts = v
            .runs
            .iter()
            .map(|r| {
                (
                    PartRef::SelfSource,
                    r.file_off..r.file_off.saturating_add(r.range.end.saturating_sub(r.range.start)),
                    r.range.start,
                )
            })
            .collect();
        Ok(ViewContent {
            source: Some(EntrySource::Bytes(source)),
            origin: EntryOrigin::Assembled { parts },
            container: None,
        })
    }

    fn outcome(&self) -> Outcome {
        self.model.outcome()
    }
}
