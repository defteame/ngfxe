// SPDX-License-Identifier: MPL-2.0

//! Section names composed by the node: a model declares a leaf, its node composes the local name, and the layer that
//! holds the nodes adds the node's id.
//!
//! **A model declares a [`Leaf`], never a whole name:** its name on any node (`ctsi`, `uem`; a core's is its
//! instruction set, `arm`, `c55x`), its version and its owner ([`leaf!`](crate::leaf)). It never says *where* it sits,
//! so a block reused by a second SoC, a second copy of a block and a second processor of one kind each get their own
//! section without changing the model. A section's name in a snapshot is
//!
//! ```text
//! <node id>.<local name>        the local name: [<agent>.]<leaf>[.<instance>][.<sub>]
//! ```
//!
//! **The node composes the local name** ([`Sections`], [`Place`]). `<agent>` names the core, for a processor's own
//! sections only, so two cores of one kind never clash (`cdsp.c55x`, `adsp.c55x`). `<instance>` names the copy where
//! the node holds several: the agent it serves or the block's name (`dspmif.adsp`; three PLLs, `pll.DSPPLL`). `<sub>`
//! is a further section of the model ([`Leaf::sub`]), after the instance since it belongs to that copy
//! (`dspmif.adsp.lle`).
//!
//! **The machine's layout adds the node's id** (`ngfxe-emu-machine`'s `Layout::Tree`: `tiku.dspmif.adsp`, `cmt.uem`),
//! as the board's surface does for media and inspectors (`upp.nor`). A node never writes its own id into a name, so it
//! can sit under any id.
//!
//! **The parts are kept as fields** ([`Parts`]), never parsed from a name: `mfi.tx` is a leaf and its sub, `pll.DSPPLL`
//! a leaf and its instance, `sim.card` one leaf.
//!
//! **A kept format** ([`Sections::of_record`]): a one-node machine whose saved format is fixed keeps that format's
//! names in a table (a group most leaves sit under; flat leaves with their recorded names).
//!
//! **Clashes are refused when the node is built** ([`SectionError::Clash`]), with both owners named, before any
//! snapshot could mix them; so is a name the registry cannot hold ([`SectionError::Name`]). The machine refuses two
//! nodes under one id.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::ops::Deref;

/// A section's name as a registry holds it: 1 to [`SectionName::MAX`] bytes, inline, so a declaration is a plain
/// value (a constant when written whole).
#[derive(Copy, Clone, PartialEq, Eq, Hash)]
pub struct SectionName {
    len: u8,
    /// Zero past `len`, so equal names are equal values.
    bytes: [u8; SectionName::MAX],
}

impl SectionName {
    /// The longest name the snapshot registry takes, in bytes (`ngfxe-emu-state`'s `NAME_MAX` less the NUL).
    pub const MAX: usize = 39;

    /// A name written whole.
    ///
    /// # Panics
    ///
    /// An empty name or one longer than [`SectionName::MAX`] (at compile time for a constant).
    #[must_use]
    pub const fn new(name: &str) -> SectionName {
        match SectionName::try_new(name) {
            Some(n) => n,
            None => panic!("a section name is 1 to 39 bytes"),
        }
    }

    /// A name written whole; `None` when it is empty or too long.
    #[must_use]
    pub const fn try_new(name: &str) -> Option<SectionName> {
        let b = name.as_bytes();
        if b.is_empty() || b.len() > SectionName::MAX {
            return None;
        }
        let mut bytes = [0u8; SectionName::MAX];
        let mut i = 0;
        while i < b.len() {
            bytes[i] = b[i];
            i += 1;
        }
        Some(SectionName {
            len: b.len() as u8,
            bytes,
        })
    }

    /// The non-empty parts joined by dots; `None` when nothing is left or the name is too long.
    #[must_use]
    pub fn join(parts: &[&str]) -> Option<SectionName> {
        let mut bytes = [0u8; SectionName::MAX];
        let mut len = 0usize;
        for p in parts.iter().filter(|p| !p.is_empty()) {
            let sep = usize::from(len != 0);
            let end = len + sep + p.len();
            if end > SectionName::MAX {
                return None;
            }
            if sep != 0 {
                bytes[len] = b'.';
            }
            bytes[len + sep..end].copy_from_slice(p.as_bytes());
            len = end;
        }
        (len != 0).then_some(SectionName { len: len as u8, bytes })
    }

