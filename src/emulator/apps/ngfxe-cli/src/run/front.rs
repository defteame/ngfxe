// SPDX-License-Identifier: MPL-2.0

//! `ngfxe run`'s own flags, beside the session's (`ngfxe_args::native` parses both): the events' form, the replay log,
//! the content to install, what the operator's world gives the phone (a canned or late internet, messages, suites,
//! accessories), the push-to-talk link, the built-in sounds' folder and where LLE mode's threads run.

use ngfxe_host::placement::Policy;

/// `ngfxe`'s own flags of `ngfxe run`, beside the session's.
#[derive(clap::Args, Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Front {
    /// Print the events as JSON lines on stdout, one object each, instead of text
    #[arg(long, help_heading = "ngfxe")]
    pub(super) json: bool,
    /// Write a replay log: the options, each input's SHA-256, every command applied
    #[arg(long, value_name = "LOG", help_heading = "ngfxe")]
    pub(super) log: Option<String>,
    /// Replay a logged session: its options, inputs and commands as logged; --steps then sets the step to end at
    #[arg(long, value_name = "LOG", help_heading = "ngfxe")]
    pub(super) replay: Option<String>,
    /// Folder where --replay finds the snapshots the session loaded (repeatable; default: the log's snapshots/ and its
    /// own folder)
    #[arg(long, value_name = "DIR", help_heading = "ngfxe")]
    pub(super) snapshots: Vec<String>,
    /// Set no landmarks (the run prints `landmarks none`; ASSERT and RESET are not intercepted), as golden runs and
    /// `plain` scenarios do
    #[arg(long, conflicts_with = "signatures", help_heading = "ngfxe")]
    pub(crate) no_landmarks: bool,
    /// Write the MDI transcript that --dsp replay:FILE reads: the DSP's records both ways, the ring resets and, in LLE
    /// mode, the DSP's MCU-visible register writes (it holds SIM, text message and call data)
    #[arg(long, value_name = "FILE", help_heading = "ngfxe")]
    pub(super) mdi_transcript: Option<String>,
    /// Install files on the phone as a PC does over its cable: a Java app (JAR, with its JAD), a picture, a tone, a
    /// card (repeatable). Without --steps the run ends once every file is installed or refused (exit 1 on a refusal)
    #[arg(long, value_name = "FILE", num_args = 1.., conflicts_with = "replay", help_heading = "Install")]
    pub(super) install: Vec<String>,
    /// Queue the --install files at this step (default: at once; over the cable they wait for the phone to answer)
    #[arg(long, value_name = "STEP", value_parser = p_step, requires = "install", help_heading = "Install")]
    pub(super) install_at: Option<u64>,
    /// cable, infrared or bluetooth: the link --install prefers when the phone takes the content over more than one
    /// (infrared and Bluetooth must be switched on in the phone's menu)
    #[arg(long, value_name = "LINK", value_parser = p_link, requires = "install", help_heading = "Install")]
    pub(super) install_over: Option<ngfxe_desc::content::Transport>,
    /// Put the --install files into this folder of the phone's Gallery, as Phone content's Add files… does: any file
    /// goes there, over the cable, and the phone decides what it opens. The folder by its names from the top, `/` between,
    /// as Phone content shows them (`Gallery/Music files`) or as the phone has them (`predefgallery/predefmusic`)
    #[arg(long, value_name = "FOLDER", requires = "install", help_heading = "Install")]
    pub(super) install_into: Option<String>,
    /// ngfxe's own PC with Bluetooth in the phone's reach from STEP on (repeatable): `near` only waits there (the phone
    /// finds it, pairs with it, sends it files); find, services, pair (its code is 1234); push=FILE to the phone's
    /// inbox; and with the phone's PC Suite service drives, list=FOLDER, read=PATH, write=FILE=FOLDER, delete=PATH,
    /// open=PATH, PATH as the phone writes it (`E:\\Images\\a.jpg`). Beside the PC a headset: headset, headset-off (its
    /// code is 0000), press its button, volume=0 to 15
    #[arg(
        long,
        value_name = "STEP:WHAT",
        conflicts_with = "replay",
        help_heading = "Bluetooth"
    )]
    pub(super) bluetooth: Vec<String>,
    /// The folder for what the phone sends over Bluetooth, and for read=PATH (made if missing; a name that is taken gets
    /// a number)
    #[arg(long, value_name = "DIR", requires = "bluetooth", help_heading = "Bluetooth")]
    pub(super) bluetooth_out: Option<String>,
    /// A Java app in the cover's memory (its JAD, with the JAR its MIDlet-Jar-URL names beside it), installed once the
    /// cover links; needs --fit cover=fun-shell, not with --log or --replay
    #[arg(long, value_name = "FILE.jad", conflicts_with_all = ["replay", "log"], help_heading = "Install")]
    pub(super) cover_suite: Option<String>,
    /// Serve the phone's pages from DIR/HOST/PATH (index.EXT for a folder; the type from the extension) instead of the
    /// network; needs --net internet=host
    #[arg(long, value_name = "DIR", conflicts_with = "replay", help_heading = "ngfxe")]
    pub(super) internet_from: Option<String>,
    /// Give the phone each answer STEPS steps after its request, like a host whose fetch takes guest time; needs --net
    /// internet=host
    #[arg(long, value_name = "STEPS", value_parser = p_step, conflicts_with = "replay", help_heading = "ngfxe")]
    pub(super) internet_late: Option<u64>,
    /// A multimedia message to the phone at STEP from FROM: TEXT (no colon) and its files, if any: pictures (GIF, PNG,
    /// JPEG, WBMP or binary PPM; the operator's MMSC fits them to the phone), sounds and videos (as they are);
    /// repeatable; needs --net gprs=1,internet=operator (or host)
    #[arg(
        long,
        value_name = "STEP:FROM:TEXT[:FILE[|FILE]...]",
        conflicts_with = "replay",
        help_heading = "ngfxe"
    )]
    pub(super) mms_in: Vec<String>,
    /// The operator's MMSC sends each multimedia message the phone sends back to it, from its first recipient; needs
    /// --net gprs=1,internet=operator (or host)
    #[arg(long, conflicts_with = "replay", help_heading = "ngfxe")]
    pub(super) mms_echo: bool,
    /// Save each multimedia message the phone sends into DIR/<its number>/, one file per part
    #[arg(long, value_name = "DIR", help_heading = "ngfxe")]
    pub(super) mms_out: Option<String>,
    /// A mail to the phone's mailbox at STEP from FROM: SUBJECT, TEXT (neither with a colon) and an optional FILE
    /// attached; the phone's mail program fetches it; repeatable; needs --net gprs=1,internet=operator,mail=on (or
    /// host)
    #[arg(
        long,
        value_name = "STEP:FROM:SUBJECT:TEXT[:FILE]",
        conflicts_with = "replay",
        help_heading = "ngfxe"
    )]
    pub(super) mail_in: Vec<String>,
    /// Save each mail the phone sends into DIR/<its number>/, one file per part
    #[arg(long, value_name = "DIR", help_heading = "ngfxe")]
    pub(super) mail_out: Option<String>,
    /// Keep the phone's mailbox in DIR (a file a mail and their list) from one run to the next: read at the start,
    /// written as it changes; a snapshot has its own; needs --net gprs=1,internet=operator,mail=on (or host)
    #[arg(long, value_name = "DIR", conflicts_with = "replay", help_heading = "ngfxe")]
    pub(super) mailbox: Option<String>,
    /// Contacts and calendar entries (a .vcf, .vcs or .ics FILE), or a note (a .txt FILE), into the operator's Sync
    /// service at STEP; the phone gets them when its Sync program next synchronises; repeatable; needs --net
    /// gprs=1,internet=operator,sync=on (or host)
    #[arg(long, value_name = "STEP:FILE", conflicts_with = "replay", help_heading = "ngfxe")]
    pub(super) sync_in: Vec<String>,
    /// Save what the Sync service keeps after each synchronisation in DIR, as the phone wrote it (contacts.vcf,
    /// calendar.vcs, notes.txt)
    #[arg(long, value_name = "DIR", help_heading = "ngfxe")]
    pub(super) sync_out: Option<String>,
    /// Save each picture the phone uploads to http://pictures.operator (the image uploader in its Gallery) in DIR under
    /// its own name (made if missing; a name that is taken gets a number)
    #[arg(long, value_name = "DIR", help_heading = "ngfxe")]
    pub(super) pictures_out: Option<String>,
    /// Offer a Java app over the air (FILE.jad, with the JAR its MIDlet-Jar-URL names beside it) at
    /// http://apps.operator/<name>.jad, linked from the operator's home page; repeatable; needs --net
    /// gprs=1,internet=operator (or host)
    #[arg(long, value_name = "FILE.jad", conflicts_with = "replay", help_heading = "ngfxe")]
    pub(super) ota_offer: Vec<String>,
    /// Plug an accessory in at STEP (repeatable): charger-jack=charger, pop-port=headset or usb-cable, sim=sim-card, or
    /// pop-port=car-kit, loopset, handsfree, music-stand, identified-headset or stereo-headset (these need the port
    /// fitted: --fit pop-port=empty)
    #[arg(
        long,
        value_name = "STEP:CONNECTOR=ACCESSORY",
        conflicts_with = "replay",
        help_heading = "ngfxe"
    )]
    pub(super) plug: Vec<String>,
    /// Unplug an accessory at STEP, named as for --plug; repeatable
    #[arg(
        long,
        value_name = "STEP:CONNECTOR=ACCESSORY",
        conflicts_with = "replay",
        help_heading = "ngfxe"
    )]
    pub(super) unplug: Vec<String>,
    /// Join this run's push-to-talk to another run's: PORT listens on 127.0.0.1, HOST:PORT connects (retrying until
    /// the other listens). Guest time follows the wall clock while joined. Needs --net poc=on; not with --replay
    #[arg(long, value_name = "PORT|HOST:PORT", help_heading = "ngfxe")]
    pub(super) poc_link: Option<String>,
    /// Folder of the built-in sounds (FM stations, a call's far end, the default microphone), or `none` for silence; a
    /// folder without them is refused. Default: sounds/ beside the program, else the repository's
    /// modules/ngfxe-assets/sounds/
    #[arg(long, value_name = "DIR|none", help_heading = "ngfxe")]
    pub(super) sounds: Option<String>,
    /// Where LLE mode's machine and compiler threads run: apart (machine on its own cores, compilers on the rest) or
    /// off (the OS decides). Default: NGFXE_PLACEMENT, else apart
    #[arg(long, value_name = "POLICY", value_parser = p_placement, help_heading = "ngfxe")]
    pub(crate) placement: Option<Policy>,
}

impl Front {
    /// The placement policy: `--placement`, else `NGFXE_PLACEMENT`, else the default (`apart`).
    ///
    /// # Errors
    /// `NGFXE_PLACEMENT` names no policy.
    pub(crate) fn placement(&self) -> Result<Policy, String> {
        if let Some(p) = self.placement {
            return Ok(p);
        }
        Ok(Policy::from_env()?.unwrap_or_default())
    }
}

fn p_placement(s: &str) -> Result<Policy, String> {
    Policy::parse(s)
}

fn p_step(s: &str) -> Result<u64, String> {
    ngfxe_args::values::step_count(s).ok_or_else(|| String::from("want a step count: 421080000, 250M, 1.5G, 40K"))
}

fn p_link(s: &str) -> Result<ngfxe_desc::content::Transport, String> {
    match s {
        "cable" | "fbus" => Ok(ngfxe_desc::content::Transport::Fbus),
        "infrared" | "irda" | "ir" => Ok(ngfxe_desc::content::Transport::Irda),
        "bluetooth" | "bt" => Ok(ngfxe_desc::content::Transport::Bluetooth),
        _ => Err(String::from("want cable, infrared or bluetooth")),
    }
}
