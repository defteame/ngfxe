// SPDX-License-Identifier: MPL-2.0

//! The late options, judged before the machine is built, their refusals kept for their points (`late`); what the
//! build's DSP program asks of the machine (`program_asks`); the node's knobs from both (`upp_options`); and the world
//! (`world_options`: the cell, the host's script, the phone as the operator knows it).

use super::*;

pub(super) fn late(
    o: &SessionOptions,
    inputs: &SessionInputs,
    board_id: &str,
    has_camera: bool,
    names_pack: bool,
) -> Late {
    let panel = match spec::panel_choice(o.board.lcd.as_deref()) {
        PanelSpec::BoardDefault => Ok(PanelChoice::Board),
        PanelSpec::None => Ok(PanelChoice::None),
        PanelSpec::Named(n) if panel_catalogue().any(|c| c == n) => Ok(PanelChoice::Named(String::from(n))),
        PanelSpec::Named(n) => Err(spec::panel_refusal(n, panel_catalogue())),
    };
    let given = o.camera.scene.as_deref();
    let mut scene_name = String::from(ngfxe_emu_proto::options::PATTERN);
    let mut scene = None;
    let camera = if has_camera {
        match spec::camera_scene(given) {
            SceneSpec::Pattern => {
                scene = Some(CameraScene::Pattern);
                Ok(CameraChoice::Pattern)
            }
            SceneSpec::None => Ok(CameraChoice::None),
            // the host's camera: black, named `live`, until its first frame is pushed
            SceneSpec::Live => {
                scene_name = String::from(ngfxe_emu_proto::options::LIVE);
                scene = CameraScene::picture(ngfxe_emu_proto::options::LIVE, 2, 2, alloc::vec![0u8; 12]);
                ImageScene::new(ngfxe_emu_proto::options::LIVE, 2, 2, alloc::vec![0u8; 12].into())
                    .map(|im| CameraChoice::Scene(CamScene::Image(im), String::from(ngfxe_emu_proto::options::LIVE)))
                    .ok_or_else(|| OpenError::new(OpenStage::Camera, ExitKind::Internal, "--camera live: no picture"))
            }
            SceneSpec::File(f) => match &inputs.camera {
                // the picture the frontend decoded, named by its path as given
                Some(Ok(p)) => {
                    match ImageScene::new(f, u32::from(p.width), u32::from(p.height), p.rgb.clone().into()) {
                        Some(im) => {
                            scene_name = String::from(f);
                            scene = CameraScene::picture(f, u32::from(p.width), u32::from(p.height), p.rgb.clone());
                            Ok(CameraChoice::Scene(CamScene::Image(im), String::from(f)))
                        }
                        None => Err(OpenError::new(
                            OpenStage::Camera,
                            ExitKind::Usage,
                            format!(
                                "--camera {f}: a picture of {}x{} and {} bytes",
                                p.width,
                                p.height,
                                p.rgb.len()
                            ),
                        )),
                    }
                }
                Some(Err(e)) => Err(OpenError::new(
                    OpenStage::Camera,
                    ExitKind::Usage,
                    format!("--camera {f}: {}", e.why),
                )),
                None => Err(OpenError::new(
                    OpenStage::Camera,
                    ExitKind::Usage,
                    format!("--camera {f}: cannot open {f}"),
                )),
            },
        }
    } else if given.is_some_and(|g| g != "none") {
        Err(spec::no_camera_refusal(board_id))
    } else {
        Ok(CameraChoice::None)
    };
    let adc = o
        .battery
        .adc
        .as_deref()
        .map_or(Ok(Vec::new()), |a| spec::adc(a, AdcLimits::UEM));
    let battery = o
        .battery
        .cell
        .as_deref()
        .map_or(Ok(None), |c| spec::battery(c, names_pack).map(Some));
    let sim = spec::sim(&o.sim.spec).map(|s| match s {
        spec::SimCard::None => Holder::Empty,
        spec::SimCard::Mini { pin: None } => Holder::Mini,
        spec::SimCard::Mini { pin: Some(p) } => Holder::Pin(p.into_bytes()),
        spec::SimCard::Full { pin } => Holder::Full(pin.map(String::into_bytes)),
    });
    let fold_at = o.instruments.fold_at.as_deref().map_or(Ok(Vec::new()), spec::fold_at);
    Late {
        panel,
        camera,
        scene,
        scene_name,
        adc,
        battery,
        sim,
        fold_at,
        cover: None,
        cover_suite: None,
        accessory: None,
        clock: None,
    }
}