    /// The name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        // whole strings and dots only ever go in, so the bytes are a string
        core::str::from_utf8(&self.bytes[..usize::from(self.len)]).unwrap_or_default()
    }
}

impl Deref for SectionName {
    type Target = str;
    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl AsRef<str> for SectionName {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Display for SectionName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl fmt::Debug for SectionName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

impl PartialEq<str> for SectionName {
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}

impl PartialEq<&str> for SectionName {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

/// What a model declares of a section it saves: its name, version and owner, never where it sits. Made by
/// [`leaf!`](crate::leaf).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Leaf {
    /// The model's name on any node (`ctsi`, `uem`; a model in a group keeps the group's dots, `sim.card`). A core's
    /// is its instruction set (`arm`, `c55x`), never a product or a role (`cpu`): one core crate runs every node's
    /// core of that set.
    pub name: &'static str,
    /// A further section of the model, empty for its first: the block's DSP side (`lle`), a unit inside it (`codec`).
    pub sub: &'static str,
    /// The section's version, raised when the saved shape changes.
    pub version: u32,
    /// The oldest version whose files this one reads as its own ([`Leaf::reading_from`]); [`Leaf::version`] unless
    /// the leaf says so.
    pub reads_from: u32,
    /// The module that declares the leaf (`ngfxe_ip_upp::ctsi`).
    pub owner: &'static str,
}

impl Leaf {
    /// A leaf (use [`leaf!`](crate::leaf), which passes the declaring module as its owner).
    #[must_use]
    pub const fn new(name: &'static str, sub: &'static str, version: u32, owner: &'static str) -> Leaf {
        Leaf {
            name,
            sub,
            version,
            reads_from: version,
            owner,
        }
    }

    /// This leaf reading the files of versions `oldest` to its own as its own, so that the snapshots saved before still
    /// load: for a version raised where the saved bytes stayed the same (its fields named, say), or where the visit gives
    /// a field the older one did not save its value ([`Visitor::saved_version`](crate::Visitor::saved_version)). A load
    /// refuses any other version as before.
    #[must_use]
    pub const fn reading_from(mut self, oldest: u32) -> Leaf {
        self.reads_from = oldest;
        self
    }

    /// Why this leaf has no name at `at` ([`SectionError::Name`]'s text).
    fn unnameable(&self, at: Place) -> String {
        let mut why = format!(
            "the section of {} (leaf '{}', sub '{}') has no name of 1 to {} bytes",
            self.owner,
            self.name,
            self.sub,
            SectionName::MAX
        );
        if !at.agent.is_empty() || !at.instance.is_empty() {
            why.push_str(&format!(" (agent '{}', instance '{}')", at.agent, at.instance));
        }
        why
    }
}

/// A [`Leaf`] owned by the declaring module: `leaf!("ctsi", STATE_VERSION)`, or with a sub-section,
/// `leaf!("pll", "lle", LLE_STATE_VERSION)`.
#[macro_export]
macro_rules! leaf {
    ($name:expr, $version:expr) => {
        $crate::section::Leaf::new($name, "", $version, ::core::module_path!())
    };
    ($name:expr, $sub:expr, $version:expr) => {
        $crate::section::Leaf::new($name, $sub, $version, ::core::module_path!())
    };
}

/// A [`SectionDecl`] named whole, owned by the declaring module, for a machine's own section or a test node's:
/// `section!("runner", RUNNER_STATE_VERSION)`. A model declares a [`leaf!`](crate::leaf) instead.
#[macro_export]
macro_rules! section {
    ($name:expr, $version:expr) => {
        $crate::SectionDecl::whole($name, $version, ::core::module_path!())
    };
}

/// Where a model sits in its node, for its sections' names: constant rows of the node's tables.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Place {
    /// The core's agent, for a processor's own sections; else empty.
    pub agent: &'static str,
    /// Which copy of the block, where the node holds several; else empty.
    pub instance: &'static str,
}

impl Place {
    /// The node's only copy of a block, part or companion: `<leaf>`.
    pub const ONLY: Place = Place {
        agent: "",
        instance: "",
    };

