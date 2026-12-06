// SPDX-License-Identifier: MPL-2.0

//! The schema of the catalog's files (`facts.yaml`, `builds.yaml`, `hardware.yaml`, `corrections.yaml`,
//! `sources.yaml`): every key, its type and what it means, as data. The tool holds a file to it ([`check`]), writes it
//! back in the schema's key order ([`canonical`]), and renders the data's `SCHEMA.md` key tables from it.

pub(crate) mod cases;
pub(crate) mod export;
mod holding;

use holding::check_map;

use super::yaml::Value;

/// Whether a key must be there.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Req {
    /// The key is there and its value is not `null`.
    Must,
    /// The key is there; `null` says "none" or "unknown".
    Null,
    /// The key may be left out; when it is there it is not `null` (a `null` is dropped on writing).
    May,
    /// As [`Req::Must`], unless the mapping names a `same_as`: then the key may be left out, and the mapping shows
    /// that product type's (a variant's `about` and `spec`).
    Own,
}

/// What a key holds.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Ty {
    /// A string.
    Str,
    /// An integer.
    Int,
    /// One of a fixed set of strings.
    Enum(&'static [&'static str]),
    /// A list of strings.
    Strs,
    /// A list of strings of a fixed set.
    Enums(&'static [&'static str]),
    /// A fact, or a list of facts: several statements on one subject, alternatives or readings that disagree.
    Facts,
    /// A fact, or a list of facts, whose value is a paragraph in the catalog's own words (`about`): held as a folded
    /// block scalar wrapped at 120 columns, at most [`PARAGRAPH_MAX`] characters, plain text.
    Paragraph,
    /// A list of facts, each a short statement held as a paragraph is (at most [`NOTABLE_MAX`] characters), known
    /// (never `[U]`); empty where none is known (`about.notable`).
    Notable,
    /// A mapping.
    Map(&'static [Field]),
    /// A list of mappings.
    Maps(&'static [Field]),
}

/// One key of a mapping.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Field {
    /// The key.
    pub(crate) key: &'static str,
    /// What it holds.
    pub(crate) ty: Ty,
    /// Whether it must be there.
    pub(crate) req: Req,
    /// Its title on a page.
    pub(crate) title: &'static str,
    /// What it means (`SCHEMA.md`'s table).
    pub(crate) doc: &'static str,
}

const fn f(key: &'static str, ty: Ty, req: Req, title: &'static str, doc: &'static str) -> Field {
    Field {
        key,
        ty,
        req,
        title,
        doc,
    }
}

/// A fact cell of a section: required.
const fn fact(key: &'static str, title: &'static str, doc: &'static str) -> Field {
    f(key, Ty::Facts, Req::Must, title, doc)
}

/// A fact cell a product may lack.
const fn fact_may(key: &'static str, title: &'static str, doc: &'static str) -> Field {
    f(key, Ty::Facts, Req::May, title, doc)
}

/// The schema version every file of the catalog carries (`schema: 7`).
pub(crate) const VERSION: i64 = 7;

/// The longest paragraph of `about`, in characters (its unwrapped text).
pub(crate) const PARAGRAPH_MAX: usize = 900;
/// The longest notable fact, in characters.
pub(crate) const NOTABLE_MAX: usize = 240;
/// The longest word of a paragraph: what a line of its block can always hold.
pub(crate) const WORD_MAX: usize = 100;
/// The form of a product type, as `spec.form_factor` says it.
pub(crate) const FORM_FACTORS: &[&str] = &[
    "bar",
    "fold",
    "slide",
    "swivel",
    "flip",
    "communicator",
    "terminal",
    "other",
];
/// What a picture shows (every product picture Nokia published): one of the six sides of the phone, or another kind
/// of product picture.
pub(crate) const VIEWS: &[&str] = &[
    "front", "back", "left", "right", "top", "bottom", "angled", "group", "detail", "box",
];
/// The pose of a phone that opens, as a picture shows it.
pub(crate) const POSES: &[&str] = &["closed", "open", "slide-open", "swivel-turned"];
/// Where a picture comes from: Nokia's press and marketing pictures only.
pub(crate) const PHOTO_KINDS: &[&str] = &[
    "Nokia press photo",
    "picture from Nokia's site",
    "third-party copy of an official picture",
];
/// How sure it is that a picture shows this product type.
const CONFIDENCE: &[&str] = &["high", "medium", "low"];
/// An original's format, as its extension: what the display-copy maker reads.
pub(crate) const ORIGINAL_FORMATS: &[&str] = &["jpg", "png", "tif", "eps", "gif", "webp", "bmp"];
/// What a web source is.
pub(crate) const WEB_KINDS: &[&str] = &[
    "nokia",
    "press",
    "review",
    "database",
    "encyclopedia",
    "retailer",
    "museum",
];

/// The evidence tags (`SCHEMA.md` defines each).
pub(crate) const TAGS: &[&str] = &["[C]", "[C:hw]", "[C:fw]", "[C:run]", "[D]", "[S]", "[U]", "[R]", "[W]"];

/// The generation folders, in the index's order: the firmware's image platform generations. A generation's families
/// and nodes are data (`hardware.yaml`).
pub(crate) const GENERATIONS: &[&str] = &["dct3", "dct4", "bb5"];
/// The family of a product whose main ASIC no image and no document names.
pub(crate) const UNKNOWN_FAMILY: &str = "unknown";
const RADIO: &[&str] = &["gsm", "wcdma", "cdma", "tdma", "amps"];
/// What kind of product a product type is: a phone unless `identity.category` says otherwise.
pub(crate) const CATEGORIES: &[&str] = &["phone", "car-phone", "terminal"];
/// The keys `spec.side_keys` names, and the sides it puts them on.
pub(crate) const SIDE_KEYS: &[&str] = &["power", "volume", "push-to-talk"];
pub(crate) const SIDES: &[&str] = &["top", "left", "right"];
/// The depth of the documents behind a product.
pub(crate) const DOCUMENTS: &[&str] = &["full", "partial", "sibling", "none"];
const CONFLICT_KIND: &[&str] = &["record", "documents", "firmware"];
const CLOSES_BY: &[&str] = &["firmware", "documents", "hardware", "census", "answered"];
/// What the firmware census holds of a product type.
pub(crate) const CENSUS: &[&str] = &["joined", "no-build", "locked", "none", "pending"];
/// How deep the firmware facts of a product type go, where its generation's library was not read whole.
const DEPTH: &[&str] = &["full", "sampled", "listed"];
const DECRYPT: &[&str] = &["plain", "supported", "partial", "refused", "not-attempted"];
const BASIS: &[&str] = &["documents", "firmware", "both", "prior-work"];
const NODE_ROLE: &[&str] = &["cellular", "application", "auxiliary"];
/// The DSP slots of a build's programs: the agent ids of a slot path, `<node id>.<agent>` (never a partition's name
/// or an ISA's: not `dsp0` or `c54x`).
const DSP_SLOT: &[&str] = &["dsp", "cdsp", "adsp"];
/// Where the code of a processor beside the phone's own comes from.
const PROGRAM: &[&str] = &["in-package", "host-loaded", "on-chip", "unknown"];