/// What a new phone made of `r`'s build has in its power chip's clock: what its first start in the factory left there
/// (`ngfxe_desc::FirstStartRule::clock`), the counter at 0. `None` for a phone whose clock was kept, for a build that
/// asks nothing with a new chip either, and where no network gives the time: such a phone has a new chip and asks its
/// person, or it would show a wrong date and say nothing.
pub(super) fn clock_left(r: &Resolved, o: &SessionOptions, inputs: &SessionInputs) -> Option<RtcState> {
    let told = o.net.cell.on && o.net.cell.time.on;
    if !told || !matches!(inputs.rtc, None | Some(Ok(None))) {
        return None;
    }
    let left = r.package()?.clock_left()?;
    Some(RtcState {
        seconds: 0,
        mar: left.alarm_minute,
        har: left.alarm_hour,
        cal: left.calibration,
    })
}

/// What `--fit` fits ([`fit`]): the functional cover's shell and the Pop-Port's identified accessory, where given.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Fits {
    /// The accessory fitted at the functional cover's contacts, by its id.
    pub(super) cover: Option<&'static str>,
    /// The identified accessory fitted at the Pop-Port.
    pub(super) accessory: Option<AccessoryFit>,
}

/// `--fit` against `board`'s connectors: each names a connector the board has, once, and an accessory it takes that has
/// a model; an identified accessory only where `build`'s own table holds its identity. Returns what is fitted at the
/// functional cover's contacts and at the Pop-Port, or the refusal.
pub(super) fn fit(fitted: &[Fitted], board: &Board, build: Option<&ngfxe_desc::Build>) -> Result<Fits, String> {
    let mut fits = Fits::default();
    for (i, f) in fitted.iter().enumerate() {
        let (c, a, spelled) = (&f.connector.0, &f.accessory.0, f.spelling());
        let Some(con) = ngfxe_desc::connector::find(board.connectors, c) else {
            return Err(format!("--fit {spelled}: board {} has no connector {c}", board.id));
        };
        // the Pop-Port made with nothing on its line, its engine there for an accessory plugged in while the phone runs
        if a == AccessoryFit::EMPTY.id {
            if !con.options.iter().any(|o| o.kind.identity().is_some()) {
                return Err(format!(
                    "--fit {spelled}: the {c} of board {} takes no identified accessory",
                    board.id
                ));
            }
            if fitted[..i].iter().any(|g| g.connector == f.connector) {
                return Err(format!("--fit {spelled}: the {c} is fitted twice"));
            }
            fits.accessory = Some(AccessoryFit::EMPTY);
            continue;
        }
        let Some(acc) = con.option(a) else {
            return Err(format!(
                "--fit {spelled}: the {c} of board {} does not take a {a}",
                board.id
            ));
        };
        if !acc.kind.is_model() {
            return Err(format!(
                "--fit {spelled}: the {a} has no model of its own -- it is plugged in while the phone runs (--keys, \
                 the Phone menu), not fitted when the phone is made"
            ));
        }
        if fitted[..i].iter().any(|g| g.connector == f.connector) {
            return Err(format!("--fit {spelled}: the {c} is fitted twice"));
        }
        if let Some(id) = acc.kind.identity() {
            let (cl, ty, v) = (id.class, id.ty, id.version);
            let Some(b) = build else {
                return Err(format!(
                    "--fit {spelled}: the image is not a known build, so the accessories its firmware identifies are \
                     not known"
                ));
            };
            let Some(table) = b.accessory_ids else {
                return Err(format!(
                    "--fit {spelled}: the table of accessories {} identifies is not decoded",
                    b.title
                ));
            };
            if !table.holds(id) {
                return Err(format!(
                    "--fit {spelled}: {} does not identify a {} ({cl}.{ty} version {v}): its own table of accessories \
                     has no such row",
                    b.title,
                    acc.title.to_lowercase()
                ));
            }
            fits.accessory = Some(AccessoryFit {
                id: acc.id,
                class: cl,
                ty,
                version: v,
            });
        } else if con.kind == ConnectorKind::FunctionalCover {
            fits.cover = Some(acc.id);
        }
    }
    Ok(fits)
}

