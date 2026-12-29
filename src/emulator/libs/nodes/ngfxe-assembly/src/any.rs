// SPDX-License-Identifier: MPL-2.0

//! [`AnyNode`]: the machine's node type, an enum over the enabled node crates, so dispatch is one `match` per call and
//! the CPU→bus path stays monomorphic inside the node. Each arm comes with its node crate's feature (`node-<slug>`);
//! with no node crate the enum is uninhabited and every forwarded call unreachable.

#![cfg_attr(
    not(any(feature = "node-upp", feature = "node-tiku", feature = "node-wd2")),
    allow(
        unused_variables,
        reason = "a build with no node crate forwards nothing: no node is ever held"
    )
)]

#[cfg(any(feature = "node-upp", feature = "node-tiku", feature = "node-wd2"))]
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

#[cfg(feature = "joined")]
use ngfxe_emu_core::NodeRun;
use ngfxe_emu_core::surface::{
    Applied, BuzzerTone, Camera, CameraScene, HostPort, Input, Light, LightEdge, Microphone, Panel, ReportAsk,
    ReportSection, RtcBackup, SoundStream, SurfaceParts, Switch,
};
use ngfxe_emu_core::{
    AgentId, AgentInfo, DiagEvent, FrameSource, Inspect, Inspection, InspectorInfo, Jump, LinkItem, MediaView, Node,
    NodeClock, PhoneIo, Plain, PortId, PowerMode, PowerNote, PowerWake, ResetNote, RunExit, SectionDecl, StepNode,
    Time, TraceCounts, TraceStart, XlatCaches,
};
#[cfg(any(feature = "node-tiku", feature = "node-wd2"))]
use ngfxe_emu_machine::Layout;
use ngfxe_emu_state::Visitor;
#[cfg(feature = "node-omap1")]
use ngfxe_node_omap1::Omap1Node;
#[cfg(feature = "node-tiku")]
use ngfxe_node_tiku::TikuNode;
#[cfg(feature = "node-upp")]
use ngfxe_node_upp::UppNode;
#[cfg(feature = "node-wd2")]
use ngfxe_node_wd2::Wd2Node;

#[cfg(feature = "joined")]
use crate::absent::AbsentNode;

/// Every node a machine of this build can hold. Boxed: a node by value makes every frame that moves one large
/// (`clippy::large_stack_frames`).
pub enum AnyNode {
    /// A UPP8M node (RH-20, RM-37).
    #[cfg(feature = "node-upp")]
    Upp(Box<UppNode>),
    /// A TIKU node (RH-12).
    #[cfg(feature = "node-tiku")]
    Tiku(Box<TikuNode>),
    /// A WD2 node (RH-51), being brought up.
    #[cfg(feature = "node-wd2")]
    Wd2(Box<Wd2Node>),
    /// An OMAP1 node (the 9500's application engine), beside the step node alone.
    #[cfg(feature = "node-omap1")]
    Omap1(Box<Omap1Node>),
    /// The place of a node declared absent, beside the step node.
    #[cfg(feature = "joined")]
    Absent(Box<AbsentNode>),
    /// A build with no node crate holds no node (uninhabited).
    #[cfg(not(any(feature = "node-upp", feature = "node-tiku", feature = "node-wd2")))]
    None(core::convert::Infallible),
}

#[cfg(feature = "node-upp")]
impl AnyNode {
    /// The UPP node.
    #[must_use]
    pub fn upp(&self) -> Option<&UppNode> {
        match self {
            AnyNode::Upp(n) => Some(n.as_ref()),
            #[cfg(feature = "node-tiku")]
            AnyNode::Tiku(_) => None,
            #[cfg(feature = "node-wd2")]
            AnyNode::Wd2(_) => None,
            #[cfg(feature = "node-omap1")]
            AnyNode::Omap1(_) => None,
            #[cfg(feature = "joined")]
            AnyNode::Absent(_) => None,
        }
    }

    /// The UPP node, mutably.
    pub fn upp_mut(&mut self) -> Option<&mut UppNode> {
        match self {
            AnyNode::Upp(n) => Some(n.as_mut()),
            #[cfg(feature = "node-tiku")]
            AnyNode::Tiku(_) => None,
            #[cfg(feature = "node-wd2")]
            AnyNode::Wd2(_) => None,
            #[cfg(feature = "node-omap1")]
            AnyNode::Omap1(_) => None,
            #[cfg(feature = "joined")]
            AnyNode::Absent(_) => None,
        }
    }
}

