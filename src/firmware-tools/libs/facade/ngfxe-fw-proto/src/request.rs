// SPDX-License-Identifier: MPL-2.0

//! Requests: what a surface asks of the engine, addressed by VFS path.

use alloc::string::String;

use serde::{Deserialize, Serialize};

/// A request id: assigned by the sender, unique per connection, never reused (public).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ReqId(pub u64);

/// A half-open range of a node's bytes, relative to the node (public).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ByteRange {
    /// The first byte.
    pub start: u64,
    /// One past the last byte.
    pub end: u64,
}

impl ByteRange {
    /// `start..end`.
    #[must_use]
    pub const fn new(start: u64, end: u64) -> ByteRange {
        ByteRange { start, end }
    }

    /// Its length (0 when inverted).
    #[must_use]
    pub const fn len(&self) -> u64 {
        self.end.saturating_sub(self.start)
    }

    /// Whether it holds no byte.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.end <= self.start
    }

    /// Whether `off` lies inside it.
    #[must_use]
    pub const fn contains(&self, off: u64) -> bool {
        self.start <= off && off < self.end
    }
}

/// A page of a list: `limit` items from `offset` (public).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Page {
    /// The first item.
    pub offset: u64,
    /// At most this many.
    pub limit: u32,
}

impl Page {
    /// The first `limit` items.
    #[must_use]
    pub const fn first(limit: u32) -> Page {
        Page { offset: 0, limit }
    }
}

impl Default for Page {
    /// The first 1,000 items (the default page).
    fn default() -> Self {
        Page::first(1_000)
    }
}

/// What a root is opened from.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum RootSpec {
    /// A host file, by path (private; native surfaces only: the surface opens it, the engine never touches the host).
    HostPath {
        /// The path.
        path: String,
    },
    /// A file handed over out of band (the web: a `File` handle posted beside the request, never its bytes), under
    /// the name the root takes (private).
    File {
        /// The root's name.
        name: String,
        /// Which of the request's out-of-band handles.
        handle: u32,
    },
}

/// Which lane a request runs in: interactive requests are small and latest-wins; jobs are throughput work with progress
/// and cancellation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lane {
    /// Opening, listing, reading a page, identifying, a die's map.
    Interactive,
    /// A node's bytes whole.
    Job,
}

/// A request (the studio's slice). Every `path` is a canonical VFS path (private: it starts at a host root).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Request {
    /// What the engine behind the transport offers ([`crate::Capabilities`]).
    Capabilities,
    /// Opens a root; answers its record, interpreted.
    Open {
        /// Where from.
        root: RootSpec,
    },
    /// Closes a root and every node under it.
    Close {
        /// The root's path.
        path: String,
    },
    /// A node's record, interpreted (forcing: probes and opens it), with its child count.
    Info {
        /// The node.
        path: String,
    },
    /// A page of a node's children (views first, then entries), as records that are not interpreted unless they
    /// already were: a listing never probes a child, the caller asks [`Request::Info`] for the rows it shows.
    Children {
        /// The node.
        path: String,
        /// Which children.
        page: Page,
    },
    /// A range of a node's bytes (at most the engine's `max_read`, [`crate::Capabilities::max_read`]), with the holes
    /// that range crosses.
    Read {
        /// The node.
        path: String,
        /// The range; clamped to the node and to `max_read`.
        range: ByteRange,
    },
    /// What `ngfxe-fw identify` says of the node ([`crate::IdentifyRecord`]).
    Identify {
        /// The node.
        path: String,
    },
    /// A DCT-4 MCU image's or die's map and the die checks ([`crate::DieReport`]).
    Die {
        /// The node.
        path: String,
    },
    /// The files of a phone's flash image ([`crate::PhoneFiles`]).
    Files {
        /// The image's node.
        path: String,
    },
    /// The records and pages of a phone's flash image ([`crate::PhoneRecords`]): their headers, never their bytes.
    Records {
        /// The image's node.
        path: String,
    },
    /// What a range of a phone's flash image, or of one of its records, is made of ([`crate::Structure`]).
    Structure {
        /// The node.
        path: String,
        /// The range (at most 64 KiB of it is answered).
        range: ByteRange,
    },
    /// Two phones' flash images, or one phone's at two times, held against each other ([`crate::PhoneCompare`]).
    Compare {
        /// The first image's node.
        a: String,
        /// The second's.
        b: String,
    },
    /// Every file of a phone's flash image in one archive (a job). Deleted files and older copies are never in it.
    SaveAll {
        /// The image's node.
        path: String,
        /// With the files that came with the phone.
        prebuilt: bool,
    },
    /// The node's bytes, or a range of them, whole for a file (a job: progress, cancellation).
    Export {
        /// The node.
        path: String,
        /// A range of the node (none: all of it).
        #[serde(default)]
        range: Option<ByteRange>,
    },
}

impl Request {
    /// Its lane.
    #[must_use]
    pub const fn lane(&self) -> Lane {
        match self {
            Request::Export { .. } | Request::SaveAll { .. } => Lane::Job,
            _ => Lane::Interactive,
        }
    }

    /// The node it addresses, when it addresses one.
    #[must_use]
    pub fn path(&self) -> Option<&str> {
        match self {
            Request::Capabilities | Request::Open { .. } => None,
            Request::Close { path }
            | Request::Info { path }
            | Request::Children { path, .. }
            | Request::Read { path, .. }
            | Request::Identify { path }
            | Request::Die { path }
            | Request::Files { path }
            | Request::Records { path }
            | Request::SaveAll { path, .. }
            | Request::Structure { path, .. }
            | Request::Compare { b: path, .. }
            | Request::Export { path, .. } => Some(path),
        }
    }

    /// Its method's name (public), for logs and progress lines.
    #[must_use]
    pub const fn method(&self) -> &'static str {
        match self {
            Request::Capabilities => "capabilities",
            Request::Open { .. } => "open",
            Request::Close { .. } => "close",
            Request::Info { .. } => "info",
            Request::Children { .. } => "children",
            Request::Read { .. } => "read",
            Request::Identify { .. } => "identify",
            Request::Die { .. } => "die",
            Request::Files { .. } => "files",
            Request::Records { .. } => "records",
            Request::SaveAll { .. } => "save_all",
            Request::Structure { .. } => "structure",
            Request::Compare { .. } => "compare",
            Request::Export { .. } => "export",
        }
    }
}

/// A request on the wire: `{"schema":"ngfxe.fw.request/1","id":7,"request":{"method":"children","params":{…}}}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestEnvelope {
    /// Always [`crate::schema::REQUEST`].
    pub schema: String,
    /// The sender's id for it.
    pub id: ReqId,
    /// The request.
    pub request: Request,
}

impl RequestEnvelope {
    /// `request` as `id`.
    #[must_use]
    pub fn new(id: ReqId, request: Request) -> RequestEnvelope {
        RequestEnvelope {
            schema: String::from(crate::schema::REQUEST),
            id,
            request,
        }
    }
}