/// `--cover-suite` against the build's content caps: the suite in the cover's memory, and where the build keeps suites
/// (the folder and the two file types of a suite installed by id over the cable: `InstallRecipe::FsSuite`'s `other`,
/// `jad_type`, `jar_type`, which the virtual PC's plan reads too, each measured on the build). Refused where the
/// build's caps say none.
pub(super) fn cover_suite(build: Option<&ngfxe_desc::Build>, f: &crate::CoverSuiteFiles) -> Result<CoverSuite, String> {
    use ngfxe_desc::content::{ContentKind, InstallRecipe};
    let Some(caps) = build.and_then(|b| b.content) else {
        return Err(String::from(
            "--cover-suite: where this build keeps suites is not known (no content caps)",
        ));
    };
    let Some((folder, jad_type, jar_type)) = caps.routes_of(ContentKind::MidletSuite).find_map(|r| match r.recipe {
        InstallRecipe::FsSuite {
            other,
            jad_type,
            jar_type,
            ..
        } => Some((other, jad_type, jar_type)),
        _ => None,
    }) else {
        return Err(format!(
            "--cover-suite: {} takes no suite into its file system by id",
            caps.title
        ));
    };
    let Some(id) = caps.folder(folder).and_then(|c| c.id) else {
        return Err(format!(
            "--cover-suite: {} has no id for its {folder:?} folder",
            caps.title
        ));
    };
    Ok(CoverSuite {
        folder: id,
        jad_type,
        jar_type,
        jad: f.jad.clone(),
        jar: f.jar.clone(),
    })
}

/// The cell a session's options describe, as the network model takes it: the internet choice and the gateway's content
/// setting as they are (`ngfxe-net-vocab`'s choices, shared by the protocol and the network's models); the streaming
/// server only where it runs ([`CellOptions::stream_on`]), as the replay log's header records it.
pub(super) fn cell_of(c: &CellOptions) -> VnetCell {
    vnet_cell(&CellFields {
        arfcn: c.arfcn,
        bsic: c.bsic,
        mcc: c.mcc,
        mnc: c.mnc,
        mnc3: c.mnc3,
        lac: c.lac,
        ci: c.ci,
        rxlev_dbm: c.rxlev_dbm,
        name: &c.name,
        short_name: &c.short_name,
        answer_ms: c.answer_ms,
        gprs: c.gprs,
        rac: c.rac,
        internet: c.internet,
        content: c.content,
        poc: c.poc,
        relay: c.relay,
        stream: c.stream_on(),
        services: c.services,
        broadcast: c.broadcast,
        mail: c.mail_on(),
        sync: c.sync_on(),
        time: c.time.on,
        start: c.time.start_2000(),
        zone_q: c.time.zone_q,
        dst: c.time.dst,
        settings: c.settings,
    })
}

/// The air between the cell and the handset that a session's options describe (read only by LLE mode's burst-level
/// network): the far end's speech, the codec, the PDCH's coding scheme and its timeslots as they are. The radio's models each map them
/// to their own type by an exhaustive match.
pub(super) fn air_of(a: &AirOptions) -> AirConfig {
    air_config(a.ber_ppm, a.seed, a.speech, a.codec, a.cs, a.slots)
}

/// What the DSP program of the image laid as `die` on the machine `r` asks of its memories: the MDI layout the
/// registered build records for its node's DSP, or for an image no build records the one the die's own MCU names
/// (`named_layout`; where it names none, the node's first layout, the verified builds'); and, where the node's fabric
/// is built (`fabric`: LLE mode or the shadow), whether the reset handler, as the boot walker reads it from the die,
/// copies a section into the top bank (a walk that fails asks nothing). A session and the test machines share this
/// rule; a session calls it through `session_asks`.
#[must_use]
pub fn program_asks(r: &Resolved, fabric: bool, die: Option<&[u8]>) -> ProgramAsks {
    let mailbox = r
        .build
        .into_iter()
        .flat_map(|b| b.dsp_programs)
        .filter(|p| p.slot.node() == r.node.id)
        .find_map(|p| p.mailbox.value())
        .or_else(|| die.and_then(named_layout));
    let top_bank = fabric
        && die
            .and_then(|d| ngfxe_fw_mcu::dsp::dsp_image(d).ok())
            .is_some_and(|d| d.boot.copies_to_top_bank());
    ProgramAsks { mailbox, top_bank }
}