/// A fact: one statement with its evidence.
#[rustfmt::skip]
pub(crate) const FACT: &[Field] = &[
    f("value", Ty::Str, Req::Null, "Value", "the statement; `null` when it is unknown (then `evidence` is `[U]`)"),
    f("evidence", Ty::Str, Req::Must, "Evidence", "its evidence tag ([A fact](#a-fact) lists them); several tags, in their order, where one statement mixes evidence -- the tags then stay in the value where they apply"),
    f("source", Ty::Str, Req::May, "Source", "where it was read: an id of `sources.yaml` with the set, the page, the part or the row after it (`doc:<set>/<chapter> p. N`, `census:dct4 core`), a key of the folder's `sources.web`, a web address with the day it was read, or a cell of the catalog (`the catalog: …`)"),
    f("note", Ty::Str, Req::May, "Note", "the reasoning behind a derived value, what an unknown is about, a remark"),
];

#[rustfmt::skip]
const SUMMARY: &[Field] = &[
    f("designator", Ty::Str, Req::Must, "Type designator", "the product type: the catalog's key, as the firmware library spells it"),
    f("aliases", Ty::Strs, Req::Must, "Also written", "other spellings of the designator in the record or the documents (the same product type)"),
    f("model", Ty::Str, Req::Must, "Model", "the marketing model the folder is named by"),
    f("names", Ty::Strs, Req::Must, "Marketing names", "every marketing name the product type is sold under, the model first"),
    f("generation", Ty::Enum(GENERATIONS), Req::Must, "Generation", "the firmware's image platform generation: the folder above the product's"),
    f("family", Ty::Str, Req::Must, "Family", "the family of the main (cellular) ASIC: a family of the product's generation in `hardware.yaml`, or `unknown` until an image or a document says"),
    f("nodes", Ty::Strs, Req::Must, "Nodes", "the processor nodes of the board, each a node of `hardware.yaml`: the cellular node first, then an application processor or an auxiliary DSP"),
    f("radio", Ty::Enums(RADIO), Req::Must, "Radio", "the radio systems"),
    f("category", Ty::Enum(CATEGORIES), Req::Must, "Category", "`identity.category`'s first statement's value, `phone` where it has none: written by the generator"),
    f("main_asic", Ty::Strs, Req::Must, "Main ASIC", "the dies the cells name, the parts list's first; several where the documents give alternatives or disagree"),
    f("pmic", Ty::Strs, Req::Must, "PMIC", "the energy-management ASICs the cells name, in the same order"),
    f("dsp", Ty::Str, Req::Null, "DSP", "the DSP arrangement and the MCU-DSP interface the record gives the die class"),
    f("ui", Ty::Str, Req::Null, "UI", "the UI platform and edition, from the sources the record cites"),
    f("announced", Ty::Str, Req::Null, "Announced", "when the product was announced: `identity.announced`'s first statement's value, a date as precise as its source (`2003-06-17`, `2003-06`, `2003-Q2`, `2003`); `null` when unknown"),
    f("released", Ty::Str, Req::Null, "Released", "when it first went on sale or began shipping: `identity.released`'s first statement's value, in the same forms; `null` when unknown"),
    f("form_factor", Ty::Enum(FORM_FACTORS), Req::Null, "Form", "`spec.form_factor`'s first statement's value (through `same_as`): written by the generator; `null` when unknown"),
    f("line", Ty::Str, Req::Null, "Line", "`spec.line`'s first statement's value, Nokia's line (`XpressMusic`, `Nseries`): written by the generator"),
    f("weight_g", Ty::Int, Req::Null, "Weight (g)", "the grams of `spec.weight`'s first statement: written by the generator"),
    f("size_mm", Ty::Str, Req::Null, "Size (mm)", "the three sides of `spec.dimensions`' first statement (`107 x 45 x 19`): written by the generator"),
    f("volume_cc", Ty::Int, Req::Null, "Volume (cc)", "the volume `spec.dimensions`' first statement gives after its sides: written by the generator"),
    f("display_in", Ty::Str, Req::Null, "Display (in)", "the inches `spec.display`'s first statement begins with (`2.0`), where it does: written by the generator"),
    f("battery_mah", Ty::Int, Req::Null, "Battery (mAh)", "the first capacity in mAh `spec.battery`'s first statement names: written by the generator"),
    f("photos", Ty::Int, Req::Must, "Pictures", "how many pictures the product type shows: its own and, with a `same_as` entry, its model's — written by the generator"),
    f("packages", Ty::Int, Req::Must, "Packages (the record)", "firmware packages in the library by the record's manifest (`dct4`: `prior:manifest`) or by the census's listing and walk (`bb5`, `dct3`)"),
    f("mcu_sw_versions", Ty::Int, Req::Null, "MCU SW versions (the record)", "distinct MCU software versions the record's manifest reads; `null` where the product has no package"),
    f("first_version", Ty::Str, Req::Null, "First version", "the lowest version the record read"),
    f("last_version", Ty::Str, Req::Null, "Last version", "the highest version the record read"),
    f("census", Ty::Enum(CENSUS), Req::Must, "Census", "what the firmware census holds: `joined` (builds read), `no-build` (packages on its shelf, no build read), `locked` (its packages are on a locked shelf), `none` (no package names it), `pending` (the generation's census is not joined yet)"),
    f("builds", Ty::Int, Req::Null, "Builds", "builds the census read: distinct plaintexts, a shared build counted under each type it serves; `null` where none"),
    f("depth", Ty::Enum(DEPTH), Req::May, "Depth of the firmware facts", "how much of the type's firmware the census read, for a generation whose library was not read whole: `full` (every package), `sampled` (some of its packages), `listed` (its archives' names and directories only); left out where the whole library was read"),
    f("documents", Ty::Enum(DOCUMENTS), Req::Must, "Documents", "the depth of the service documents behind the cells: `full` (an L3/L4 manual covering the type was read), `partial`, `sibling` (a sibling's documents only), `none`"),
];