/// The machine's snapshot layout: the UPP node's flat format, or the TIKU or WD2 node's sections under its id.
#[cfg(any(feature = "node-tiku", feature = "node-wd2"))]
pub(crate) fn layout(node: &AnyNode) -> Layout {
    match node {
        #[cfg(feature = "node-tiku")]
        AnyNode::Tiku(_) => Layout::Tree {
            node_prefixes: alloc::vec![String::from(ngfxe_node_tiku::NODE)],
        },
        #[cfg(feature = "node-wd2")]
        AnyNode::Wd2(_) => Layout::Tree {
            node_prefixes: alloc::vec![String::from(ngfxe_node_wd2::NODE)],
        },
        #[cfg(feature = "node-upp")]
        AnyNode::Upp(_) => Layout::Flat,
        // never a machine's one node
        #[cfg(feature = "node-omap1")]
        AnyNode::Omap1(_) => Layout::Flat,
        #[cfg(feature = "joined")]
        AnyNode::Absent(_) => Layout::Flat,
    }
}

/// One call forwarded to the node `$s` holds, as `$n`: one arm per enabled node crate.
macro_rules! each {
    ($s:expr, $n:ident => $e:expr) => {
        match $s {
            #[cfg(feature = "node-upp")]
            AnyNode::Upp($n) => $e,
            #[cfg(feature = "node-tiku")]
            AnyNode::Tiku($n) => $e,
            #[cfg(feature = "node-wd2")]
            AnyNode::Wd2($n) => $e,
            #[cfg(feature = "node-omap1")]
            AnyNode::Omap1($n) => $e,
            #[cfg(feature = "joined")]
            AnyNode::Absent($n) => $e,
            #[cfg(not(any(feature = "node-upp", feature = "node-tiku", feature = "node-wd2")))]
            AnyNode::None(never) => match *never {},
        }
    };
}

impl Node for AnyNode {
    fn agents(&self) -> &[AgentInfo] {
        each!(self, n => n.agents())
    }
    fn run_agent(&mut self, a: AgentId, limit: Time) -> RunExit {
        each!(self, n => n.run_agent(a, limit))
    }
    fn kind(&self) -> &'static str {
        each!(self, n => n.kind())
    }
    fn device_phase(&mut self, now: Time) {
        each!(self, n => n.device_phase(now));
    }
    fn next_due(&self) -> Time {
        each!(self, n => n.next_due())
    }
    fn sections(&self) -> &[SectionDecl] {
        each!(self, n => n.sections())
    }
    fn visit_section(&mut self, index: usize, v: &mut dyn Visitor) {
        each!(self, n => n.visit_section(index, v));
    }
    fn gone_sections(&self) -> Vec<(u8, ngfxe_emu_core::Leaf)> {
        each!(self, n => n.gone_sections())
    }
    fn visit_gone(&mut self, key: u8, v: &mut dyn Visitor) {
        each!(self, n => n.visit_gone(key, v));
    }
    fn loaded(&mut self) {
        each!(self, n => n.loaded());
    }
    fn settle(&mut self) {
        each!(self, n => n.settle());
    }
    fn keep_whole(&mut self, on: bool) {
        each!(self, n => n.keep_whole(on));
    }
    fn take_diags(&mut self, out: &mut Vec<DiagEvent>) {
        each!(self, n => n.take_diags(out));
    }
    fn take_sends(&mut self, out: &mut Vec<(PortId, LinkItem)>) {
        each!(self, n => n.take_sends(out));
    }
    fn deliver(&mut self, port: PortId, item: LinkItem) {
        each!(self, n => n.deliver(port, item));
    }
    fn machine_sections_at(&self) -> usize {
        each!(self, n => n.machine_sections_at())
    }
}