/// The MDI layout the MCU's descriptor in `die` names (`ngfxe_fw_mcu::dsp::mailbox`). The API RAM's bytes are the first
/// layout's window with every cell after the rings moved by what the rings are longer \[D\], as the build rows have it.
fn named_layout(die: &[u8]) -> Option<ngfxe_desc::MailboxLayout> {
    /// The first layout's window and its first cursor.
    const FIRST: (u32, u32) = (0x7F0, 0x3E8);
    let m = ngfxe_fw_mcu::dsp::mailbox(die)?;
    Some(ngfxe_desc::MailboxLayout {
        m2d_slots: m.m2d_slots,
        d2m_slots: m.d2m_slots,
        cursors: m.cursors,
        frame_counter: m.frame_counter,
        window: FIRST.0 + m.cursors.checked_sub(FIRST.1)?,
    })
}

/// [`program_asks`] for the session's `--dsp`: the node's fabric is built for LLE mode and the shadow, in a build with
/// LLE mode.
pub(super) fn session_asks(o: &SessionOptions, r: &Resolved, die: Option<&[u8]>) -> ProgramAsks {
    let fabric = ngfxe_emu_core::lle::DSP_LLE && o.machine.dsp.runs_own_code();
    program_asks(r, fabric, die)
}

/// The id `node`'s boot NOR answers where the software on `die` does not list the part a machine is fitted with and
/// lists another the position can have: one of its alternatives ([`Fitment::Alternatives`]), of the ids its sources
/// leave open ([`Fact::Candidates`]), or the part of the phone's earlier boards ([`ngfxe_parts::nor::fitted_before`]).
/// A phone's first versions know the parts of their time, so a phone that runs one was fitted with a part it lists
/// ([`ngfxe_fw_mcu::flash::lists`]). `None`: the machine's own.
///
/// [`Fitment::Alternatives`]: ngfxe_desc::Fitment::Alternatives
/// [`Fact::Candidates`]: ngfxe_desc::Fact::Candidates
pub(super) fn listed_flash(node: &ngfxe_desc::Node, die: &[u8]) -> Option<JedecId> {
    use ngfxe_desc::{Fact, JedecId as Id, PartRef};
    use ngfxe_fw_mcu::flash::{Order, can_be_listed, lists};
    // the table is read by the main core, in its byte order
    let order = match node.silicon.cores.first()?.endian.value()? {
        ngfxe_desc::Endian::Be32 => Order::Big,
        ngfxe_desc::Endian::Le => Order::Little,
    };
    let ids = |p: PartRef| -> Option<(Id, Vec<Id>)> {
        let PartRef::Mem(package) = p else { return None };
        match package.nor?.jedec {
            Fact::Known(id, _) => Some((id, Vec::new())),
            Fact::Candidates { values, chosen } => Some((values.get(chosen)?.0, values.iter().map(|v| v.0).collect())),
            Fact::Unknown(_) => None,
        }
    };
    let (fit, (own, mut others)) = node
        .parts
        .iter()
        .find_map(|p| Some((p.fit, ids(p.fit.default_part()?)?)))?;
    let before = fit.parts().iter().filter_map(|p| match p {
        PartRef::Mem(package) => ngfxe_parts::nor::fitted_before(package).map(PartRef::Mem),
        _ => None,
    });
    for (one, more) in fit.parts().iter().copied().chain(before).filter_map(ids) {
        others.push(one);
        others.extend(more);
    }
    let listed = |id: &Id| lists((die, order), id.mfr, id.dev);
    // a board with one part has no other to fit: nothing to look for; nor is a part missed whose row wouldn't be seen
    if others.iter().all(|id| *id == own) || !can_be_listed(own.mfr, own.dev) || listed(&own) {
        return None;
    }
    let id = others.into_iter().find(listed)?;
    Some(JedecId {
        mfr: id.mfr.into(),
        dev: id.dev.into(),
        ext: id.ext.into(),
    })
}