#[rustfmt::skip]
const PHOTO: &[Field] = &[
    f("same_as", Ty::Str, Req::May, "Same as", "an entry that is this alone (and a `note`): the designator of the product type whose pictures this one shows — a variant's model, whose list has none of its own; at most one such entry"),
    f("file", Ty::Str, Req::May, "File", "the display copy in the pictures' folder (ngfxe-assets' `product-catalog/`), a WebP in plain git: `<generation>/<folder>/lead.webp` for the list's first entry, at most 1,200 px on its long edge, `<generation>/<folder>/<view>[-<pose>][-<colour>][-<n>].webp` for another, at most 800 px — quality 80, sRGB, no metadata, never larger than its original"),
    f("original_format", Ty::Enum(ORIGINAL_FORMATS), Req::May, "Original's format", "the original's format, as its extension (`jpg`, `tif`: never `jpeg` or `tiff`); the original is held outside the repository"),
    f("view", Ty::Enum(VIEWS), Req::May, "View", "what the picture shows: one of the six sides, or an angled view, a group of phones, a detail, the box"),
    f("pose", Ty::Enum(POSES), Req::May, "Pose", "for a phone that opens: as the picture shows it; left out for a bar"),
    f("colour", Ty::Str, Req::May, "Colour", "the colour as the source names it (`dark grey`)"),
    f("cover", Ty::Str, Req::May, "Cover", "a cover's name, where the colour is a cover's"),
    f("kind", Ty::Enum(PHOTO_KINDS), Req::May, "Kind", "where the picture comes from: Nokia's press photo bank, Nokia's own site, or a third party's copy of an official picture — Nokia's pictures only"),
    f("confidence", Ty::Enum(CONFIDENCE), Req::May, "Confidence", "how sure it is that the picture shows this product type"),
    f("source_url", Ty::Str, Req::May, "Source page", "the page it was found on"),
    f("image_url", Ty::Str, Req::May, "Image URL", "the picture's own address"),
    f("date_read", Ty::Str, Req::May, "Read on", "the date it was fetched"),
    f("terms", Ty::Str, Req::May, "Terms", "Nokia's terms for the picture, word for word as the page that offered it printed them (`Press Use Only. Copyright © Nokia, 2003. These pictures are intended for press use only. The pictures must not be altered in any way.`); left out where no page that offered it was captured with them"),
    f("sha256", Ty::Str, Req::May, "SHA-256", "the digest of the original, the file kept outside the repository (`cargo xtask catalog originals` holds a folder of originals to it)"),
    f("bytes", Ty::Int, Req::May, "Bytes", "the original's size"),
    f("width", Ty::Int, Req::May, "Width", "the original's width in pixels"),
    f("height", Ty::Int, Req::May, "Height", "the original's height in pixels"),
    f("file_sha256", Ty::Str, Req::May, "Display copy's SHA-256", "the digest of `file`, which the guard and the size check compare"),
    f("file_bytes", Ty::Int, Req::May, "Display copy's bytes", "the size of `file`"),
    f("file_width", Ty::Int, Req::May, "Display copy's width", "in pixels, from its header"),
    f("file_height", Ty::Int, Req::May, "Display copy's height", "in pixels, from its header"),
    f("note", Ty::Str, Req::May, "Note", "what it shows, in the catalog's own words: a watermark, a stand-in, a second unit beside it"),
];

#[rustfmt::skip]
const IDENTITY: &[Field] = &[
    fact("designator", "Type designator", "the designator and its other spellings, each with where it is printed"),
    fact("generation", "Generation", "the image platform generation"),
    fact("label", "Nokia's label", "what Nokia's documents call the generation (`DCT4`, `DCT4.5`): a label, not a family"),
    fact("names", "Marketing names", "the names, and which document or package gives each"),
    fact("relations", "Relatives", "parent, children and regional variants"),
    fact("radio", "Radio systems and bands", "systems, bands, data classes"),
    fact("ui_platform", "UI platform", "the UI platform and edition"),
    fact("announced", "Announced", "the day Nokia made the phone public (its release or its launch event), as precisely as the source gives it: a day, a month, a quarter or a year; the first statement is the one published, an inherited one is `[D]` with `the catalog: <designator>`"),
    fact("released", "Released", "when it first went on sale or began shipping, in the same forms; the note names the market where the source does; an expected date is no release"),
    fact("dates", "Documents' dates", "the issue dates of the service documents"),
    fact_may("category", "Category", "what kind of product it is where it is not a phone: `car-phone` or `terminal`; left out for a phone"),
];

/// A paragraph cell of `about`: required unless the section names a `same_as`.
const fn paragraph(key: &'static str, title: &'static str, doc: &'static str) -> Field {
    f(key, Ty::Paragraph, Req::Own, title, doc)
}

/// A cell of `spec`: required unless the section names a `same_as`.
const fn spec(key: &'static str, title: &'static str, doc: &'static str) -> Field {
    f(key, Ty::Facts, Req::Own, title, doc)
}

/// `about`: the phone's account in the catalog's own words.
#[rustfmt::skip]
const ABOUT: &[Field] = &[
    f("same_as", Ty::Str, Req::May, "Same as", "the product type whose account this one shows (a variant's model): the cells written beside it are this one's own"),
    paragraph("overview", "Overview", "what the phone was: when Nokia made it public, what for, its selling points — the paragraph a person reads first"),
    paragraph("lineup", "In the line-up", "its place in Nokia's line-up of the day: the line or series, its neighbours and the phones announced with it, the markets"),
    paragraph("design", "Design", "its shape and size, its keys, its colours and covers, who it was designed for"),
    paragraph("inside", "Inside", "what the catalog knows of its insides, in plain words, citing the catalog's own cells"),
    paragraph("reception", "Reception", "how it was received: the reviews of the day, sales or awards where a source says"),
    paragraph("after", "After it", "what followed it, where a source names a successor or says how it was replaced"),
    f("variant", Ty::Paragraph, Req::May, "The variant", "with `same_as` only, and then required: what makes this product type a type of its own (bands, market, a part left out)"),
    f("notable", Ty::Notable, Req::Own, "Notable", "interesting facts: a first, an oddity, a number — each a short statement with its tag and source; an empty list where none is known"),
];

/// `spec`: the specification a person expects.
#[rustfmt::skip]
const SPEC: &[Field] = &[
    f("same_as", Ty::Str, Req::May, "Same as", "the product type whose specification this one shows (a variant's model): the cells written beside it are this one's own"),
    spec("form_factor", "Form", "one of `bar`, `fold`, `slide`, `swivel`, `flip`, `communicator`, `terminal`, `other`"),
    spec("dimensions", "Size", "`107 x 45 x 19 mm`, its volume after it where a source gives one (`107 x 45 x 19 mm; 76 cc`); a phone that opens, closed"),
    spec("weight", "Weight", "`92 g`"),
    spec("display", "Display", "words: its size in inches first where a source gives it (`2.0 in, …`), pixels, colours, kind"),
    spec("battery", "Battery", "words: the battery's name, chemistry, capacity in mAh"),
    spec("endurance", "Endurance", "words: talk, standby, music or games times as the source gives them"),
    spec("camera", "Camera", "words"),
    spec("memory", "Memory", "words: for the user, its card"),
    spec("connectivity", "Connectivity", "words: the radio and its data, the links and connectors"),
    spec("media", "Media", "words: music, radio, video, games, the browser, Java"),
    spec("colours", "Colours", "the colours and covers as sold, in the source's names"),
    fact_may("side_keys", "Side keys", "where the keys on its sides are: `<key> <side>` joined by `; `, the keys `power`, `volume` and `push-to-talk`, the sides `top`, `left` and `right` (`power top; volume left`); left out where no source says"),
    spec("price", "Price", "a currency's code, an amount and what kind of price: `EUR 220, expected, before taxes and subsidies`"),
    spec("market", "Market", "who it was for, and where it was sold first"),
    spec("line", "Line", "Nokia's line (`XpressMusic`, `Nseries`, `Eseries`, `classic`, …)"),
    spec("predecessor", "Predecessor", "a model and its designator, where a source names one: `the <model> (<designator>)`"),
    spec("successor", "Successor", "the same, for what followed it"),
    spec("sales", "Sales", "units and period, where a source gives them"),
    spec("sales_package", "In the box", "what came in the box"),
];

