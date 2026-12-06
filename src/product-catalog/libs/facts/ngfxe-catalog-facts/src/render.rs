// SPDX-License-Identifier: MPL-2.0

//! The generated tables: the counts, the corrections to the record, the coverage, `SCHEMA.md`'s key tables and
//! `index.yaml`. A link to a product type is a link to its `facts.yaml`.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use super::dates;
use super::hardware::Inventory;
use super::schema::{self, Field, Req, Ty};
use super::yaml::Value;

/// One product type: its folder and its two files, read and held to the schema.
pub(crate) struct Product {
    /// The generation folder (`dct4`).
    pub(crate) generation: String,
    /// The product's folder (`<model>-<designator>`).
    pub(crate) folder: String,
    /// `facts.yaml`.
    pub(crate) facts: Value,
    /// `builds.yaml`.
    pub(crate) builds: Value,
}

const NULL: Value = Value::Null;

impl Product {
    /// The summary mapping.
    pub(crate) fn summary(&self) -> &Value {
        self.facts.get("summary").unwrap_or(&NULL)
    }

    /// The type designator.
    pub(crate) fn designator(&self) -> &str {
        self.summary().text("designator")
    }

    /// The marketing model.
    pub(crate) fn model(&self) -> &str {
        self.summary().text("model")
    }

    /// The family.
    pub(crate) fn family(&self) -> &str {
        self.summary().text("family")
    }

    /// The inventory items it carries: its `hardware` list.
    pub(crate) fn hardware(&self) -> &[Value] {
        self.facts.get("hardware").map(Value::items).unwrap_or_default()
    }

    /// The builds the census read.
    pub(crate) fn build_list(&self) -> &[Value] {
        self.builds.get("builds").map(Value::items).unwrap_or_default()
    }

    /// Whether it carries the inventory item `id`.
    pub(crate) fn carries(&self, id: &str) -> bool {
        self.hardware().iter().any(|h| h.text("item") == id)
    }

    /// Its `facts.yaml`, from the catalog's root: where a link to the product type goes.
    pub(crate) fn facts_file(&self) -> String {
        format!("{}/{}/facts.yaml", self.generation, self.folder)
    }

    /// The open questions: those not answered yet.
    pub(crate) fn open_questions(&self) -> Vec<&Value> {
        self.questions()
            .iter()
            .filter(|q| q.text("closes_by") != "answered")
            .collect()
    }

    /// The conflicts of a kind.
    pub(crate) fn conflicts(&self, kind: &str) -> Vec<&Value> {
        self.facts
            .at(&["open_questions", "conflicts"])
            .map(|c| c.items().iter().filter(|x| x.text("kind") == kind).collect())
            .unwrap_or_default()
    }

    /// The questions, answered or not.
    pub(crate) fn questions(&self) -> &[Value] {
        self.facts
            .at(&["open_questions", "questions"])
            .map(Value::items)
            .unwrap_or_default()
    }

    /// The cells of the document sections that hold nothing but unknowns, as `section.key`.
    pub(crate) fn unknown_cells(&self) -> Vec<String> {
        let mut out = Vec::new();
        for section in DOCUMENT_SECTIONS {
            for field in schema::cells(section) {
                if let Some(cell) = self.facts.at(&[section, field.key])
                    && cell_state(cell) == Cell::Unknown
                {
                    out.push(format!("{section}.{}", field.key));
                }
            }
        }
        out
    }
}

/// The sections the document lenses fill.
pub(crate) const DOCUMENT_SECTIONS: &[&str] = &["identity", "silicon", "memory", "parts", "boards"];

/// What a cell holds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Cell {
    /// Every statement has a value and none flags an unknown.
    Filled,
    /// Statements with a value, and an unknown beside or inside them.
    Partly,
    /// Nothing but unknowns.
    Unknown,
}

/// The statements of a cell: the fact, or the facts of the list.
pub(crate) fn statements(cell: &Value) -> Vec<&Value> {
    match cell {
        Value::Seq(items) => items.iter().collect(),
        Value::Map(_) => vec![cell],
        _ => Vec::new(),
    }
}