/// The node's options from the session's, what the build's DSP program asks and the id the software wants of the NOR
/// (`listed`: [`listed_flash`]). A refused late option is replaced by its harmless default; its refusal comes at its
/// point, after the lines printed before it.
pub(super) fn upp_options(
    o: &SessionOptions,
    l: &Late,
    inputs: &SessionInputs,
    dsp: DspSetup,
    (asks, listed): (ProgramAsks, Option<JedecId>),
) -> UppOptions {
    // the memory the masters share (`DspSetup::memory_map`): the node's fabric where the Lead3 runs
    let memory = dsp.memory_map(asks.top_bank);
    UppOptions {
        run: RunKnobs {
            quiet: o.outputs.quiet,
            wdt_strict: o.machine.watchdog == Watchdog::Strict,
            probes: crate::probes::probe_config(&o.instruments.probes),
            poll_k: o.instruments.poll_k,
            fold_at: l.fold_at.clone().unwrap_or_default(),
            watch_pc: o.instruments.probes.watch_pc,
            swi_log: o.instruments.swi_log,
        },
        irq_deliver: o.machine.irq_deliver,
        nor_instant: o.machine.nor_instant,
        bootrom_legacy: o.machine.bootrom_legacy,
        osmo: o.machine.osmo,
        air: air_of(&o.net.cell.air),
        dsp_log: o.instruments.dsp_log,
        landmarks: None,
        adc: l.adc.clone().unwrap_or_default(),
        panel: l.panel.clone().unwrap_or(PanelChoice::None),
        camera: l.camera.clone().unwrap_or(CameraChoice::None),
        sim: l.sim.clone().unwrap_or(Holder::Mini),
        cover: l.cover,
        cover_suite: l.cover_suite.clone(),
        accessory: l.accessory,
        battery_permille: l.battery.clone().unwrap_or(None),
        flash_id: o.board.flash_id.or(listed).map(|j| nor_jedec(j.mfr, j.dev, j.ext)),
        rtc: match &inputs.rtc {
            Some(Ok(Some(r))) => Some(r),
            _ => l.clock.as_ref(),
        }
        .map(|r| rtc_state(r.seconds, r.mar, r.har, r.cal)),
        // no `--mic`: the built-in sample, asked of the host the first time the phone listens
        mic_sample: o.mic.is_none(),
        mic: match &inputs.mic {
            // a rate of 0 is refused at the microphone's point; a live microphone has no samples here (it is made live
            // when the session starts)
            Some(Ok(p)) if p.rate != 0 && !o.mic.as_ref().is_some_and(MicOptions::is_live) => {
                Some((p.samples.clone(), p.rate))
            }
            _ => None,
        },
        // decided once, in `build` (a mode this build does not run refused there, before anything was read)
        dsp,
        memory,
        mailbox: asks.mailbox,
        dsp_xlat: !inputs.dsp_interpret,
        dsp_xlat_profile: inputs.dsp_xlat_profile.clone(),
        ..UppOptions::default()
    }
}

/// What the world is made of, from the session's network options: the cell (none on the air with `--net off`), the
/// host's script, each event as the network takes it, and the phone as the operator knows it ([`handset()`]).
/// `sync_off`: the phone's own Sync program is not used ([`Resolved::sync_off`]).
pub(super) fn world_options(o: &SessionOptions, handset: Handset, sync_off: bool) -> WorldOptions {
    let c = &o.net.cell;
    WorldOptions {
        cell: c.on.then(|| VnetCell {
            sync_by_pc: sync_off,
            ..cell_of(c)
        }),
        host_events: o.net.host.iter().map(net_event).collect(),
        handset,
    }
}