#[rustfmt::skip]
const SILICON: &[Field] = &[
    fact("family", "Family and nodes", "the family as the documents show it; the nodes where there is more than one"),
    fact("main_asic", "Main ASIC", "the die, its marking, order code and package; alternatives by hardware id"),
    fact_may("main_asic_alternatives", "Main ASIC alternatives", "where a reading kept the alternatives apart"),
    fact("arm_core", "ARM core", "the MCU core as the documents state it or as an image measures it; boot ROM, internal RAM"),
    fact("clocks", "Clocks", "the references and the buses' clocks"),
    fact("dsp", "DSP arrangement", "how many DSPs, which generation, the MCU-DSP interface"),
    fact("pmic", "PMIC", "the energy-management ASIC and its alternatives"),
    fact("companions", "Other companions", "other bus devices and second processors"),
    fact("rf", "RF", "the RF IC and the power amplifier"),
];

#[rustfmt::skip]
const MEMORY: &[Field] = &[
    fact("flash", "Flash", "the NOR dies: kind, size, chip selects"),
    fact("ram", "RAM", "external and internal RAM"),
    fact_may("eeprom", "EEPROM", "a serial or parallel EEPROM, or the flash area that stands in for one (DCT-3)"),
    fact("nand_combo", "NAND and combo packages", "combo packages, NAND, mass memory"),
    fact("card", "Memory card", "the card kind and its host"),
    fact("user_drive", "User drive", "where the user's files live"),
];

#[rustfmt::skip]
const PARTS: &[Field] = &[
    fact("display", "Display", "panels, colours, interface, controller where named"),
    fact("keypad", "Keypad", "the key matrix, extra keys, fold or slide"),
    fact("camera", "Camera", "sensor and path"),
    fact("audio", "Audio", "amplifiers, speakers, codecs"),
    fact("fm", "FM radio", "the receiver and its bus"),
    fact("bluetooth", "Bluetooth", "the chip or module and its interface"),
    fact("irda", "IrDA", "the transceiver"),
    fact("usb", "USB", "the controller"),
    fact("connector", "Connector", "the system connector"),
    fact("vibra", "Vibra", "the motor and its drive"),
    fact("lights", "Lights", "LEDs and their drivers"),
    fact("sensors", "Sensors", "lid, slide, light, proximity and others"),
    fact("battery", "Battery and SIM", "the battery, the SIM"),
    fact("unusual", "Unusual", "what no other cell holds"),
];

#[rustfmt::skip]
const BOARDS: &[Field] = &[
    fact("engine", "Boards", "engine, module and PWB codes"),
    fact("hwid", "Hardware-id variants", "hardware ids, what each changes, the software each needs"),
    fact_may("sw_prerequisites", "Software prerequisites", "where a reading kept them apart"),
];

#[rustfmt::skip]
const FIRMWARE: &[Field] = &[
    fact("census", "Census", "what the firmware census read of the product type: builds, packages, versions, dates, decryption; or why it read none"),
    fact("library", "In the library (the record)", "packages and versions, by the record's manifest"),
    fact_may("record", "The record's measurements", "what the record and earlier measurements hold about the images"),
    fact_may("sw_named", "Software named by the documents", "versions the bulletins name"),
    fact_may("versions", "Versions read", "the versions of the builds, as the images spell them"),
    fact_may("asic_ids", "Accepted ASIC ids", "the ASIC ids the containers accept, and how the list changes over the builds"),
    fact_may("core", "Core, by the code", "what the builds do with coprocessor 15, and the architecture level by their instruction forms"),
    fact_may("block_table", "Hardware block table", "the linker's table of hardware block addresses: its rows and digest"),
    fact_may("ram", "RAM, by the images", "the RAM marks of the linker's table, or the external RAM the MMU table or the boot maps size"),
    fact_may("flash_ids", "Flash parts the driver knows", "the JEDEC ids in the flash driver's table"),
    fact_may("layout", "Flash layout", "the devices and the partitions the builds write: BB5's table of contents and its partitions by name and size (a security partition by its name alone), DCT-3's flash extents and language packs"),
    fact_may("loaders", "Loaders", "the loaders a build carries, the class of their code, and a loader's memory layout table (BB5)"),
    fact_may("dsp", "DSP programs", "the interface the builds name, the programs per slot, their size and head"),
    fact_may("aux_dsp", "Auxiliary DSP images", "DSP images the packages carry as files of their own"),
    fact_may("self_tests", "Self-tests", "the start-up self-tests a manual or an image lists"),
    fact_may("tasks", "OS tasks", "how many tasks a build names"),
    fact_may("drivers", "Hardware drivers", "the drivers a build names by source file, sorted by kind"),
    fact_may("java", "Java", "the MIDP and CLDC versions a build names"),
    fact_may("symbian", "Symbian side", "platform tokens and the ROM's device drivers, as listed"),
    fact_may("product_codes", "Product codes", "how many product codes the packages' manifests carry"),
];

#[rustfmt::skip]
const CONFLICT: &[Field] = &[
    f("about", Ty::Str, Req::Must, "About", "the cell it concerns, `section.key`"),
    f("kind", Ty::Enum(CONFLICT_KIND), Req::Must, "Kind", "`record`: the documents against prior work (a correction of the record); `documents`: Nokia's documents against each other; `firmware`: the images against the record or the documents"),
    f("record", Ty::Str, Req::Null, "The record", "what the record says (required for `record`); for `firmware`, what the record or the documents say"),
    f("finding", Ty::Str, Req::Must, "The finding", "what the documents say, both readings where they disagree with each other; for `firmware`, what the images say"),
    f("source", Ty::Str, Req::Must, "Source", "the reading and the pages"),
];