/// The user's surface, forwarded to the node.
impl PhoneIo for AnyNode {
    fn input(&mut self, input: &Input) -> Applied {
        each!(self, n => n.input(input))
    }
    fn answers(&self) -> SurfaceParts {
        each!(self, n => n.answers())
    }
    fn panel(&self) -> Panel {
        each!(self, n => n.panel())
    }
    fn lights(&self, out: &mut Vec<Light>) {
        each!(self, n => n.lights(out));
    }
    fn light_edges(&mut self, out: &mut Vec<LightEdge>) {
        each!(self, n => n.light_edges(out));
    }
    fn displays(&self) -> usize {
        each!(self, n => n.displays())
    }
    fn display(&self, i: usize) -> Option<&dyn FrameSource> {
        each!(self, n => n.display(i))
    }
    fn media(&self) -> usize {
        each!(self, n => n.media())
    }
    fn medium(&self, i: usize) -> Option<MediaView<'_>> {
        each!(self, n => n.medium(i))
    }
    fn sounds(&self) -> usize {
        each!(self, n => PhoneIo::sounds(&**n))
    }
    fn sound(&self, i: usize) -> Option<SoundStream> {
        each!(self, n => PhoneIo::sound(&**n, i))
    }
    fn microphones(&self) -> usize {
        each!(self, n => PhoneIo::microphones(&**n))
    }
    fn microphone(&self, i: usize) -> Option<Microphone> {
        each!(self, n => PhoneIo::microphone(&**n, i))
    }
    fn cameras(&self) -> usize {
        each!(self, n => PhoneIo::cameras(&**n))
    }
    fn camera(&self, i: usize) -> Option<Camera> {
        each!(self, n => PhoneIo::camera(&**n, i))
    }
    fn tick_outputs(&mut self) {
        each!(self, n => PhoneIo::tick_outputs(&mut **n));
    }
    fn render_sound(&mut self, stream: usize, sink: &mut dyn FnMut(&[i16])) {
        each!(self, n => PhoneIo::render_sound(&mut **n, stream, sink));
    }
    fn sound_samples(&self, stream: usize) -> u64 {
        each!(self, n => PhoneIo::sound_samples(&**n, stream))
    }
    fn host_ports(&self, out: &mut Vec<HostPort>) {
        each!(self, n => PhoneIo::host_ports(&**n, out));
    }
    fn port_send(&mut self, port: usize, bytes: &[u8]) -> usize {
        each!(self, n => PhoneIo::port_send(&mut **n, port, bytes))
    }
    fn port_recv(&mut self, port: usize, out: &mut [u8]) -> usize {
        each!(self, n => PhoneIo::port_recv(&mut **n, port, out))
    }
    fn port_pending(&self, port: usize) -> u32 {
        each!(self, n => PhoneIo::port_pending(&**n, port))
    }
    fn switch(&self, id: u16) -> Option<u8> {
        each!(self, n => PhoneIo::switch(&**n, id))
    }
    fn waited_us(&self) -> Option<u64> {
        each!(self, n => PhoneIo::waited_us(&**n))
    }
    fn left_out(&self) -> Option<u64> {
        each!(self, n => PhoneIo::left_out(&**n))
    }
    fn sound_stopped(&self) -> bool {
        each!(self, n => PhoneIo::sound_stopped(&**n))
    }
    fn port_live(&self, port: usize) -> bool {
        each!(self, n => PhoneIo::port_live(&**n, port))
    }
    fn sound_wants(&mut self, out: &mut Vec<[u8; 32]>) {
        each!(self, n => PhoneIo::sound_wants(&mut **n, out));
    }
    fn sounds_waiting(&mut self, out: &mut Vec<[u8; 32]>) {
        each!(self, n => PhoneIo::sounds_waiting(&mut **n, out));
    }
    fn sound_supply(&mut self, sha256: [u8; 32], content: &ngfxe_emu_core::surface::SoundContent) -> bool {
        each!(self, n => PhoneIo::sound_supply(&mut **n, sha256, content))
    }
    fn set_mic_live(&mut self, mic: usize, live: bool) -> bool {
        each!(self, n => PhoneIo::set_mic_live(&mut **n, mic, live))
    }
    fn mic_push(&mut self, mic: usize, samples: &[i16], target: u64) -> bool {
        each!(self, n => PhoneIo::mic_push(&mut **n, mic, samples, target))
    }
    fn mic_restart(&mut self, mic: usize) {
        each!(self, n => PhoneIo::mic_restart(&mut **n, mic));
    }
    fn mic_level(&self, mic: usize) -> Option<u16> {
        each!(self, n => PhoneIo::mic_level(&**n, mic))
    }
    fn rtc(&self) -> Option<RtcBackup> {
        each!(self, n => PhoneIo::rtc(&**n))
    }
    fn memory_card_changes(&self) -> Option<u64> {
        each!(self, n => PhoneIo::memory_card_changes(&**n))
    }
    fn memory_card(&self) -> Option<ngfxe_card::Image> {
        each!(self, n => PhoneIo::memory_card(&**n))
    }
    fn disk_changes(&self) -> Option<u64> {
        each!(self, n => PhoneIo::disk_changes(&**n))
    }
    fn disk(&self) -> Option<ngfxe_card::disk::Disk> {
        each!(self, n => PhoneIo::disk(&**n))
    }
    fn sim_card(&self) -> Option<Vec<u8>> {
        each!(self, n => PhoneIo::sim_card(&**n))
    }
    fn lay_sim_card(&mut self, kept: &[u8]) -> Result<bool, &'static str> {
        each!(self, n => PhoneIo::lay_sim_card(&mut **n, kept))
    }
    fn set_camera_scene(&mut self, camera: usize, scene: CameraScene) -> bool {
        each!(self, n => PhoneIo::set_camera_scene(&mut **n, camera, scene))
    }
    fn camera_reads(&self, camera: usize) -> u64 {
        each!(self, n => PhoneIo::camera_reads(&**n, camera))
    }
    fn camera_large(&self, camera: usize) -> bool {
        each!(self, n => PhoneIo::camera_large(&**n, camera))
    }
    fn camera_preview(&self, camera: usize, width: u32, height: u32, rgb: &mut [u8]) -> bool {
        each!(self, n => PhoneIo::camera_preview(&**n, camera, width, height, rgb))
    }
    fn buzzer_tone(&self) -> Option<BuzzerTone> {
        each!(self, n => PhoneIo::buzzer_tone(&**n))
    }
    fn set_buzzer_tone(&mut self, tone: BuzzerTone) -> bool {
        each!(self, n => PhoneIo::set_buzzer_tone(&mut **n, tone))
    }
    fn speed_switches(&self) -> &'static [&'static str] {
        each!(self, n => PhoneIo::speed_switches(&**n))
    }
    fn app_speed_switches(&self) -> &'static [&'static str] {
        each!(self, n => PhoneIo::app_speed_switches(&**n))
    }
    fn set_speed(&mut self, name: &str, on: bool) -> bool {
        each!(self, n => PhoneIo::set_speed(&mut **n, name, on))
    }
    fn set_switch(&mut self, switch: Switch) -> bool {
        each!(self, n => PhoneIo::set_switch(&mut **n, switch))
    }
    fn report(&mut self, ask: &ReportAsk<'_>, out: &mut Vec<ReportSection>) {
        each!(self, n => PhoneIo::report(&mut **n, ask, out));
    }
    fn take_xlat_caches(&mut self) -> Option<XlatCaches> {
        each!(self, n => PhoneIo::take_xlat_caches(&mut **n))
    }
    fn put_xlat_caches(&mut self, caches: XlatCaches) -> Result<(), XlatCaches> {
        each!(self, n => PhoneIo::put_xlat_caches(&mut **n, caches))
    }
    fn xlat_queued(&self) -> usize {
        each!(self, n => PhoneIo::xlat_queued(&**n))
    }
    fn xlat_settle(&mut self, budget_us: u64) -> usize {
        each!(self, n => PhoneIo::xlat_settle(&mut **n, budget_us))
    }
    fn set_xlat_recording(&mut self, on: bool) {
        each!(self, n => PhoneIo::set_xlat_recording(&mut **n, on));
    }
    fn xlat_records(&self) -> usize {
        each!(self, n => PhoneIo::xlat_records(&**n))
    }
    fn xlat_store(&self, key: &ngfxe_emu_core::xlat::store::Key) -> Option<Vec<u8>> {
        each!(self, n => PhoneIo::xlat_store(&**n, key))
    }
    fn put_xlat_store(&mut self, bytes: &[u8], key: &ngfxe_emu_core::xlat::store::Key) -> Result<(), &'static str> {
        each!(self, n => PhoneIo::put_xlat_store(&mut **n, bytes, key))
    }
}