/// Whether a cell is filled, partly unknown or unknown.
pub(crate) fn cell_state(cell: &Value) -> Cell {
    let st = statements(cell);
    let known = st
        .iter()
        .filter(|s| s.get("value").is_some_and(|v| v.as_str().is_some()))
        .count();
    let flagged = st.iter().any(|s| s.text("evidence").split(' ').any(|t| t == "[U]"));
    if known == 0 {
        Cell::Unknown
    } else if flagged {
        Cell::Partly
    } else {
        Cell::Filled
    }
}

/// Text for a Markdown table cell or a paragraph: nothing in it opens a link, a tag, an emphasis or a column.
pub(crate) fn md(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    let mut prev = '\0';
    for c in s.chars() {
        match c {
            '|' => out.push_str("\\|"),
            '<' => out.push_str("&lt;"),
            '*' => out.push_str("\\*"),
            '`' => out.push('\''),
            '(' if prev == ']' => out.push_str("\\("),
            '\n' | '\r' | '\t' => out.push(' '),
            c => out.push(c),
        }
        prev = c;
    }
    out
}

/// A string as inline code (backticks cannot be escaped inside a code span: they become apostrophes).
pub(crate) fn code(s: &str) -> String {
    format!("`{}`", s.replace('`', "'").replace('|', "/"))
}

/// A node's or an item's processor of its own, as a table cell: its ISA, where its program comes from, what joins it
/// and what depends on it; `—` where it has none.
pub(crate) fn processor(x: &Value) -> String {
    let Some(p) = x.get("processor") else {
        return "—".to_owned();
    };
    let isa = p
        .get("isa")
        .and_then(Value::as_str)
        .map_or(String::new(), |isa| format!("{}; ", md(isa)));
    format!(
        "{isa}its program {}; at {}; needed for {}",
        p.text("program"),
        md(p.text("interface")),
        md(p.text("needed_for"))
    )
}

fn opt(v: Option<&Value>) -> String {
    match v {
        Some(Value::Str(s)) => md(s),
        Some(Value::Int(n)) => n.to_string(),
        _ => "—".to_owned(),
    }
}

/// A sort key that reads numbers as numbers (`2220 slide` before `10000`; names after numbers).
pub(crate) fn natural_key(s: &str) -> Vec<(u8, u64, String)> {
    let mut out = Vec::new();
    let mut chars = s.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_ascii_digit() {
            let mut n: u64 = 0;
            while let Some(d) = chars.peek().and_then(|c| c.to_digit(10)) {
                n = n.saturating_mul(10).saturating_add(u64::from(d));
                chars.next();
            }
            out.push((0, n, String::new()));
        } else {
            let mut t = String::new();
            while let Some(&c) = chars.peek() {
                if c.is_ascii_digit() {
                    break;
                }
                t.push(c.to_ascii_lowercase());
                chars.next();
            }
            out.push((1, 0, t));
        }
    }
    out
}

/// The products in the index's order: generation, family (the inventory's order), model, designator.
pub(crate) fn ordered<'a>(products: &'a [Product], inv: &Inventory) -> Vec<&'a Product> {
    let mut v: Vec<&Product> = products.iter().collect();
    v.sort_by_key(|p| {
        (
            inv.family_rank(&p.generation, p.family()),
            natural_key(p.model()),
            natural_key(p.designator()),
        )
    });
    v
}

/// A product as a link to its `facts.yaml` from a document `up` folders below the catalog's root (`""` at the root).
pub(crate) fn link(p: &Product, up: &str) -> String {
    format!("[{}]({up}{})", md(p.model()), p.facts_file())
}