#[rustfmt::skip]
const QUESTION: &[Field] = &[
    f("question", Ty::Str, Req::Must, "Question", "what is open"),
    f("closes_by", Ty::Enum(CLOSES_BY), Req::Must, "Closes by", "what would answer it: `firmware` (a read of an image beyond the census), `documents`, `hardware` (a unit), `census` (images the census has not read); `answered` once it is"),
    f("source", Ty::Str, Req::Must, "Source", "where it was raised"),
    f("answer", Ty::Str, Req::May, "Answer", "what was found since: the whole answer (`answered`), or how far it narrows the question"),
];

#[rustfmt::skip]
const HARDWARE_USE: &[Field] = &[
    f("item", Ty::Str, Req::Must, "Item", "an item of `hardware.yaml`, by its id"),
    f("basis", Ty::Enum(BASIS), Req::Must, "Basis", "what places it on this product: the `documents`' statements, the `firmware` (the builds), `both`, or `prior-work` where no document sizes it (the record's manifest or its hardware matrix)"),
    f("from", Ty::Strs, Req::Must, "Read from", "the cells it is read from, `section.key`"),
];

#[rustfmt::skip]
const OPEN: &[Field] = &[
    f("conflicts", Ty::Maps(CONFLICT), Req::Must, "Conflicts", "readings that disagree, both kept"),
    f("questions", Ty::Maps(QUESTION), Req::Must, "Questions", "what stays open and what would close it"),
    fact_may("remarks", "The reading's remarks", "a reading's own remarks on its row"),
];

#[rustfmt::skip]
const RECORD_ROW: &[Field] = &[
    f("row", Ty::Int, Req::Must, "Row", "the row of the record's manifest (`prior:manifest`)"),
    f("designator", Ty::Str, Req::Must, "Designator", "as the row spells it"),
    f("family", Ty::Str, Req::Must, "Family", "the row's family"),
    f("model", Ty::Str, Req::Must, "Model", "the row's model"),
    f("network", Ty::Str, Req::Must, "Network", "the row's network"),
    f("main_asic", Ty::Str, Req::Null, "Main ASIC", "the hardware matrix's main ASIC"),
    f("companion", Ty::Str, Req::Null, "Companion", "the hardware matrix's companion"),
    f("packages", Ty::Int, Req::Must, "Packages", "packages in the library"),
    f("mcu_sw_versions", Ty::Int, Req::Null, "MCU SW versions", "versions the manifest reads"),
    f("first_version", Ty::Str, Req::Null, "First", "the lowest version"),
    f("last_version", Ty::Str, Req::Null, "Last", "the highest version"),
];

#[rustfmt::skip]
const WEB_SOURCE: &[Field] = &[
    f("key", Ty::Str, Req::Must, "Key", "what a statement's `source` cites it by: lower-case letters, digits and `-`, with a `-` (`nokia-2003-03-11`), unique in the folder"),
    f("kind", Ty::Enum(WEB_KINDS), Req::Must, "Kind", "Nokia's own words, the press, a review, a phone database, an encyclopedia, a retailer, a museum or a collector's site"),
    f("publisher", Ty::Str, Req::Must, "Publisher", "who published it"),
    f("title", Ty::Str, Req::Must, "Title", "its title"),
    f("date", Ty::Str, Req::Null, "Its date", "the page's own date as precisely as it gives it (`2003-03-11`, `2003-03`, `2003-Q1`, `2003`); `null` where it has none"),
    f("url", Ty::Str, Req::Must, "Address", "its address, `http(s)://`"),
    f("archived", Ty::Str, Req::Null, "Archived", "the capture read where the page survives only there (the Internet Archive's); `null` where the live page was read"),
    f("read", Ty::Str, Req::Must, "Read on", "the day it was read, `YYYY-MM-DD`"),
];

#[rustfmt::skip]
const SOURCES: &[Field] = &[
    f("readings", Ty::Strs, Req::Must, "Readings", "the readings whose cells the file holds: `reading:<generation>` for Nokia's documents, and `census:<generation>` once the firmware census is joined"),
    f("record", Ty::Maps(RECORD_ROW), Req::Must, "The record's rows", "the rows of the record's manifest (`prior:manifest`) the product type merges, as it has them"),
    f("documents", Ty::Strs, Req::Must, "Documents", "the documents read, and the short names the sources use"),
    f("documents_status", Ty::Str, Req::Null, "Documents' state", "what is present and what is missing"),
    f("web", Ty::Maps(WEB_SOURCE), Req::Must, "On the web", "the folder's web sources, each once, cited by its key from any statement of `about` and `spec`: an empty list where none is read"),
];

/// `facts.yaml`.
#[rustfmt::skip]
pub(crate) const FACTS: &[Field] = &[
    f("schema", Ty::Int, Req::Must, "Schema", "the schema's version: 7"),
    f("summary", Ty::Map(SUMMARY), Req::Must, "Summary", "the catalog's short readings of the cells below, for the index"),
    f("about", Ty::Map(ABOUT), Req::Must, "The account", "the phone's account in the catalog's own words: six paragraphs and the notable facts"),
    f("spec", Ty::Map(SPEC), Req::Must, "The specification", "the specification a person expects, each cell a fact"),
    f("photos", Ty::Maps(PHOTO), Req::Must, "Photos", "the pictures, the lead first: every product picture Nokia published; an empty list where none is found"),
    f("identity", Ty::Map(IDENTITY), Req::Must, "Identity", ""),
    f("silicon", Ty::Map(SILICON), Req::Must, "Silicon", ""),
    f("memory", Ty::Map(MEMORY), Req::Must, "Memory and media", ""),
    f("parts", Ty::Map(PARTS), Req::Must, "Parts", ""),
    f("boards", Ty::Map(BOARDS), Req::Must, "Boards and hardware-id variants", ""),
    f("firmware", Ty::Map(FIRMWARE), Req::Must, "Firmware", ""),
    f("hardware", Ty::Maps(HARDWARE_USE), Req::Must, "Hardware", "the inventory items the product carries: the catalog's reading of the cells above"),
    f("open_questions", Ty::Map(OPEN), Req::Must, "Open questions and conflicts", ""),
    f("sources", Ty::Map(SOURCES), Req::Must, "Sources", ""),
];

/// The sections of `facts.yaml` whose keys are fact cells, in the file's order.
pub(crate) const SECTIONS: &[&str] = &[
    "about", "spec", "identity", "silicon", "memory", "parts", "boards", "firmware",
];

#[rustfmt::skip]
const LIBRARY_ROW: &[Field] = &[
    f("row", Ty::Int, Req::Null, "Row", "the row of the record's manifest (`prior:manifest`); `null` for a count that is not the manifest's (the BB5 and DCT-3 libraries, and their packages of a DCT-4 product type: `census:bb5`, `census:dct3`)"),
    f("designator", Ty::Str, Req::Must, "Designator", "as the row spells it"),
    f("packages", Ty::Int, Req::Must, "Packages", "packages in the library"),
    f("mcu_sw_versions", Ty::Int, Req::Null, "MCU SW versions", "versions the manifest reads"),
    f("first_version", Ty::Str, Req::Null, "First", "the lowest version"),
    f("last_version", Ty::Str, Req::Null, "Last", "the highest version"),
    f("source", Ty::Str, Req::Must, "Source", "where the counts come from"),
];