    /// One of several copies: `<leaf>.<instance>`.
    #[must_use]
    pub const fn instance(instance: &'static str) -> Place {
        Place { agent: "", instance }
    }

    /// Agent `agent`'s core and that processor's own sections: `<agent>.<leaf>`.
    #[must_use]
    pub const fn core(agent: &'static str) -> Place {
        Place { agent, instance: "" }
    }
}

/// What a section's name was composed from, kept beside it: a name's dots do not say which segment is which.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Parts {
    /// The agent, for a processor's own section; else empty.
    pub agent: &'static str,
    /// The model's leaf ([`Leaf::name`]); for a section written whole, its whole name.
    pub leaf: &'static str,
    /// Which copy; empty for the only one.
    pub instance: &'static str,
    /// The model's further section ([`Leaf::sub`]); empty for its first.
    pub sub: &'static str,
}

impl Parts {
    /// A section written whole: all of it is the leaf.
    #[must_use]
    pub const fn whole(name: &'static str) -> Parts {
        Parts {
            agent: "",
            leaf: name,
            instance: "",
            sub: "",
        }
    }
}

/// A snapshot section a node (or a machine) declares: a registry entry without the function.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct SectionDecl {
    /// Its name in its node: composed (`ctsi`, `mcu.arm`, `dspmif.adsp.lle`), a kept format's (`upp.ctsi`, `ctx`, `cpu`
    /// on the UPP node), or a machine's own (`runner`).
    pub name: SectionName,
    /// Its version (the section shapes' golden holds each).
    pub version: u32,
    /// The oldest version whose files it reads as its own ([`Leaf::reads_from`]).
    pub reads_from: u32,
    /// Whether a snapshot may lack it (`scenario`).
    pub optional: bool,
    /// The module that declared its leaf (`ngfxe_ip_upp::ctsi`) or wrote it whole, which raises the version when the
    /// shape changes (the section shapes' golden names it).
    pub owner: &'static str,
    /// What the name was composed from.
    pub parts: Parts,
}

impl SectionDecl {
    /// A section named whole, owned by `owner` (use [`section!`](crate::section!)).
    ///
    /// # Panics
    ///
    /// An empty name or one longer than [`SectionName::MAX`] (at compile time for a constant).
    #[must_use]
    pub const fn whole(name: &'static str, version: u32, owner: &'static str) -> SectionDecl {
        SectionDecl {
            name: SectionName::new(name),
            version,
            reads_from: version,
            optional: false,
            owner,
            parts: Parts::whole(name),
        }
    }

    /// The same section, which a snapshot may lack.
    #[must_use]
    pub const fn or_absent(mut self) -> SectionDecl {
        self.optional = true;
        self
    }
}

/// Why a node's sections could not be composed; the node's build is refused.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum SectionError {
    /// Two sections of one node compose to one name.
    Clash {
        /// The name both compose to.
        name: SectionName,
        /// Who owns the section composed first.
        first: &'static str,
        /// Who owns the one refused.
        second: &'static str,
    },
    /// A section has no name the registry takes (nothing to compose, or more than [`SectionName::MAX`] bytes); the
    /// text says whose and from what.
    Name(String),
}

impl fmt::Display for SectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SectionError::Clash { name, first, second } if first == second => write!(
                f,
                "section '{name}' is composed twice, by {first} and by {second} again -- a second copy of a block \
                 takes an instance"
            ),
            SectionError::Clash { name, first, second } => write!(
                f,
                "section '{name}' is composed twice, by {first} and by {second} -- two models declare one leaf"
            ),
            SectionError::Name(why) => f.write_str(why),
        }
    }
}

impl core::error::Error for SectionError {}

/// A node's sections in registration order, with the local names the node composes (or a kept format's). The
/// machine's layout puts them under the node's id.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Sections {
    /// A kept format's group (empty: none).
    group: &'static str,
    /// A kept format's flat leaves, with their recorded names.
    flat: &'static [(&'static str, &'static str)],
    decls: Vec<SectionDecl>,
}