/// The counts of a set of products: by family, with their nodes and firmware.
pub(crate) fn counts_block(products: &[Product], inv: &Inventory, generation: Option<&str>) -> String {
    let set: Vec<&Product> = products
        .iter()
        .filter(|p| generation.is_none_or(|g| p.generation == g))
        .collect();
    let mut out = String::new();
    let packages: i64 = set.iter().filter_map(|p| p.summary().int("packages")).sum();
    let state = |what: &str| set.iter().filter(|p| p.summary().text("census") == what).count();
    let rows_n: usize = set.iter().map(|p| p.build_list().len()).sum();
    let mut distinct: Vec<&str> = set
        .iter()
        .flat_map(|p| p.build_list().iter().map(|b| b.text("build")))
        .collect();
    distinct.sort_unstable();
    distinct.dedup();
    // whose count the packages are: the record's rows are numbered, another library's are not
    let numbered = |want: bool| {
        set.iter().any(|p| {
            let rows = p.builds.get("library").map(Value::items).unwrap_or_default();
            rows.iter().any(|r| r.int("row").is_some() == want)
        })
    };
    let whose = match (numbered(true), numbered(false)) {
        (true, true) => "The record's manifest and the other libraries' listings count",
        (false, true) => "The libraries' listings count",
        _ => "The record's manifest counts",
    };
    // the census's other states, each where a product type is in it
    let others: Vec<String> = [
        ("locked", "with their packages on locked shelves"),
        ("no-build", "with packages and no build read"),
        ("none", "with no firmware in the library"),
        ("pending", "waiting for their generation's census"),
    ]
    .iter()
    .filter_map(|(k, words)| match state(k) {
        0 => None,
        n => Some(format!("{n} {words}")),
    })
    .collect();
    let _ = writeln!(
        out,
        "{} product types. The firmware census read {} distinct builds for {} of them ({rows_n} rows: a shared build is \
         listed under each type it serves){}. {whose} {packages} packages.\n",
        set.len(),
        distinct.len(),
        state("joined"),
        if others.is_empty() {
            String::new()
        } else {
            format!("; {}", others.join(", "))
        },
    );
    out.push_str(
        "| Family | Product types | Car phones and terminals | With an application processor | With an auxiliary DSP | \
         With builds | Build rows |\n|---|---:|---:|---:|---:|---:|---:|\n",
    );
    let has = |s: &Value, role: &str| -> bool {
        s.texts("nodes")
            .iter()
            .any(|n| inv.node(n).is_some_and(|x| x.text("role") == role))
    };
    let row = |name: &str, rows: &[&&Product]| -> String {
        let count = |pred: &dyn Fn(&Value) -> bool| rows.iter().filter(|p| pred(p.summary())).count();
        let builds: usize = rows.iter().map(|p| p.build_list().len()).sum();
        format!(
            "| {name} | {} | {} | {} | {} | {} | {builds} |\n",
            rows.len(),
            count(&|s| s.text("category") != "phone"),
            count(&|s| has(s, "application")),
            count(&|s| has(s, "auxiliary")),
            count(&|s| s.text("census") == "joined"),
        )
    };
    let mut families: Vec<(&str, &str)> = set.iter().map(|p| (p.generation.as_str(), p.family())).collect();
    families.sort_by_key(|(g, f)| inv.family_rank(g, f));
    families.dedup();
    for (g, family) in families {
        let rows: Vec<&&Product> = set
            .iter()
            .filter(|p| p.generation == g && p.family() == family)
            .collect();
        let name = if generation.is_some() {
            code(family)
        } else {
            format!("{} {}", code(g), code(family))
        };
        out.push_str(&row(&name, &rows));
    }
    let all: Vec<&&Product> = set.iter().collect();
    out.push_str(&row("**all**", &all));
    let mut depth: BTreeMap<&str, usize> = BTreeMap::new();
    for p in &set {
        *depth.entry(p.summary().text("documents")).or_default() += 1;
    }
    let parts: Vec<String> = schema::DOCUMENTS
        .iter()
        .filter_map(|d| depth.get(d).map(|n| format!("{d} {n}")))
        .collect();
    let _ = writeln!(out, "\nService documents behind the cells: {}.", parts.join(", "));
    // the pictures
    let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
    let (mut own, mut pictures, mut borrowed) = (0usize, 0usize, 0usize);
    for p in &set {
        let list = p.facts.get("photos").map(Value::items).unwrap_or_default();
        let mine: Vec<&Value> = list.iter().filter(|e| e.get("file").is_some()).collect();
        if !mine.is_empty() {
            own += 1;
            pictures += mine.len();
            for e in mine {
                *kinds
                    .entry(e.get("kind").and_then(Value::as_str).unwrap_or("kind unstated"))
                    .or_default() += 1;
            }
        } else if list.iter().any(|e| e.get("same_as").is_some()) {
            borrowed += 1;
        }
    }
    let by_kind: Vec<String> = kinds.iter().map(|(k, n)| format!("{} {n}", md(k))).collect();
    let none = set.len().saturating_sub(own + borrowed);
    if own + borrowed == 0 {
        let _ = writeln!(out, "\nPhotos: none.");
    } else {
        let mut parts = vec![format!(
            "{own} product types with pictures of their own, {pictures} pictures{}",
            if by_kind.is_empty() {
                String::new()
            } else {
                format!(" ({})", by_kind.join(", "))
            }
        )];
        if borrowed > 0 {
            parts.push(format!("{borrowed} showing a related product type's (`same_as`)"));
        }
        if none > 0 {
            parts.push(format!("{none} none"));
        }
        let _ = writeln!(out, "\nPhotos: {}.", parts.join("; "));
    }
    out
}