/// The phone `r` resolves, as the operator knows it: the form of settings its build takes (its descriptor's
/// `settings_ota`; not known for a build no product lists, or one not measured), none where its product has no
/// browser (`Abilities::browser`), a push-to-talk client where the board has the push-to-talk key \[D\] (the 5140's:
/// Push to talk › Switch PTT on registers \[C:run\]), and an e-mail program, a streaming player and a Sync program that
/// take their settings from the operator (`Abilities::mail`, `stream`, `sync`), and how long its programs take to be up
/// after it registers (`Abilities::port_wait_s`, `first_settings_s`).
///
/// A Sync program that needs the phone to have a hardware version is sent its settings with all the others where the
/// image has one: `flash`, the medium its MCU starts from, as the phone is opened. Otherwise they go by themselves alone.
/// One that is not used ([`Resolved::sync_off`]) is sent none.
pub fn handset(r: &Resolved, flash: Option<&[u8]>) -> Handset {
    let browser = r.product.and_then(|p| p.abilities.browser.value());
    let sync = r.product.and_then(|p| p.abilities.sync.value());
    let sync = sync.filter(|_| r.sync_off().is_none()).unwrap_or_default();
    let sent = |of: fn(&ngfxe_desc::Abilities) -> ngfxe_desc::Fact<ngfxe_desc::NetProgram>| {
        r.product
            .and_then(|p| of(&p.abilities).value())
            .is_some_and(ngfxe_desc::NetProgram::sent)
    };
    Handset {
        takes: if browser == Some(false) {
            Some(Takes::Nothing)
        } else {
            r.build
                .and_then(|b| b.content)
                .and_then(|c| c.settings_ota.value())
                .map(|s| match s {
                    ngfxe_desc::content::SettingsOta::OtaSettings => Takes::Ota,
                    ngfxe_desc::content::SettingsOta::ClientProvisioning => Takes::Cp,
                    ngfxe_desc::content::SettingsOta::ClientProvisioningByName => Takes::CpByName,
                    ngfxe_desc::content::SettingsOta::ClientProvisioningThroughProxy => Takes::CpThroughProxy,
                    ngfxe_desc::content::SettingsOta::ClientProvisioningAppAddr => Takes::CpAppAddr,
                })
        },
        poc: r.board.keys.key("ptt").is_some(),
        mail: sent(|a| a.mail),
        stream: sent(|a| a.stream),
        port_wait_s: r.product.and_then(|p| p.abilities.port_wait_s.value()).unwrap_or(0),
        first_settings_s: r
            .product
            .and_then(|p| p.abilities.first_settings_s.value())
            .unwrap_or(0),
        sync: sync.sent(),
        sync_alone: sync.alone() && !flash.is_some_and(ngfxe_fw_mcu::hwversion::has_hardware_version),
    }
}

/// The node's DSP slot for `--dsp`: the HLE, nothing, the Lead3 (LLE mode), the Lead3 with the HLE predicting beside it
/// (`Shadow`), a replay of the frontend's transcript file ([`crate::SessionInputs::dsp_script`], `ngfxe-dsp`'s `mdit`).
/// A build without LLE mode (`ngfxe_emu_core::lle::DSP_LLE` off: the web's machine module) refuses the Lead3, shadowed
/// or not, by name; a replay without its file, or with one the reader refuses, is refused by the file's name and why.
pub(crate) fn dsp_setup(d: &DspChoice, script: Option<&Input<Vec<u8>>>) -> Result<DspSetup, String> {
    match d {
        DspChoice::Hle => Ok(DspSetup::Hle),
        DspChoice::Null => Ok(DspSetup::Null),
        DspChoice::Lle if ngfxe_emu_core::lle::DSP_LLE => Ok(DspSetup::Lle),
        DspChoice::Shadow if ngfxe_emu_core::lle::DSP_LLE => Ok(DspSetup::Shadow),
        // refused before anything is read
        DspChoice::Lle | DspChoice::Shadow => Err(format!(
            "--dsp {}: this build has no LLE mode; use --dsp hle, --dsp null or --dsp replay:FILE",
            d.name()
        )),
        DspChoice::Replay(f) => match script {
            Some(Ok(bytes)) => {
                ngfxe_assembly::replay_setup(bytes).map_err(|e| format!("--dsp replay:{}: {e}", f.as_str()))
            }
            Some(Err(e)) => Err(format!("--dsp replay:{}: {} {}", f.as_str(), e.why, e.path)),
            None => Err(format!("--dsp replay:{}: cannot open {}", f.as_str(), f.as_str())),
        },
    }
}