impl Sections {
    /// No sections yet, each to be named `[<agent>.]<leaf>[.<instance>][.<sub>]`.
    #[must_use]
    pub const fn new() -> Sections {
        Sections {
            group: "",
            flat: &[],
            decls: Vec::new(),
        }
    }

    /// No sections yet, named as a kept saved format names them: a leaf in `flat` (`(leaf, recorded name)`) as
    /// `<recorded>[.<instance>][.<sub>]`, every other leaf as `<group>.[<agent>.]<leaf>[.<instance>][.<sub>]`. The
    /// machine's layout adds nothing. A new node uses [`Sections::new`].
    #[must_use]
    pub const fn of_record(group: &'static str, flat: &'static [(&'static str, &'static str)]) -> Sections {
        Sections {
            group,
            flat,
            decls: Vec::new(),
        }
    }

    /// The name of `leaf` at `at` in this node, without declaring it.
    ///
    /// # Errors
    ///
    /// [`SectionError::Name`]: nothing to compose, or too long.
    pub fn name(&self, at: Place, leaf: &Leaf) -> Result<SectionName, SectionError> {
        let parts = match self.flat.iter().find(|r| r.0 == leaf.name) {
            Some(&(_, recorded)) => ["", "", recorded, at.instance, leaf.sub],
            None => [self.group, at.agent, leaf.name, at.instance, leaf.sub],
        };
        SectionName::join(&parts).ok_or_else(|| SectionError::Name(leaf.unnameable(at)))
    }

    /// Declares the node's only copy of `leaf`: `<leaf>[.<sub>]`.
    ///
    /// # Errors
    ///
    /// As [`Sections::add_at`].
    pub fn add(&mut self, leaf: &Leaf) -> Result<usize, SectionError> {
        self.add_at(Place::ONLY, leaf)
    }

    /// Declares `leaf` at `at` after the sections so far; returns its index.
    ///
    /// # Errors
    ///
    /// [`SectionError::Clash`] when the node already composed the name, [`SectionError::Name`] when it has none;
    /// nothing is declared then.
    pub fn add_at(&mut self, at: Place, leaf: &Leaf) -> Result<usize, SectionError> {
        let name = self.name(at, leaf)?;
        if let Some(first) = self.decls.iter().find(|d| d.name == name) {
            return Err(SectionError::Clash {
                name,
                first: first.owner,
                second: leaf.owner,
            });
        }
        self.decls.push(SectionDecl {
            name,
            version: leaf.version,
            reads_from: leaf.reads_from,
            optional: false,
            owner: leaf.owner,
            parts: Parts {
                agent: at.agent,
                leaf: leaf.name,
                instance: at.instance,
                sub: leaf.sub,
            },
        });
        Ok(self.decls.len() - 1)
    }

    /// The sections declared, in order ([`Node::sections`](crate::Node::sections) returns them).
    #[must_use]
    pub fn decls(&self) -> &[SectionDecl] {
        &self.decls
    }

    /// The same, owned.
    #[must_use]
    pub fn into_decls(self) -> Vec<SectionDecl> {
        self.decls
    }
}

/// A node's section table being composed: each section's role `S` (what the node visits for it) beside its name, in
/// registration order. After the first refusal nothing more is declared.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SectionTable<S> {
    secs: Vec<S>,
    names: Sections,
    refused: Option<SectionError>,
}

impl<S> SectionTable<S> {
    /// An empty table naming its sections as `names` does.
    #[must_use]
    pub const fn new(names: Sections) -> SectionTable<S> {
        SectionTable {
            secs: Vec::new(),
            names,
            refused: None,
        }
    }

    /// The node's only copy of `leaf`, as `sec`.
    pub fn add(&mut self, sec: S, leaf: &Leaf) {
        self.add_at(sec, Place::ONLY, leaf);
    }

    /// `leaf` at `at`, as `sec`, after the sections so far.
    pub fn add_at(&mut self, sec: S, at: Place, leaf: &Leaf) {
        if self.refused.is_some() {
            return;
        }
        match self.names.add_at(at, leaf) {
            Ok(_) => self.secs.push(sec),
            Err(e) => self.refused = Some(e),
        }
    }