#[rustfmt::skip]
const IMAGE: &[Field] = &[
    f("role", Ty::Str, Req::Must, "Role", "the image's role in the build (`mcu`, `core`, `ppm`, `content`, `ape`, ...)"),
    f("name", Ty::Str, Req::May, "Name", "the flash file's name in the package"),
    f("size", Ty::Int, Req::Must, "Size", "bytes"),
    f("sha256", Ty::Str, Req::Must, "SHA-256", "the digest of the image as packaged"),
    f("decrypt", Ty::Enum(DECRYPT), Req::Must, "Decrypt", "the tools' outcome: `plain`; `supported` (decrypted, the checksum closes); `partial` (decrypted, no checksum to hold it to); `refused` (left encrypted); `not-attempted` (an image the tools do not decrypt)"),
];

#[rustfmt::skip]
const DSP_PROGRAM: &[Field] = &[
    f("slot", Ty::Enum(DSP_SLOT), Req::Must, "Slot", "which DSP of the build's node the program is for, by its agent id: `dsp` (a die's one DSP: a UPP's, a WD2's, a RAP's, a MAD's), `cdsp` and `adsp` (TIKU's two); where the program lies is not the slot's to say"),
    f("at", Ty::Str, Req::May, "At", "where it starts in the image"),
    f("size", Ty::Int, Req::Must, "Size", "bytes"),
    f("code_id", Ty::Str, Req::Must, "CodeId", "the SHA-256 of the program as the image holds it: its `CodeId`"),
];

#[rustfmt::skip]
const PACKAGE: &[Field] = &[
    f("file", Ty::Str, Req::Must, "File", "the package's file name on its shelf"),
    f("size", Ty::Int, Req::Must, "Size", "bytes"),
    f("sha256", Ty::Str, Req::Must, "SHA-256", "the digest of the package file"),
];

#[rustfmt::skip]
const BUILD: &[Field] = &[
    f("build", Ty::Str, Req::Must, "Build", "the build's identity: the SHA-256 of its plaintext (of its container where it stays encrypted)"),
    f("version", Ty::Str, Req::Null, "Version", "the software version, as the image spells it; `null` where it names none"),
    f("version_source", Ty::Str, Req::Null, "Read from", "where the version was read (`identity-block`, `sw.txt`)"),
    f("date", Ty::Str, Req::Null, "Date", "the build date the image prints"),
    f("variant", Ty::Str, Req::Null, "Variant", "the package's variant; not in the images"),
    f("status", Ty::Str, Req::Null, "Status", "retail, field test, engineering; not in the images"),
    f("decrypt", Ty::Enum(DECRYPT), Req::Must, "Decrypt", "the outcome for the build's software image"),
    f("designators", Ty::Strs, Req::Must, "Serves", "the product types the build's identity and packages name"),
    f("asic_ids", Ty::Strs, Req::Must, "ASIC ids", "the ASIC ids its containers accept"),
    f("block_table", Ty::Str, Req::Null, "Block table", "the SHA-256 of its hardware block address table; `null` where it carries none"),
    f("images", Ty::Maps(IMAGE), Req::Must, "Images", "the build's software images"),
    f("dsp_programs", Ty::Maps(DSP_PROGRAM), Req::Must, "DSP programs", "the DSP programs inside the build"),
    f("packages", Ty::Maps(PACKAGE), Req::Must, "Packages", "the packages that carry it"),
];

/// `builds.yaml`.
#[rustfmt::skip]
pub(crate) const BUILDS: &[Field] = &[
    f("schema", Ty::Int, Req::Must, "Schema", "the schema's version: 7"),
    f("designator", Ty::Str, Req::Must, "Type designator", "the product type, as in `facts.yaml`"),
    f("census", Ty::Enum(CENSUS), Req::Must, "Census", "as `summary.census` of `facts.yaml`"),
    f("library", Ty::Maps(LIBRARY_ROW), Req::Must, "In the library (the record)", "the record's counts, a row per designator spelling, and a row per other library that holds packages of the type"),
    f("census_packages", Ty::Int, Req::May, "Packages (the census)", "distinct package files that carry a build of the type"),
    f("locked_shelves", Ty::Strs, Req::May, "Locked shelves", "the locked shelves named for the product's model, each with its package count"),
    f("flash_ids", Ty::Strs, Req::May, "Flash ids", "every JEDEC `manufacturer:device` pair the flash drivers of its builds list"),
    f("builds", Ty::Maps(BUILD), Req::Must, "Builds", "a build per entry: digests, names and numbers only"),
];

#[rustfmt::skip]
const NOT_PRODUCT: &[Field] = &[
    f("designator", Ty::Str, Req::Must, "Designator", "as the record has it"),
    f("record_row", Ty::Int, Req::Must, "Row", "the row of the record's manifest (`prior:manifest`)"),
    f("packages", Ty::Int, Req::Must, "Packages", "packages the record files under it"),
    f("evidence", Ty::Str, Req::Must, "Evidence", "the evidence tag of the finding"),
    f("finding", Ty::Str, Req::Must, "Finding", "why it is not a product type"),
    f("source", Ty::Str, Req::Must, "Source", "where it was found"),
];

#[rustfmt::skip]
const DOCUMENTS_ONLY: &[Field] = &[
    f("designator", Ty::Str, Req::Must, "Designator", "the product type"),
    f("model", Ty::Str, Req::Must, "Model", "its marketing names"),
    f("radio", Ty::Str, Req::Must, "Radio", "its radio system"),
    f("finding", Ty::Str, Req::Must, "Finding", "what the documents say"),
    f("source", Ty::Str, Req::Must, "Source", "where"),
];

#[rustfmt::skip]
const OTHER_PLATFORM: &[Field] = &[
    f("designator", Ty::Str, Req::Must, "Designator", "the product type its shelf is named for"),
    f("model", Ty::Str, Req::Must, "Model", "the model its shelf is named for"),
    f("platform", Ty::Str, Req::Must, "Platform", "the image platform, as far as the census says"),
    f("finding", Ty::Str, Req::Must, "Finding", "what the census found on the shelf"),
    f("source", Ty::Str, Req::Must, "Source", "where"),
];

#[rustfmt::skip]
const LOCKED_SHELF: &[Field] = &[
    f("shelf", Ty::Str, Req::Must, "Shelf", "the shelf's file name"),
    f("packages", Ty::Int, Req::Must, "Packages", "locked packages on it"),
    f("product_types", Ty::Strs, Req::Must, "Product types", "the catalog's product types whose model the shelf is named for; empty where none"),
    f("note", Ty::Str, Req::May, "Note", "for a shelf no product type answers for: what is known of the model it is named for"),
    f("source", Ty::Str, Req::Must, "Source", "where"),
];

