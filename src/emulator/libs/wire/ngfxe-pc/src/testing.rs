// SPDX-License-Identifier: MPL-2.0

//! A phone's OBEX services for this crate's tests and those of the crates that carry them: PC Suite's with its drives,
//! folders and files, and the Inbox.

use alloc::borrow::ToOwned as _;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;
use alloc::{format, vec};

use crate::obex::{self, Value};

/// The phone's side of an OBEX session.
#[derive(Debug)]
pub struct Phone {
    /// The folders there are, `C:/Nokia` each, the root empty.
    pub folders: BTreeSet<String>,
    /// The files, by their folder and name.
    pub files: BTreeMap<String, Vec<u8>>,
    /// The dates that came with files.
    pub dates: BTreeMap<String, String>,
    /// The Inbox's objects: Name, Type, bytes.
    pub inbox: Vec<(String, Option<String>, Vec<u8>)>,
    /// The files it was told to open.
    pub opened: Vec<String>,
    /// The largest packet it takes.
    pub max: u16,
    /// Every request's opcode.
    pub asked: Vec<u8>,
    at: String,
    directed: bool,
    peer_max: usize,
    /// The PUT under way: its headers and its body so far.
    put: Option<(obex::Headers, Vec<u8>)>,
    /// What is left of a GET.
    get: Vec<u8>,
}

const CONNECTION: u32 = 7;

fn text(h: &obex::Headers, hi: u8) -> Option<String> {
    match h.fields.get(&hi) {
        Some(Value::Text(s)) => Some(s.clone()),
        Some(Value::Bytes(b)) => Some(String::from_utf8_lossy(b).trim_end_matches('\0').to_owned()),
        _ => None,
    }
}

impl Phone {
    /// A phone with its two drives, a folder and a file on each.
    pub fn new(max: u16) -> Phone {
        Phone {
            folders: ["", "C:", "C:/Nokia", "E:", "E:/Images"].map(String::from).into(),
            files: [
                (String::from("C:/Nokia/note.txt"), b"hello".to_vec()),
                (String::from("E:/Images/a.jpg"), (0..=255).cycle().take(9000).collect()),
            ]
            .into(),
            dates: BTreeMap::new(),
            inbox: Vec::new(),
            opened: Vec::new(),
            max,
            asked: Vec::new(),
            at: String::new(),
            directed: false,
            peer_max: 255,
            put: None,
            get: Vec::new(),
        }
    }

    fn join(&self, name: &str) -> String {
        if self.at.is_empty() {
            name.to_owned()
        } else {
            format!("{}/{name}", self.at)
        }
    }

    /// The listing of the folder it is in, as a phone writes it.
    fn listing(&self) -> Vec<u8> {
        let child = |path: &str| -> Option<String> {
            let rest = if self.at.is_empty() {
                path
            } else {
                path.strip_prefix(&self.at)?.strip_prefix('/')?
            };
            (!rest.is_empty() && !rest.contains('/')).then(|| rest.to_owned())
        };
        let mut x = String::from("<?xml version=\"1.0\"?>\n<folder-listing version=\"1.0\">\n");
        for n in self.folders.iter().filter_map(|f| child(f)) {
            x += &format!("<folder name=\"{n}\" modified=\"20040921T120000Z\"/>\n");
        }
        for (f, b) in &self.files {
            let Some(n) = child(f) else { continue };
            let n = n.replace('&', "&amp;");
            let date = self
                .dates
                .get(f)
                .map(|d| format!(" modified=\"{d}\""))
                .unwrap_or_default();
            x += &format!("<file name=\"{n}\" size=\"{}\"{date} user-perm=\"RWD\"/>\n", b.len());
        }
        x += "</folder-listing>\n";
        x.into_bytes()
    }

    /// The next part of a GET.
    fn part(&mut self) -> Vec<u8> {
        let room = self.peer_max - 6;
        if self.get.len() > room {
            let part: Vec<u8> = self.get.drain(..room).collect();
            obex::packet(obex::CONTINUE, &obex::bytes(obex::HI_BODY, &part))
        } else {
            let part = core::mem::take(&mut self.get);
            obex::packet(obex::SUCCESS, &obex::bytes(obex::HI_END_OF_BODY, &part))
        }
    }