/// The coverage of the cells, section by section.
pub(crate) fn coverage_block(products: &[Product]) -> String {
    let mut out = String::from(
        "| Section | Cells | With a statement | of which partly unknown | Unknown |\n|---|---:|---:|---:|---:|\n",
    );
    let mut total = [0usize; 4];
    for section in schema::SECTIONS {
        let mut n = [0usize; 4];
        for p in products {
            for field in schema::cells(section) {
                let Some(cell) = p.facts.at(&[section, field.key]) else {
                    continue;
                };
                n[0] += 1;
                match cell_state(cell) {
                    Cell::Filled => n[1] += 1,
                    Cell::Partly => {
                        n[1] += 1;
                        n[2] += 1;
                    }
                    Cell::Unknown => n[3] += 1,
                }
            }
        }
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} |",
            schema::section_title(section),
            n[0],
            n[1],
            n[2],
            n[3]
        );
        for (t, x) in total.iter_mut().zip(n) {
            *t += x;
        }
    }
    let _ = writeln!(
        out,
        "| **all** | {} | {} | {} | {} |",
        total[0], total[1], total[2], total[3]
    );
    let statements_n: usize = products
        .iter()
        .map(|p| {
            schema::SECTIONS
                .iter()
                .flat_map(|s| schema::cells(s).map(move |f| (s, f.key)))
                .filter_map(|(s, k)| p.facts.at(&[s, k]))
                .map(|c| statements(c).len())
                .sum::<usize>()
        })
        .sum();
    let _ = writeln!(
        out,
        "\n{statements_n} statements in all. A cell is unknown when it holds nothing but `[U]` statements. The firmware \
         section's cells beyond the census's and the record's are there only for the product types whose builds the \
         census read."
    );
    out
}