#[rustfmt::skip]
const FAMILY_CORRECTION: &[Field] = &[
    f("family", Ty::Str, Req::Must, "Family", "the family it concerns"),
    f("record", Ty::Str, Req::Must, "The record", "what the record says"),
    f("finding", Ty::Str, Req::Must, "The documents", "what the documents say"),
    f("source", Ty::Str, Req::Must, "Source", "the reading"),
];

/// `corrections.yaml`: what the catalog corrects in the record and no product folder holds.
#[rustfmt::skip]
pub(crate) const CORRECTIONS: &[Field] = &[
    f("schema", Ty::Int, Req::Must, "Schema", "the schema's version: 7"),
    f("not_products", Ty::Maps(NOT_PRODUCT), Req::Must, "Not product types", "designators of the record that are not product types"),
    f("documents_only", Ty::Maps(DOCUMENTS_ONLY), Req::Must, "In the documents only", "product types Nokia's documents cover and no image of the library names"),
    f("other_platforms", Ty::Maps(OTHER_PLATFORM), Req::Must, "Other platforms on the shelves", "product types with packages in the library and no build of a generation the catalog holds"),
    f("locked_shelves", Ty::Maps(LOCKED_SHELF), Req::Must, "Locked shelves", "the shelves whose packages the census could not open"),
    f("family_corrections", Ty::Maps(FAMILY_CORRECTION), Req::Must, "Family-level corrections", "corrections that belong to a family, not to one product"),
];

#[rustfmt::skip]
const FAMILY: &[Field] = &[
    f("id", Ty::Str, Req::Must, "Id", "the family's key: `summary.family` of its products"),
    f("generation", Ty::Enum(GENERATIONS), Req::Must, "Generation", "the generation folder its products live in"),
    f("name", Ty::Str, Req::Must, "Name", "the family's name"),
    f("what", Ty::Str, Req::Must, "What", "what it is, in plain words"),
];

#[rustfmt::skip]
const PROCESSOR: &[Field] = &[
    f("isa", Ty::Str, Req::Null, "ISA", "the instruction set of its core, where a source names it; `null` where none does"),
    f("program", Ty::Enum(PROGRAM), Req::Must, "Its program", "where its code comes from: `in-package` (a file of the phone's firmware package), `host-loaded` (the phone's software loads it at run time), `on-chip` (a ROM or a memory of its own, in no package), `unknown`"),
    f("interface", Ty::Str, Req::Must, "Interface", "what joins it to the phone's node: the bus, the port or the link"),
    f("needed_for", Ty::Str, Req::Must, "Needed for", "what of the phone depends on it"),
];

#[rustfmt::skip]
const NODE: &[Field] = &[
    f("id", Ty::Str, Req::Must, "Id", "the node's key: an entry of `summary.nodes`, named by its SoC line or part (`upp`, `rap`, `omap1`)"),
    f("role", Ty::Enum(NODE_ROLE), Req::Must, "Role", "`cellular` (a family's own node), `application` (an application processor beside it), `auxiliary` (a DSP of its own beside it)"),
    f("name", Ty::Str, Req::Must, "Name", "the node's name"),
    f("what", Ty::Str, Req::Must, "What", "what it is, in plain words"),
    f("processor", Ty::Map(PROCESSOR), Req::May, "Processor", "for a second processor beside the board's own nodes (a PDA side, a UI module): where its program comes from and what it is joined by"),
];

#[rustfmt::skip]
const KIND: &[Field] = &[
    f("id", Ty::Str, Req::Must, "Id", "the kind's key"),
    f("title", Ty::Str, Req::Must, "Title", "its heading in the overview"),
];

#[rustfmt::skip]
const ITEM: &[Field] = &[
    f("id", Ty::Str, Req::Must, "Id", "the item's key: what a product's `hardware` list names"),
    f("kind", Ty::Str, Req::Must, "Kind", "a kind of the `kinds` list"),
    f("name", Ty::Str, Req::Must, "Name", "the chip, part or class"),
    f("names", Ty::Strs, Req::Must, "Also printed", "other names, markings and spellings the documents and images use"),
    f("part_numbers", Ty::Strs, Req::Must, "Part numbers", "Nokia's codes for it, where a parts list prints them"),
    f("what", Ty::Str, Req::Must, "What", "what it is, in plain words"),
    f("processor", Ty::Map(PROCESSOR), Req::May, "Processor", "for a part with a program of its own: where its code comes from"),
    f("note", Ty::Str, Req::May, "Note", "a remark"),
    f("evidence", Ty::Str, Req::Must, "Evidence", "the evidence tag of the item's being there"),
    f("source", Ty::Str, Req::Must, "Source", "where it is read"),
    f("products", Ty::Strs, Req::Must, "Products", "the product types that carry it: written by the generator from the products' `hardware` lists"),
];

/// `hardware.yaml`: the hardware inventory: every chip and part the catalog's products carry.
#[rustfmt::skip]
pub(crate) const HARDWARE: &[Field] = &[
    f("schema", Ty::Int, Req::Must, "Schema", "the schema's version: 7"),
    f("families", Ty::Maps(FAMILY), Req::Must, "Families", "the families of main ASICs, per generation, in the index's order"),
    f("nodes", Ty::Maps(NODE), Req::Must, "Nodes", "the processor nodes a board is made of"),
    f("kinds", Ty::Maps(KIND), Req::Must, "Kinds", "the kinds of items, in the overview's order"),
    f("items", Ty::Maps(ITEM), Req::Must, "Items", "one entry per chip, part or class"),
];

#[rustfmt::skip]
const SOURCE_KIND: &[Field] = &[
    f("kind", Ty::Str, Req::Must, "Kind", "the kind's key: what a source's `kind` names"),
    f("description", Ty::Str, Req::Must, "What it is", "what a source of the kind is, and how a statement cites one"),
];