/// The node's inspectors and tracers, forwarded.
impl Inspect for AnyNode {
    fn inspectors(&self, out: &mut Vec<InspectorInfo>) {
        each!(self, n => n.inspectors(out));
    }
    fn inspect(&self, at: &str, name: &str) -> Option<Inspection> {
        each!(self, n => n.inspect(at, name))
    }
    fn start_trace(&mut self, name: &str, how: TraceStart) -> bool {
        each!(self, n => Inspect::start_trace(&mut **n, name, how))
    }
    fn drain_trace(&mut self, name: &str, out: &mut Vec<u8>) -> Option<TraceCounts> {
        each!(self, n => Inspect::drain_trace(&mut **n, name, out))
    }
    fn trace_counts(&self, name: &str) -> Option<TraceCounts> {
        each!(self, n => Inspect::trace_counts(&**n, name))
    }
}

impl StepNode for AnyNode {
    fn clock(&self) -> NodeClock {
        each!(self, n => n.clock())
    }
    fn run_plain(&mut self, a: AgentId, until_step: u64, events: &[u16]) -> Plain {
        each!(self, n => n.run_plain(a, until_step, events))
    }
    fn plain_interleaves(&self) -> bool {
        each!(self, n => n.plain_interleaves())
    }
    fn end_quiet(&mut self, lines_stale: bool) {
        each!(self, n => n.end_quiet(lines_stale));
    }
    fn may_sleep(&self) -> bool {
        each!(self, n => n.may_sleep())
    }
    fn jump(&mut self, k: u64, why: Jump) {
        each!(self, n => n.jump(k, why));
    }
    fn next_general_step(&self, from: u64) -> Option<u64> {
        each!(self, n => n.next_general_step(from))
    }
    fn event_names(&self) -> &[&'static str] {
        each!(self, n => n.event_names())
    }
    fn event_now(&self, ev: u16) -> bool {
        each!(self, n => n.event_now(ev))
    }
    fn powered(&self) -> bool {
        each!(self, n => n.powered())
    }
    fn power_mode(&self) -> PowerMode {
        each!(self, n => n.power_mode())
    }
    fn power_wake(&self) -> PowerWake {
        each!(self, n => n.power_wake())
    }
    fn off_tick(&mut self) -> Option<&'static str> {
        each!(self, n => n.off_tick())
    }
    fn power_off(&mut self) -> PowerNote {
        each!(self, n => n.power_off())
    }
    fn watchdog_starvations(&self) -> u64 {
        each!(self, n => n.watchdog_starvations())
    }
    fn sw_reset(&mut self) -> Option<ResetNote> {
        each!(self, n => n.sw_reset())
    }
    fn tail_observe(&mut self) {
        each!(self, n => n.tail_observe());
    }
    fn take_stop(&mut self) -> Option<String> {
        each!(self, n => n.take_stop())
    }
    fn visit_runner_part(&mut self, v: &mut dyn Visitor) {
        each!(self, n => n.visit_runner_part(v));
    }
    fn device_phase_forced(&mut self, now: Time) {
        each!(self, n => n.device_phase_forced(now));
    }
}

/// Beside the step node this build runs an OMAP1 node or one declared absent (the assembly refuses any other).
#[cfg(feature = "joined")]
impl NodeRun for AnyNode {
    fn now(&self) -> Time {
        match self {
            #[cfg(feature = "node-omap1")]
            AnyNode::Omap1(n) => n.now(),
            AnyNode::Absent(n) => n.now(),
            n => n.clock().now,
        }
    }
    fn run_to(&mut self, h: Time) -> RunExit {
        match self {
            #[cfg(feature = "node-omap1")]
            AnyNode::Omap1(n) => n.run_to(h),
            AnyNode::Absent(n) => n.run_to(h),
            // a step node runs in the machine's step
            _ => RunExit::Stop,
        }
    }
    fn take_halt(&mut self) -> Option<String> {
        match self {
            #[cfg(feature = "node-omap1")]
            AnyNode::Omap1(n) => n.take_halt(),
            _ => None,
        }
    }
}