    /// The roles and their declarations, each in registration order.
    ///
    /// # Errors
    ///
    /// The first refusal.
    pub fn finish(self) -> Result<(Vec<S>, Vec<SectionDecl>), SectionError> {
        match self.refused {
            Some(e) => Err(e),
            None => Ok((self.secs, self.names.into_decls())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;

    // a block and its second section, a core named for its instruction set, a part in a group, a SoC's own state
    const BLOCK: Leaf = leaf!("mailbox", 1);
    const BLOCK_SIDE: Leaf = leaf!("mailbox", "far", 2);
    const CORE: Leaf = leaf!("isa", 5);
    const CORE_SIDE: Leaf = leaf!("isa", "gate", 1);
    const PART: Leaf = leaf!("slot.card", 1);
    const OWN: Leaf = leaf!("soc", 3);

    fn names(s: &Sections) -> Vec<&str> {
        s.decls().iter().map(|d| d.name.as_str()).collect()
    }

    #[test]
    fn a_node_composes_local_names_and_never_its_own_id() {
        let mut s = Sections::new();
        for (at, leaf) in [
            (Place::ONLY, OWN),
            (Place::ONLY, BLOCK),
            (Place::ONLY, BLOCK_SIDE),
            (Place::instance("b"), BLOCK),
            (Place::instance("b"), BLOCK_SIDE),
            (Place::core("a"), CORE),
            (Place::core("a"), CORE_SIDE),
            (Place::core("b"), CORE),
            (Place::ONLY, PART),
        ] {
            s.add_at(at, &leaf).unwrap();
        }
        assert_eq!(
            names(&s),
            [
                "soc",
                "mailbox",
                "mailbox.far",
                "mailbox.b",
                "mailbox.b.far",
                "a.isa",
                "a.isa.gate",
                "b.isa",
                "slot.card",
            ]
        );
        // the version and owner are the leaf's
        let d = s.decls()[2];
        assert_eq!((d.version, d.optional, d.owner), (2, false, module_path!()));
        // what each name was composed from stays beside it: `mailbox.far` a sub, `mailbox.b` an instance
        let parts = |i: usize| {
            let p = s.decls()[i].parts;
            (p.agent, p.leaf, p.instance, p.sub)
        };
        assert_eq!(parts(2), ("", "mailbox", "", "far"));
        assert_eq!(parts(3), ("", "mailbox", "b", ""));
        assert_eq!(parts(4), ("", "mailbox", "b", "far"));
        assert_eq!(parts(6), ("a", "isa", "", "gate"));
        assert_eq!(parts(8), ("", "slot.card", "", ""));
    }

    #[test]
    fn a_table_keeps_each_role_beside_its_name_until_the_first_refusal() {
        let mut t = SectionTable::new(Sections::new());
        t.add(1u8, &OWN);
        t.add_at(2, Place::instance("b"), &BLOCK);
        t.add_at(3, Place::core("a"), &CORE);
        let (secs, decls) = t.clone().finish().unwrap();
        assert_eq!(secs, [1, 2, 3]);
        let names: Vec<&str> = decls.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["soc", "mailbox.b", "a.isa"]);
        // a clash refuses, and nothing after it is declared
        t.add(4, &OWN);
        t.add(5, &PART);
        let e = t.finish().unwrap_err();
        assert!(matches!(e, SectionError::Clash { .. }), "{e}");
        assert!(e.to_string().contains("'soc'"), "{e}");
    }

    #[test]
    fn a_format_of_record_keeps_its_names() {
        // the group the format wrote its blocks under; what it wrote flat, a core under the name it recorded
        const FLAT: &[(&str, &str)] = &[("isa", "main"), ("slot.card", "slot.card"), ("soc", "first")];
        let mut s = Sections::of_record("first", FLAT);
        s.add(&BLOCK).unwrap();
        s.add_at(Place::instance("b"), &BLOCK_SIDE).unwrap();
        s.add_at(Place::core("a"), &CORE).unwrap();
        s.add_at(Place::core("a"), &CORE_SIDE).unwrap();
        s.add(&PART).unwrap();
        s.add(&OWN).unwrap();
        // the group on what the format wrote under it; neither group nor agent on a flat leaf, and the recorded name
        assert_eq!(
            names(&s),
            [
                "first.mailbox",
                "first.mailbox.b.far",
                "main",
                "main.gate",
                "slot.card",
                "first"
            ]
        );
        // the parts are the model's and the node's, whatever the format recorded: the core's leaf, its agent
        let p = s.decls()[3].parts;
        assert_eq!((p.agent, p.leaf, p.instance, p.sub), ("a", "isa", "", "gate"));
        // an instance still tells a flat leaf's copies apart
        let page = leaf!("slot.card", 1);
        assert_eq!(s.name(Place::instance("0800"), &page).unwrap(), "slot.card.0800");
    }

    #[test]
    fn a_clash_is_refused_with_both_owners() {
        let mut s = Sections::new();
        s.add(&BLOCK).unwrap();
        // a second copy with no instance
        let e = s.add(&BLOCK).unwrap_err();
        let SectionError::Clash { name, first, second } = &e else {
            panic!("{e:?}")
        };
        assert_eq!((name.as_str(), *first, *second), ("mailbox", BLOCK.owner, BLOCK.owner));
        let said = e.to_string();
        assert!(
            said.starts_with("section 'mailbox' is composed twice, by ")
                && said.ends_with("again -- a second copy of a block takes an instance"),
            "{said}"
        );
        // two models, one leaf
        let other = Leaf::new("mailbox", "", 7, "another::model");
        let e = s.add(&other).unwrap_err().to_string();
        assert!(
            e.contains(BLOCK.owner) && e.ends_with("by another::model -- two models declare one leaf"),
            "{e}"
        );
        // nothing was declared by the refusals; its instance is
        assert_eq!(names(&s), ["mailbox"]);
        s.add_at(Place::instance("b"), &BLOCK).unwrap();
        assert_eq!(names(&s), ["mailbox", "mailbox.b"]);
    }

    #[test]
    fn a_name_the_registry_cannot_hold_is_refused() {
        let mut s = Sections::new();
        let e = s
            .add_at(
                Place::instance("an-instance-with-a-very-long-name-of-its-own"),
                &BLOCK_SIDE,
            )
            .unwrap_err();
        let SectionError::Name(why) = &e else { panic!("{e:?}") };
        assert!(
            why.contains("leaf 'mailbox', sub 'far'")
                && why.contains("instance 'an-instance-with-a-very-long-name-of-its-own'"),
            "{why}"
        );
        assert!(s.decls().is_empty());
        // a leaf with no name: nothing to compose
        assert!(matches!(s.add(&leaf!("", 1)), Err(SectionError::Name(_))));
        // the bound itself
        let max = "x".repeat(SectionName::MAX);
        assert_eq!(SectionName::try_new(&max).map(|n| n.len()), Some(SectionName::MAX));
        assert!(SectionName::try_new(&(max + "x")).is_none() && SectionName::try_new("").is_none());
        assert!(SectionName::join(&["", ""]).is_none());
    }

    #[test]
    fn a_name_is_a_value() {
        const CPU: SectionName = SectionName::new("cpu");
        assert_eq!(CPU, SectionName::join(&["", "cpu", ""]).unwrap());
        assert_eq!(CPU, "cpu");
        assert_eq!(
            (CPU.to_string(), alloc::format!("{CPU:?}")),
            ("cpu".to_string(), "\"cpu\"".to_string())
        );
        assert_eq!(
            SectionName::join(&["soc", "", "pll", "MAIN", "far"]).unwrap(),
            "soc.pll.MAIN.far"
        );
        // written whole: a machine's own, at its owner
        let d = section!("runner", 1);
        assert_eq!(
            (d.name.as_str(), d.version, d.optional, d.owner),
            ("runner", 1, false, module_path!())
        );
        assert!(d.or_absent().optional);
        assert_eq!(d.parts, Parts::whole("runner"));
    }
}