    /// The answer to one request.
    pub fn answer(&mut self, pkt: &[u8]) -> Vec<u8> {
        let op = pkt[0];
        self.asked.push(op);
        assert!(
            op == obex::CONNECT || pkt.len() <= usize::from(self.max),
            "a packet too large"
        );
        let code = |c: u8| obex::packet(c, &[]);
        let skip = match op {
            obex::CONNECT => 7,
            obex::SETPATH => 5,
            _ => 3,
        };
        let h = obex::headers(&pkt[skip..]);
        let first = self.put.is_none() && (op != obex::GET || self.get.is_empty());
        if self.directed && first && op != obex::CONNECT {
            assert_eq!(pkt[skip], obex::HI_CONNECTION_ID, "the connection goes first");
        }
        match op {
            obex::CONNECT => {
                // a session cut off leaves nothing behind
                (self.put, self.get) = (None, Vec::new());
                self.peer_max = usize::from(u16::from_be_bytes([pkt[5], pkt[6]]));
                self.directed = h.fields.contains_key(&obex::HI_TARGET);
                self.at.clear();
                let [m, l] = self.max.to_be_bytes();
                let mut b = vec![0x10, 0, m, l];
                if self.directed {
                    b.extend(obex::connection_id(CONNECTION));
                }
                obex::packet(obex::SUCCESS, &b)
            }
            obex::DISCONNECT => code(obex::SUCCESS),
            obex::ABORT => {
                self.get.clear();
                code(obex::SUCCESS)
            }
            obex::SETPATH => {
                let name = text(&h, obex::HI_NAME).unwrap_or_default();
                if name.is_empty() {
                    self.at.clear();
                    return code(obex::SUCCESS);
                }
                let to = self.join(&name);
                if self.folders.contains(&to) {
                    self.at = to;
                    code(obex::SUCCESS)
                } else if pkt[3] & obex::SETPATH_NO_CREATE == 0 && !self.at.is_empty() {
                    self.folders.insert(to.clone());
                    self.at = to;
                    code(obex::CREATED)
                } else {
                    code(0xC4)
                }
            }
            obex::GET => {
                if !self.get.is_empty() {
                    return self.part();
                }
                self.get = match (text(&h, obex::HI_TYPE), text(&h, obex::HI_NAME)) {
                    (Some(t), None) if t == "x-obex/folder-listing" => self.listing(),
                    (Some(t), None) if t == "x-obex/capability" => b"<Capability/>".to_vec(),
                    (None, Some(n)) => match self.files.get(&self.join(&n)) {
                        Some(b) => b.clone(),
                        None => return code(0xC4),
                    },
                    _ => return code(obex::BAD_REQUEST),
                };
                self.part()
            }
            obex::PUT | obex::PUT_FINAL => {
                let last = op == obex::PUT_FINAL;
                let body = h.body.clone();
                if self.put.is_none() && last && body.is_none() {
                    // no body at all: deleted
                    let name = self.join(&text(&h, obex::HI_NAME).unwrap_or_default());
                    let was = self.files.remove(&name).is_some() || self.folders.remove(&name);
                    return code(if was { obex::SUCCESS } else { 0xC4 });
                }
                let (_, so_far) = self.put.get_or_insert_with(|| (h, Vec::new()));
                so_far.extend(body.unwrap_or_default());
                if !last {
                    return code(obex::CONTINUE);
                }
                let (h, data) = self.put.take().unwrap();
                assert_eq!(h.fields.get(&obex::HI_LENGTH), Some(&Value::Int(data.len() as u32)));
                let kind = text(&h, obex::HI_TYPE);
                if kind.as_deref() == Some("application/vnd.nokia.pcd") {
                    let d = text(&h, obex::HI_DESCRIPTION).unwrap_or_default();
                    let path = self.join(d.strip_prefix(":42").unwrap_or("?"));
                    if !self.files.contains_key(&path) {
                        return code(0xC4);
                    }
                    self.opened.push(path);
                    return code(obex::SUCCESS);
                }
                let name = text(&h, obex::HI_NAME).unwrap_or_default();
                if self.directed {
                    let path = self.join(&name);
                    self.dates.remove(&path);
                    self.dates.extend(text(&h, obex::HI_TIME).map(|t| (path.clone(), t)));
                    self.files.insert(path, data);
                } else {
                    self.inbox.push((name, kind, data));
                }
                code(obex::SUCCESS)
            }
            _ => code(obex::NOT_IMPLEMENTED),
        }
    }
}
