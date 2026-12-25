// SPDX-License-Identifier: MPL-2.0

//! A manifest read off its JSON value by hand ([`Manifest::from_value`]). serde's derive stays the format's definition,
//! and a test holds this reader to it. An error names the field and its place, never the parser's line, column or Rust
//! type, so the web's twin (`@ngfxe/core`'s `images/rules.ts`, held to the Rust by the test target `cases`) refuses a
//! manifest in the same words.
//!
//! It takes what the derive takes: every field present and of its type, except an `Option` (left out or null) and a
//! field the derive defaults (`firmware_date`, `board_title`: empty when left out). Unknown fields are ignored. Fields
//! are read in declaration order, and the first that fails is reported with its place: `fields` (the manifest's own),
//! `producer`, `images[i]`, `images[i].file`.

use serde_json::{Map, Value};

use super::{Blob, Image, Manifest, ManifestError, Producer, Remote};

/// An object and its place, for an error.
struct Fields<'a> {
    at: String,
    o: &'a Map<String, Value>,
}

fn invalid(at: &str, why: String) -> ManifestError {
    ManifestError::Invalid { at: at.to_owned(), why }
}

fn object(v: &Value, at: String) -> Result<Fields<'_>, ManifestError> {
    match v.as_object() {
        Some(o) => Ok(Fields { at, o }),
        None => Err(invalid(&at, "not an object".to_owned())),
    }
}

impl<'a> Fields<'a> {
    fn get(&self, name: &str) -> Result<&'a Value, ManifestError> {
        self.o
            .get(name)
            .ok_or_else(|| invalid(&self.at, format!("missing field `{name}`")))
    }

    fn opt(&self, name: &str) -> Option<&'a Value> {
        self.o.get(name).filter(|v| !v.is_null())
    }

    fn wrong(&self, name: &str, what: &str) -> ManifestError {
        invalid(&self.at, format!("the field `{name}` is not {what}"))
    }

    /// The place of a field that is an object.
    fn inner(&self, name: &str) -> String {
        if self.at == "fields" {
            name.to_owned()
        } else {
            format!("{}.{name}", self.at)
        }
    }

    fn string(&self, name: &str) -> Result<String, ManifestError> {
        self.get(name)?
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| self.wrong(name, "a string"))
    }

    /// A string the derive defaults to empty.
    fn string_or_empty(&self, name: &str) -> Result<String, ManifestError> {
        match self.opt(name) {
            None => Ok(String::new()),
            Some(v) => v
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| self.wrong(name, "a string")),
        }
    }

    fn opt_string(&self, name: &str) -> Result<Option<String>, ManifestError> {
        self.opt(name)
            .map(|v| {
                v.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| self.wrong(name, "a string"))
            })
            .transpose()
    }

    fn uint<T: TryFrom<u64>>(&self, name: &str) -> Result<T, ManifestError> {
        self.get(name)?
            .as_u64()
            .and_then(|n| T::try_from(n).ok())
            .ok_or_else(|| self.wrong(name, "a whole number in range"))
    }

    fn blob(&self, name: &str) -> Result<Blob, ManifestError> {
        let f = object(self.get(name)?, self.inner(name))?;
        Ok(Blob {
            size: f.uint("size")?,
            sha256: f.string("sha256")?,
        })
    }

    fn remote(&self, name: &str) -> Result<Remote, ManifestError> {
        let f = object(self.get(name)?, self.inner(name))?;
        Ok(Remote {
            url: f.string("url")?,
            encoding: f.opt_string("encoding")?,
            size: f.uint("size")?,
            sha256: f.string("sha256")?,
            mirrors: Vec::new(),
        })
    }

    fn opt_remote(&self, name: &str) -> Result<Option<Remote>, ManifestError> {
        self.opt(name).map(|_| self.remote(name)).transpose()
    }
}

fn image(i: usize, v: &Value) -> Result<Image, ManifestError> {
    let f = object(v, format!("images[{i}]"))?;
    Ok(Image {
        id: f.string("id")?,
        build: f.string("build")?,
        product: f.string("product")?,
        model: f.string("model")?,
        firmware: f.string("firmware")?,
        firmware_date: f.string_or_empty("firmware_date")?,
        board: f.string("board")?,
        board_title: f.string_or_empty("board_title")?,
        hwid: f.opt_string("hwid")?,
        factory: f.uint("factory")?,
        machine_behaviour: f.uint("machine_behaviour")?,
        made: f.string("made")?,
        image: f.blob("image")?,
        file: f.remote("file")?,
        stamp: f.opt_remote("stamp")?,
        // an addition to /1, never a refusal: bad notes are dropped (the web's twin ignores the field, so the two
        // accept the same manifests)
        notes: f
            .opt("notes")
            .and_then(Value::as_str)
            .filter(|n| super::is_notes(n))
            .unwrap_or_default()
            .to_owned(),
        // a manifest's images are of one medium each
        media: Vec::new(),
        procedure: String::new(),
        profile: None,
    })
}

impl Manifest {
    /// A manifest from its JSON value, its fields read as the derive reads them; not checked ([`Manifest::read`]
    /// checks).
    ///
    /// # Errors
    /// [`ManifestError::Invalid`]: a field missing or of another type.
    pub fn from_value(v: &Value) -> Result<Manifest, ManifestError> {
        let f = object(v, "fields".to_owned())?;
        let schema = f.string("schema")?;
        let made = f.string("made")?;
        let p = object(f.get("producer")?, f.inner("producer"))?;
        let producer = Producer {
            name: p.string("name")?,
            version: p.string("version")?,
        };
        let images = f
            .get("images")?
            .as_array()
            .ok_or_else(|| f.wrong("images", "a list"))?
            .iter()
            .enumerate()
            .map(|(i, v)| image(i, v))
            .collect::<Result<Vec<Image>, ManifestError>>()?;
        Ok(Manifest {
            schema,
            made,
            producer,
            images,
        })
    }
}