#[rustfmt::skip]
const SOURCE: &[Field] = &[
    f("id", Ty::Str, Req::Must, "Id", "what a statement cites it by: a prefix (`census`, `prior`, `doc`, `reading`, `survey`, `listing`, `web`), `:`, and lower-case letters, digits and `-` (`census:dct4`, `doc:<set>`); unique. In a citation what follows the id names the part, the set and page, or the row (`census:dct4 core`, `doc:<set>/<chapter> p. N`, `prior:manifest row 129`)"),
    f("kind", Ty::Str, Req::Must, "Kind", "a kind of the `kinds` list; the `doc:` sources, and they alone, are of the kind `service-documents`"),
    f("title", Ty::Str, Req::Must, "Title", "what it is called: a measurement's name, a web page's title, a set of Nokia's service documents by the models and the product types it covers"),
    f("publisher", Ty::Str, Req::May, "Publisher", "who published it, where someone did (`Nokia`)"),
    f("url", Ty::Str, Req::May, "Address", "a web page's address, `http(s)`"),
    f("archived", Ty::Str, Req::May, "Archive copy", "the Internet Archive's capture that was read, where the page survives only there"),
    f("read", Ty::Str, Req::May, "Read on", "the day a web page was read, `YYYY-MM-DD`: with `url`, and only with it"),
    f("date", Ty::Str, Req::May, "Date", "the day a measurement or a reading was made, `YYYY-MM-DD`"),
    f("designators", Ty::Strs, Req::May, "Product types", "a set of service documents' product types, as its name lists them"),
    f("description", Ty::Str, Req::May, "What it holds", "what the source holds, and how it was read or measured"),
];

/// `sources.yaml`: the sources the catalog's statements cite by id, public or its own.
#[rustfmt::skip]
pub(crate) const SOURCES_FILE: &[Field] = &[
    f("schema", Ty::Int, Req::Must, "Schema", "the schema's version: 7"),
    f("kinds", Ty::Maps(SOURCE_KIND), Req::Must, "Kinds", "the kinds of source, each described once"),
    f("sources", Ty::Maps(SOURCE), Req::Must, "Sources", "one entry a source, every one cited: the catalog's measurements, the work it started from, its readings, the surveys, the listings, the web pages, then Nokia's service documents"),
];

/// The fields of the section `key` of [`FACTS`].
pub(crate) fn section(key: &str) -> &'static [Field] {
    FACTS.iter().find(|x| x.key == key).map_or(&[], |x| match x.ty {
        Ty::Map(fields) => fields,
        _ => &[],
    })
}

/// The title of the section `key` of [`FACTS`].
pub(crate) fn section_title(key: &str) -> &'static str {
    FACTS.iter().find(|x| x.key == key).map_or("", |x| x.title)
}

/// Whether `e` is an evidence string: one tag, or several distinct tags separated by one space.
pub(crate) fn is_evidence(e: &str) -> bool {
    let tags: Vec<&str> = e.split(' ').collect();
    !tags.is_empty()
        && tags.iter().all(|t| TAGS.contains(t))
        && tags.iter().enumerate().all(|(i, t)| !tags[..i].contains(t))
}

/// What a paragraph may not hold: the marks of Markdown and of HTML (plain text).
const MARKUP: &[char] = &['`', '*', '_', '[', ']', '<', '>', '|', '#'];

/// A type in words, for the errors and `SCHEMA.md`.
pub(crate) fn describe(ty: Ty) -> String {
    match ty {
        Ty::Str => "a string".to_owned(),
        Ty::Int => "an integer".to_owned(),
        Ty::Enum(set) => format!("one of `{}`", set.join("`, `")),
        Ty::Strs => "a list of strings".to_owned(),
        Ty::Enums(set) => format!("a list of `{}`", set.join("`, `")),
        Ty::Facts => "a fact, or a list of facts".to_owned(),
        Ty::Paragraph => "a paragraph, or a list of paragraphs".to_owned(),
        Ty::Notable => "a list of notable facts".to_owned(),
        Ty::Map(_) => "a mapping".to_owned(),
        Ty::Maps(_) => "a list of mappings".to_owned(),
    }
}

/// Holds a document to its schema: every finding, each with the path of its key.
pub(crate) fn check(v: &Value, fields: &[Field]) -> Vec<String> {
    let mut errs = Vec::new();
    check_map(v, fields, "", &mut errs);
    errs
}

/// A fact in its canonical form, its value a paragraph's block (`Value::Text`) where `paragraph` and known.
fn canonical_fact(v: &Value, paragraph: bool) -> Value {
    let fact = canonical(v, FACT);
    if !paragraph {
        return fact;
    }
    match fact {
        Value::Map(entries) => Value::Map(
            entries
                .into_iter()
                .map(|(k, x)| match x {
                    Value::Str(s) | Value::Text(s) if k == "value" => (k, Value::Text(s)),
                    other => (k, other),
                })
                .collect(),
        ),
        other => other,
    }
}

fn canonical_value(v: &Value, ty: Ty) -> Value {
    let paragraph = matches!(ty, Ty::Paragraph | Ty::Notable);
    match (ty, v) {
        (Ty::Map(fields), Value::Map(_)) => canonical(v, fields),
        (Ty::Maps(fields), Value::Seq(items)) => Value::Seq(items.iter().map(|it| canonical(it, fields)).collect()),
        (Ty::Facts | Ty::Paragraph, Value::Map(_)) => canonical_fact(v, paragraph),
        (Ty::Facts | Ty::Paragraph, Value::Seq(items)) => match items.as_slice() {
            [one] => canonical_fact(one, paragraph),
            _ => Value::Seq(items.iter().map(|it| canonical_fact(it, paragraph)).collect()),
        },
        (Ty::Notable, Value::Seq(items)) => Value::Seq(items.iter().map(|it| canonical_fact(it, true)).collect()),
        // a paragraph's block where the schema holds no paragraph is written back as a quoted string
        (_, Value::Text(s)) => Value::Str(s.clone()),
        _ => v.clone(),
    }
}

/// The document with its keys in the schema's order and its optional nulls dropped (unknown keys keep their place at
/// the end, for [`check`] to name).
pub(crate) fn canonical(v: &Value, fields: &[Field]) -> Value {
    let Value::Map(entries) = v else {
        return v.clone();
    };
    let mut out = Vec::with_capacity(entries.len());
    for field in fields {
        match v.get(field.key) {
            None => {}
            Some(Value::Null) if field.req == Req::May => {}
            Some(x) => out.push((field.key.to_owned(), canonical_value(x, field.ty))),
        }
    }
    for (k, x) in entries {
        if !fields.iter().any(|field| field.key == k) {
            out.push((k.clone(), x.clone()));
        }
    }
    Value::Map(out)
}

/// The fact cells of the section `key` of [`FACTS`]: its keys that hold a fact or a list of facts (a paragraph's
/// among them, and the notable facts).
pub(crate) fn cells(key: &str) -> impl Iterator<Item = &'static Field> {
    section(key)
        .iter()
        .filter(|x| matches!(x.ty, Ty::Facts | Ty::Paragraph | Ty::Notable))
}

/// The keys `section.key` a conflict may be about and a hardware item may be read from.
pub(crate) fn cell_keys() -> Vec<String> {
    let mut out = Vec::new();
    for section in SECTIONS {
        for field in cells(section) {
            out.push(format!("{section}.{}", field.key));
        }
    }
    for field in section("sources") {
        out.push(format!("sources.{}", field.key));
    }
    out
}

#[cfg(test)]
mod tests;
