// SPDX-License-Identifier: MPL-2.0

//! The user's surface and the inspectors, read over the machine's nodes between runs; nothing here moves the machine.
//! Each part of the panel comes from the node that answers it: the assembly's `BoardSurface` refuses a board where two
//! nodes declare one part. The network is the world's, read by the assembly. The lists (lights, displays, media, sound
//! streams, microphones, cameras, inspectors) are concatenated over the nodes in their order.

use alloc::vec::Vec;

use ngfxe_emu_core::StepNode;
use ngfxe_emu_core::inspect::{Inspect, Inspection, InspectorInfo};
use ngfxe_emu_core::surface::{
    Camera, FrameSource, Light, LightEdge, MediaView, Microphone, Panel, PhoneIo, SoundStream,
};

use crate::Machine;

impl<N: StepNode + PhoneIo> Machine<N> {
    /// The panel, each part from the node that answers it.
    #[must_use]
    pub fn panel(&self) -> Panel {
        self.nodes().iter().fold(Panel::default(), |p, n| p.or(n.panel()))
    }

    /// The lights every node models, as they are lit now, in node order, each with its node.
    #[must_use]
    pub fn lights(&self) -> Vec<(usize, Light)> {
        let mut out = Vec::new();
        let mut one = Vec::new();
        for (n, node) in self.nodes().iter().enumerate() {
            one.clear();
            node.lights(&mut one);
            out.extend(one.iter().map(|l| (n, *l)));
        }
        out
    }

    /// Drains every node's light changes since the last drain onto `out`, in node order, each with its node. Each
    /// node's oldest come first, stamped with that node's step count ([`PhoneIo::light_edges`]).
    pub fn light_edges(&mut self, out: &mut Vec<(usize, LightEdge)>) {
        let mut one = Vec::new();
        for (n, node) in self.nodes.iter_mut().enumerate() {
            one.clear();
            node.light_edges(&mut one);
            out.extend(one.iter().map(|e| (n, *e)));
        }
    }

    /// How many displays the machine's nodes serve.
    #[must_use]
    pub fn displays(&self) -> usize {
        self.nodes().iter().map(PhoneIo::displays).sum()
    }

    /// Display `i`, counting every node's in node order, with the node that serves it.
    #[must_use]
    pub fn display(&self, i: usize) -> Option<(usize, &dyn FrameSource)> {
        let mut i = i;
        for (n, node) in self.nodes().iter().enumerate() {
            let k = node.displays();
            if i < k {
                return node.display(i).map(|d| (n, d));
            }
            i -= k;
        }
        None
    }

    /// Item `i` of a list concatenated over the nodes (each node's `count` items, read by `get`), with its node and its
    /// index on that node.
    fn nth<T>(
        &self,
        i: usize,
        count: impl Fn(&N) -> usize,
        get: impl Fn(&N, usize) -> Option<T>,
    ) -> Option<(usize, usize, T)> {
        let mut i = i;
        for (n, node) in self.nodes().iter().enumerate() {
            let k = count(node);
            if i < k {
                return get(node, i).map(|t| (n, i, t));
            }
            i -= k;
        }
        None
    }

    /// How many sound streams the machine's nodes render.
    #[must_use]
    pub fn sounds(&self) -> usize {
        self.nodes().iter().map(PhoneIo::sounds).sum()
    }

    /// Sound stream `i`, counting every node's in node order, with its node and its index there.
    #[must_use]
    pub fn sound(&self, i: usize) -> Option<(usize, usize, SoundStream)> {
        self.nth(i, PhoneIo::sounds, PhoneIo::sound)
    }

    /// How many microphones the machine's nodes have.
    #[must_use]
    pub fn microphones(&self) -> usize {
        self.nodes().iter().map(PhoneIo::microphones).sum()
    }

    /// Microphone `i` as its node has it now, counting every node's in node order, with its node and its index there.
    #[must_use]
    pub fn microphone(&self, i: usize) -> Option<(usize, usize, Microphone)> {
        self.nth(i, PhoneIo::microphones, PhoneIo::microphone)
    }

    /// How many cameras the machine's nodes have.
    #[must_use]
    pub fn cameras(&self) -> usize {
        self.nodes().iter().map(PhoneIo::cameras).sum()
    }

    /// Camera `i`, counting every node's in node order, with its node and its index there.
    #[must_use]
    pub fn camera(&self, i: usize) -> Option<(usize, usize, Camera)> {
        self.nth(i, PhoneIo::cameras, PhoneIo::camera)
    }

    /// The media every node holds now, in node order, each with its node: views, read on demand.
    #[must_use]
    pub fn media(&self) -> Vec<(usize, MediaView<'_>)> {
        let mut out = Vec::new();
        for (n, node) in self.nodes().iter().enumerate() {
            out.extend((0..node.media()).filter_map(|i| node.medium(i)).map(|m| (n, m)));
        }
        out
    }
}

impl<N: StepNode + Inspect> Machine<N> {
    /// The inspectors every node has now, in node order, each with its node.
    #[must_use]
    pub fn inspectors(&self) -> Vec<(usize, InspectorInfo)> {
        let mut out = Vec::new();
        let mut one = Vec::new();
        for (n, node) in self.nodes().iter().enumerate() {
            one.clear();
            node.inspectors(&mut one);
            out.extend(one.iter().map(|i| (n, *i)));
        }
        out
    }

    /// Reads node `node`'s inspector `name` at `at`; `None` when it has none there now.
    #[must_use]
    pub fn inspect(&self, node: usize, at: &str, name: &str) -> Option<Inspection> {
        self.nodes().get(node)?.inspect(at, name)
    }
}