/// The corrections to the record: what is not a product, rows that are one product, what the library lacks, the
/// family-level corrections and the per-product conflicts with the record.
pub(crate) fn corrections_block(products: &[Product], inv: &Inventory, corrections: &Value) -> String {
    let mut out = String::new();
    out.push_str("\n### Designators of the record that are not product types\n\n");
    out.push_str("| Designator | Record row | Packages | Finding | Evidence | Source |\n|---|---:|---:|---|---|---|\n");
    for x in corrections.get("not_products").map(Value::items).unwrap_or_default() {
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} | {} |",
            code(x.text("designator")),
            opt(x.get("record_row")),
            opt(x.get("packages")),
            md(x.text("finding")),
            code(x.text("evidence")),
            md(x.text("source"))
        );
    }
    out.push_str("\n### Rows of the record that are one product type\n\n");
    out.push_str("| Product | Key designator | Also written | Why | Evidence | Source |\n|---|---|---|---|---|---|\n");
    for p in ordered(products, inv) {
        let cell = p.facts.at(&["identity", "designator"]);
        for st in cell.map(statements).unwrap_or_default().iter().skip(1) {
            let _ = writeln!(
                out,
                "| {} | {} | {} | {} | {} | {} |",
                link(p, ""),
                code(p.designator()),
                code(st.text("value")),
                md(st.text("note")),
                code(st.text("evidence")),
                md(st.text("source"))
            );
        }
    }
    out.push_str("\n### In Nokia's documents, named by no image of the library\n\n");
    out.push_str("| Designator | Model | Radio | The documents | Source |\n|---|---|---|---|---|\n");
    for x in corrections.get("documents_only").map(Value::items).unwrap_or_default() {
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} |",
            code(x.text("designator")),
            md(x.text("model")),
            md(x.text("radio")),
            md(x.text("finding")),
            md(x.text("source"))
        );
    }
    out.push_str("\n### Other platforms on the shelves\n\n");
    out.push_str("| Designator | Model | Platform | The census | Source |\n|---|---|---|---|---|\n");
    for x in corrections.get("other_platforms").map(Value::items).unwrap_or_default() {
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} |",
            code(x.text("designator")),
            md(x.text("model")),
            md(x.text("platform")),
            md(x.text("finding")),
            md(x.text("source"))
        );
    }
    out.push_str("\n### Locked shelves\n\n");
    out.push_str("| Shelf | Packages | The catalog's product types of that model | Source |\n|---|---:|---|---|\n");
    for x in corrections.get("locked_shelves").map(Value::items).unwrap_or_default() {
        let types: Vec<String> = x.texts("product_types").iter().map(|t| code(t)).collect();
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} |",
            code(x.text("shelf")),
            opt(x.get("packages")),
            match (types.is_empty(), x.get("note").and_then(Value::as_str)) {
                (true, Some(note)) => format!("none — {}", md(note)),
                (true, None) => "none".to_owned(),
                (false, _) => types.join(", "),
            },
            md(x.text("source"))
        );
    }
    out.push_str(
        "\n### Family-level corrections\n\n| Family | The record | The documents | Source |\n|---|---|---|---|\n",
    );
    for x in corrections
        .get("family_corrections")
        .map(Value::items)
        .unwrap_or_default()
    {
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} |",
            code(x.text("family")),
            md(x.text("record")),
            md(x.text("finding")),
            md(x.text("source"))
        );
    }
    for (kind, title, header) in [
        (
            "record",
            "the record against the documents",
            "| Products | About | The record | The documents | Source |",
        ),
        (
            "firmware",
            "the images against the record and the documents",
            "| Products | About | The record or the documents | The images | Source |",
        ),
    ] {
        let n: usize = products.iter().map(|p| p.conflicts(kind).len()).sum();
        let _ = writeln!(
            out,
            "
### Product by product: {title} ({n})
"
        );
        let _ = writeln!(
            out,
            "{header}
|---|---|---|---|---|"
        );
        for (of, c) in grouped(products, inv, kind) {
            let names: Vec<String> = of
                .iter()
                .map(|p| format!("{} {}", link(p, ""), code(p.designator())))
                .collect();
            let _ = writeln!(
                out,
                "| {} | {} | {} | {} | {} |",
                names.join(", "),
                code(c.text("about")),
                opt(c.get("record")),
                md(c.text("finding")),
                md(c.text("source"))
            );
        }
    }
    let d: usize = products.iter().map(|p| p.conflicts("documents").len()).sum();
    let _ = writeln!(
        out,
        "\nBeside these, {d} conflicts of Nokia's documents with each other are kept in the products' files \
         (`open_questions.conflicts`), both readings each."
    );
    out
}

/// The conflicts of a kind in the index's order, one row for each that several product types share word for word
/// (the same cell, record, finding and source), with the product types it is theirs.
fn grouped<'a>(products: &'a [Product], inv: &Inventory, kind: &str) -> Vec<(Vec<&'a Product>, &'a Value)> {
    let mut out: Vec<(Vec<&Product>, &Value)> = Vec::new();
    for p in ordered(products, inv) {
        for c in p.conflicts(kind) {
            let same = |x: &Value| {
                ["about", "record", "finding", "source"]
                    .iter()
                    .all(|k| x.get(k) == c.get(k))
            };
            match out.iter_mut().find(|(_, x)| same(x)) {
                Some((of, _)) => of.push(p),
                None => out.push((vec![p], c)),
            }
        }
    }
    out
}

fn requirement(req: Req) -> &'static str {
    match req {
        Req::Must => "required",
        Req::Null => "required, may be `null`",
        Req::May => "optional",
        Req::Own => "required (unless `same_as`)",
    }
}

fn schema_table(
    heading: &str,
    intro: &str,
    fields: &[Field],
    out: &mut String,
    nested: &mut Vec<(String, &'static [Field])>,
) {
    let _ = writeln!(out, "\n{heading}\n");
    if !intro.is_empty() {
        let _ = writeln!(out, "{intro}\n");
    }
    out.push_str("| Key | Holds | | Meaning |\n|---|---|---|---|\n");
    for field in fields {
        let _ = writeln!(
            out,
            "| `{}` | {} | {} | {}{} |",
            field.key,
            schema::describe(field.ty),
            requirement(field.req),
            if field.title.is_empty() || field.doc.is_empty() {
                field.title.to_owned()
            } else {
                format!("**{}** — ", field.title)
            },
            field.doc
        );
        match field.ty {
            Ty::Map(inner) | Ty::Maps(inner) => nested.push((field.key.to_owned(), inner)),
            _ => {}
        }
    }
}

/// `SCHEMA.md`'s key tables, from the schema the loader holds the files to.
pub(crate) fn schema_block() -> String {
    let mut out = String::new();
    for (file, fields, intro) in [
        (
            "facts.yaml",
            schema::FACTS,
            "A product type's facts. Top-level keys, in the file's order:",
        ),
        (
            "builds.yaml",
            schema::BUILDS,
            "A product type's builds: digests and numbers only.",
        ),
        (
            "hardware.yaml",
            schema::HARDWARE,
            "At the catalog's root: the hardware inventory -- every chip, part and class the product types carry.",
        ),
        (
            "corrections.yaml",
            schema::CORRECTIONS,
            "At the catalog's root: the corrections to the record that no product folder holds.",
        ),
        (
            "sources.yaml",
            schema::SOURCES_FILE,
            "At the catalog's root: the sources every statement cites by id, the public ones and the catalog's own unpublished \
             measurements and records, each said as such, in the forms the Sources section above gives.",
        ),
    ] {
        let mut nested: Vec<(String, &'static [Field])> = Vec::new();
        schema_table(&format!("### `{file}`"), intro, fields, &mut out, &mut nested);
        let mut i = 0;
        while let Some((path, inner)) = nested.get(i).cloned() {
            let mut deeper = Vec::new();
            schema_table(&format!("#### `{file}`: `{path}`"), "", inner, &mut out, &mut deeper);
            for (k, x) in deeper {
                nested.push((format!("{path}.{k}"), x));
            }
            i += 1;
        }
        if file == "facts.yaml" {
            let mut none = Vec::new();
            schema_table(
                "#### A fact",
                "Every key of the sections `about`, `spec` and `identity` to `firmware` holds a fact, or a list of facts \
                 (a section's `same_as` aside):",
                schema::FACT,
                &mut out,
                &mut none,
            );
        }
    }
    out.push('\n');
    out
}

fn strs(items: &[&str]) -> Value {
    Value::Seq(items.iter().map(|s| Value::Str((*s).to_owned())).collect())
}

fn count(n: usize) -> Value {
    Value::Int(i64::try_from(n).unwrap_or(i64::MAX))
}

/// `index.yaml`: one entry per product type with the summary fields and what the cells give, in the index's order.
pub(crate) fn index_yaml(products: &[Product], inv: &Inventory) -> Value {
    let mut entries = Vec::new();
    for p in ordered(products, inv) {
        let mut m: Vec<(String, Value)> = vec![(
            "folder".to_owned(),
            Value::Str(format!("{}/{}", p.generation, p.folder)),
        )];
        for (k, v) in p.summary().entries() {
            m.push((k.clone(), v.clone()));
        }
        // the first day each date can mean: a key that sorts and compares as text (`2003-Q3` sorts after `2003-12`)
        for key in dates::CELLS {
            let first = p.summary().get(key).and_then(Value::as_str).and_then(dates::first_day);
            m.push((format!("{key}_from"), first.map_or(Value::Null, Value::Str)));
        }
        let items: Vec<&str> = p.hardware().iter().map(|h| h.text("item")).collect();
        m.push(("hardware".to_owned(), strs(&items)));
        m.push((
            "conflicts_with_the_record".to_owned(),
            count(p.conflicts("record").len()),
        ));
        m.push((
            "conflicts_with_the_firmware".to_owned(),
            count(p.conflicts("firmware").len()),
        ));
        m.push((
            "conflicts_in_the_documents".to_owned(),
            count(p.conflicts("documents").len()),
        ));
        m.push(("questions".to_owned(), count(p.open_questions().len())));
        let unknown = p.unknown_cells();
        let refs: Vec<&str> = unknown.iter().map(String::as_str).collect();
        m.push(("unknown_cells".to_owned(), strs(&refs)));
        entries.push(Value::Map(m));
    }
    Value::Map(vec![
        ("schema".to_owned(), Value::Int(schema::VERSION)),
        ("products".to_owned(), Value::Seq(entries)),
    ])
}

#[cfg(test)]
mod tests {
    use super::super::hardware::Inventory;
    use super::super::yaml::parse;
    use super::{Cell, Product, cell_state, counts_block, link, md, natural_key};

    fn product(designator: &str, folder: &str, identity: &str, builds: &str) -> Product {
        let facts = format!(
            "summary:\n  designator: \"{designator}\"\n  model: \"Abc 1\"\n  names:\n    - \"Abc 1\"\n  census: \
             \"joined\"\nidentity:\n{identity}"
        );
        Product {
            generation: "dct4".to_owned(),
            folder: folder.to_owned(),
            facts: parse(&facts).expect("facts"),
            builds: parse(builds).expect("builds"),
        }
    }

    /// The dates sort in `index.yaml` by the first day each can mean; a product type is linked by its `facts.yaml`
    /// (a product type has no page).
    #[test]
    fn the_dates_sort_in_the_index_and_a_link_is_to_the_facts() {
        let inv = Inventory {
            doc: parse("families: []\nnodes: []\nkinds: []\nitems: []\n").expect("inventory"),
        };
        let facts = |designator: &str, summary: &str| {
            parse(&format!(
                "summary:\n  designator: \"{designator}\"\n  model: \"Abc 1\"\n  names:\n    - \"Abc 1\"\n{summary}  \
                 census: \"joined\"\n"
            ))
            .expect("facts")
        };
        let all = [
            Product {
                generation: "dct4".to_owned(),
                folder: "abc-1-zz1".to_owned(),
                facts: facts("ZZ-1", "  announced: \"2003-03-11\"\n  released: \"2003-Q3\"\n"),
                builds: parse("builds: []\n").expect("builds"),
            },
            Product {
                generation: "dct4".to_owned(),
                folder: "abc-1-zz2".to_owned(),
                facts: facts("ZZ-2", "  announced: \"2003-03-11\"\n  released: null\n"),
                builds: parse("builds: []\n").expect("builds"),
            },
        ];
        // index.yaml: the values as written, and the first day each can mean, which sorts as text
        let index = super::index_yaml(&all, &inv);
        let rows = index
            .get("products")
            .map(super::super::yaml::Value::items)
            .unwrap_or_default();
        let row = |i: usize, key: &str| rows.get(i).and_then(|r| r.get(key)).cloned();
        assert_eq!(
            row(0, "released")
                .and_then(|v| v.as_str().map(str::to_owned))
                .as_deref(),
            Some("2003-Q3")
        );
        assert_eq!(
            row(0, "released_from")
                .and_then(|v| v.as_str().map(str::to_owned))
                .as_deref(),
            Some("2003-07-01")
        );
        assert_eq!(row(1, "released_from"), Some(super::super::yaml::Value::Null));
        // a link from the catalog's root, and from a page one folder below it, is to the product's facts.yaml
        assert_eq!(link(&all[0], ""), "[Abc 1](dct4/abc-1-zz1/facts.yaml)");
        assert_eq!(link(&all[1], "../"), "[Abc 1](../dct4/abc-1-zz2/facts.yaml)");
    }

    #[test]
    fn the_count_of_another_library_is_put_in_words() {
        let inv = Inventory {
            doc: parse("families: []\nnodes: []\nkinds: []\nitems: []\n").expect("inventory"),
        };
        let builds = "library:\n  - row: null\n    designator: \"ZZ-1\"\n    packages: 7\nbuilds: []\n";
        let mut p = product("ZZ-1", "abc-1-zz1", "  x: 1\n", builds);
        p.facts =
            parse("summary:\n  designator: \"ZZ-1\"\n  model: \"Abc 1\"\n  census: \"no-build\"\n").expect("facts");
        // a library row without a record row is another library's count
        let counts = counts_block(std::slice::from_ref(&p), &inv, None);
        assert!(counts.contains("The libraries' listings count"), "{counts}");
        // the record's rows alone
        p.builds =
            parse("library:\n  - row: 3\n    designator: \"ZZ-1\"\n    packages: 2\nbuilds: []\n").expect("builds");
        let counts = counts_block(std::slice::from_ref(&p), &inv, None);
        assert!(counts.contains("The record's manifest counts"), "{counts}");
        // both
        p.builds = parse(
            "library:\n  - row: 3\n    designator: \"ZZ-1\"\n    packages: 2\n  - row: null\n    designator: \"ZZ-1\"\n    \
             packages: 7\nbuilds: []\n",
        )
        .expect("builds");
        let counts = counts_block(std::slice::from_ref(&p), &inv, None);
        assert!(
            counts.contains("The record's manifest and the other libraries' listings count"),
            "{counts}"
        );
    }

    #[test]
    fn markdown_text_opens_nothing() {
        assert_eq!(md("a|b <c> *d* `e`"), "a\\|b &lt;c> \\*d\\* 'e'");
        assert_eq!(md("see [x](y) and [C:fw] (p. 1)"), "see [x]\\(y) and [C:fw] (p. 1)");
    }

    #[test]
    fn numbers_sort_as_numbers() {
        let mut v = vec!["a 10", "a 9", "b", "100", "20 slide", "20"];
        v.sort_by_key(|s| natural_key(s));
        assert_eq!(v, vec!["20", "20 slide", "100", "a 9", "a 10", "b"]);
    }

    #[test]
    fn a_cell_is_filled_partly_unknown_or_unknown() {
        let doc = parse(
            "a:\n  value: \"x\"\n  evidence: \"[C:fw]\"\nb:\n  value: null\n  evidence: \"[U]\"\nc:\n  - value: null\n    \
             evidence: \"[U]\"\n  - value: \"y\"\n    evidence: \"[D]\"\nd:\n  value: \"z [U]\"\n  evidence: \"[U] [C:fw]\"\n",
        )
        .expect("parses");
        let state = |k: &str| doc.get(k).map(cell_state);
        assert_eq!(state("a"), Some(Cell::Filled));
        assert_eq!(state("b"), Some(Cell::Unknown));
        assert_eq!(state("c"), Some(Cell::Partly));
        assert_eq!(state("d"), Some(Cell::Partly));
    }
}
