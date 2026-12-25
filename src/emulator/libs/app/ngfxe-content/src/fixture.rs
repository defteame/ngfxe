// SPDX-License-Identifier: MPL-2.0

//! Synthetic content for the tests (behind the feature `fixture`, never in a product's build), made only here, so no
//! third-party content is in git: a minimal valid MIDlet (its two class files assembled byte by byte, its JAR and JAD
//! built), a Symbian app's empty installation file, a MIDI file, a picture of each format, a vCard and a vCalendar. The
//! MIDlet installs and runs on the measured builds (a canvas filled with one colour); no method has a branch, so the
//! CLDC 1.0 verifier needs no stack map.
//!
//! A network MIDlet (for the relay's tests): [`net_jar`], one class (`NgNet`, a MIDlet that is its own `Runnable`)
//! whose `startApp` shows a form and starts a thread (a phone's Java does not let `startApp` wait on the network), and
//! whose `run` opens a `socket://` connection, writes a line, reads the first octet back, closes, and shows that
//! octet's number as the form's title (an echo's `110`, the line's `n`). Still no branch.
//!
//! The one home of the content tests' content: the app model's, the app driver's and the integration tests' (plans,
//! installs, the web and desktop apps' drops).

use alloc::borrow::ToOwned;
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use alloc::{format, vec};

use ngfxe_zip::{DosTime, Writer};

/// Every member's stamp in [`build_stored`]'s JARs: 12:00:00 on 2025-09-26, the bytes `00 60 3A 5B`.
const JAR_STAMP: DosTime = DosTime {
    time: 0x6000,
    date: 0x5B3A,
};

/// A ZIP archive of `files` (name, bytes), stored, its names not flagged UTF-8, every member stamped `JAR_STAMP` —
/// what the content tests and the trials build JARs with (`ngfxe-zip`'s writer).
///
/// # Panics
/// A file or an archive past 4 GiB, a name past 65,535 bytes or more than 65,535 files: never a test's JAR.
#[must_use]
pub fn build_stored(files: &[(&str, &[u8])]) -> Vec<u8> {
    // stored, the names not flagged UTF-8
    let mut w = Writer::new(false);
    for (name, data) in files {
        w.add(name, data, JAR_STAMP)
            .expect("a test's JAR is far below the format's limits");
    }
    w.finish().expect("a test's JAR is far below the format's limits")
}

/// [`build_stored`]'s archive with each file deflated where that makes it smaller, as the usual tools pack a JAR.
///
/// # Panics
/// As [`build_stored`].
#[must_use]
pub fn build_deflated(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = Writer::new(false);
    for (name, data) in files {
        w.add_smallest(name, data, JAR_STAMP)
            .expect("a test's JAR is far below the format's limits");
    }
    w.finish().expect("a test's JAR is far below the format's limits")
}

/// A class file's constant pool, built as it is used.
#[derive(Default)]
struct Pool {
    entries: Vec<Vec<u8>>,
    keys: Vec<(String, u16)>,
}

impl Pool {
    fn add(&mut self, key: String, bytes: Vec<u8>) -> u16 {
        if let Some((_, i)) = self.keys.iter().find(|(k, _)| *k == key) {
            return *i;
        }
        self.entries.push(bytes);
        let i = self.entries.len() as u16;
        self.keys.push((key, i));
        i
    }

    /// `CONSTANT_Utf8`.
    fn utf8(&mut self, s: &str) -> u16 {
        let mut b = vec![1];
        b.extend_from_slice(&(s.len() as u16).to_be_bytes());
        b.extend_from_slice(s.as_bytes());
        self.add(format!("u:{s}"), b)
    }

    /// `CONSTANT_Class`.
    fn class(&mut self, name: &str) -> u16 {
        let n = self.utf8(name);
        self.add(format!("c:{name}"), [&[7u8][..], &n.to_be_bytes()].concat())
    }

    fn name_and_type(&mut self, name: &str, desc: &str) -> u16 {
        let (n, d) = (self.utf8(name), self.utf8(desc));
        self.add(
            format!("nt:{name}:{desc}"),
            [&[12u8][..], &n.to_be_bytes(), &d.to_be_bytes()].concat(),
        )
    }

    /// `CONSTANT_Methodref`.
    fn method(&mut self, class: &str, name: &str, desc: &str) -> u16 {
        let (c, nt) = (self.class(class), self.name_and_type(name, desc));
        self.add(
            format!("m:{class}.{name}{desc}"),
            [&[10u8][..], &c.to_be_bytes(), &nt.to_be_bytes()].concat(),
        )
    }

    /// `CONSTANT_Integer`.
    fn int(&mut self, v: i32) -> u16 {
        self.add(format!("i:{v}"), [&[3u8][..], &v.to_be_bytes()].concat())
    }

    /// `CONSTANT_String`.
    fn string(&mut self, s: &str) -> u16 {
        let n = self.utf8(s);
        self.add(format!("s:{s}"), [&[8u8][..], &n.to_be_bytes()].concat())
    }

    /// `CONSTANT_InterfaceMethodref`.
    fn interface_method(&mut self, class: &str, name: &str, desc: &str) -> u16 {
        let (c, nt) = (self.class(class), self.name_and_type(name, desc));
        self.add(
            format!("im:{class}.{name}{desc}"),
            [&[11u8][..], &c.to_be_bytes(), &nt.to_be_bytes()].concat(),
        )
    }
}

/// A method's code, built against the class's constant pool.
type Code = Box<dyn Fn(&mut Pool) -> Vec<u8>>;

/// A method: public, its name, its descriptor, its stack and locals, its code (built against the pool).
struct Method {
    /// Its name.
    name: &'static str,
    /// Its descriptor.
    desc: &'static str,
    /// Its maximum operand stack.
    stack: u16,
    /// Its local variables.
    locals: u16,
    /// Its code.
    code: Code,
}

/// A class file of version 45.3 (JDK 1.1: what CLDC 1.0 loads): public, `this` extending `sup`, the methods.
fn class_file(this: &str, sup: &str, methods: &[Method]) -> Vec<u8> {
    class_file_with(this, sup, &[], methods)
}

/// [`class_file`] implementing `interfaces` (`java/lang/Runnable`, say).
fn class_file_with(this: &str, sup: &str, interfaces: &[&str], methods: &[Method]) -> Vec<u8> {
    let mut pool = Pool::default();
    let this_i = pool.class(this);
    let sup_i = pool.class(sup);
    let code_i = pool.utf8("Code");
    let ifaces: Vec<u16> = interfaces.iter().map(|i| pool.class(i)).collect();
    let mut body = Vec::new();
    for m in methods {
        let code = (m.code)(&mut pool);
        let mut attr = Vec::new();
        attr.extend_from_slice(&m.stack.to_be_bytes());
        attr.extend_from_slice(&m.locals.to_be_bytes());
        attr.extend_from_slice(&(code.len() as u32).to_be_bytes());
        attr.extend_from_slice(&code);
        attr.extend_from_slice(&[0, 0, 0, 0]); // no exception table, no attributes
        let (n, d) = (pool.utf8(m.name), pool.utf8(m.desc));
        body.extend_from_slice(&0x0001u16.to_be_bytes());
        body.extend_from_slice(&n.to_be_bytes());
        body.extend_from_slice(&d.to_be_bytes());
        body.extend_from_slice(&1u16.to_be_bytes());
        body.extend_from_slice(&code_i.to_be_bytes());
        body.extend_from_slice(&(attr.len() as u32).to_be_bytes());
        body.extend_from_slice(&attr);
    }
    let mut out = vec![0xCA, 0xFE, 0xBA, 0xBE, 0, 3, 0, 45];
    out.extend_from_slice(&((pool.entries.len() + 1) as u16).to_be_bytes());
    for e in &pool.entries {
        out.extend_from_slice(e);
    }
    out.extend_from_slice(&0x0021u16.to_be_bytes()); // ACC_PUBLIC | ACC_SUPER
    out.extend_from_slice(&this_i.to_be_bytes());
    out.extend_from_slice(&sup_i.to_be_bytes());
    out.extend_from_slice(&(ifaces.len() as u16).to_be_bytes());
    for i in &ifaces {
        out.extend_from_slice(&i.to_be_bytes());
    }
    out.extend_from_slice(&[0, 0]); // no fields
    out.extend_from_slice(&(methods.len() as u16).to_be_bytes());
    out.extend_from_slice(&body);
    out.extend_from_slice(&[0, 0]); // no attributes
    out
}

const MIDLET: &str = "javax/microedition/midlet/MIDlet";
const DISPLAY: &str = "javax/microedition/lcdui/Display";
const CANVAS: &str = "javax/microedition/lcdui/Canvas";
const GRAPHICS: &str = "javax/microedition/lcdui/Graphics";
const RMS: &str = "javax/microedition/rms/RecordStore";

/// The record store a [`saving_jar`]'s MIDlet writes.
pub const SAVED: &str = "ngfxe";
/// How long each record it adds is.
pub const SAVED_LEN: u8 = 120;

fn op_with(op: u8, i: u16) -> Vec<u8> {
    let b = i.to_be_bytes();
    vec![op, b[0], b[1]]
}

/// The MIDlet's two classes: `NgMid` (sets an `NgCan` current at start) and `NgCan` (fills itself with `rgb`).
pub fn midlet_classes(rgb: i32) -> Vec<(&'static str, Vec<u8>)> {
    midlet_classes_with(rgb, false)
}

/// What [`SAVED`] adds at each start: a record of [`SAVED_LEN`] zero bytes to the suite's record store `ngfxe`.
fn save(p: &mut Pool) -> Vec<u8> {
    [
        ldc(p, SAVED),
        vec![0x04],
        op_with(
            0xB8,
            p.method(
                RMS,
                "openRecordStore",
                "(Ljava/lang/String;Z)Ljavax/microedition/rms/RecordStore;",
            ),
        ),
        vec![0x4C, 0x2B, 0x10, SAVED_LEN, 0xBC, 8, 0x03, 0x10, SAVED_LEN],
        op_with(0xB6, p.method(RMS, "addRecord", "([BII)I")),
        vec![0x57, 0x2B],
        op_with(0xB6, p.method(RMS, "closeRecordStore", "()V")),
    ]
    .concat()
}

/// [`midlet_classes`], which `saves` a record each time it starts ([`saving_jar`]).
fn midlet_classes_with(rgb: i32, saves: bool) -> Vec<(&'static str, Vec<u8>)> {
    let mid = class_file(
        "NgMid",
        MIDLET,
        &[
            Method {
                name: "<init>",
                desc: "()V",
                stack: 1,
                locals: 1,
                code: Box::new(|p| [vec![0x2A], op_with(0xB7, p.method(MIDLET, "<init>", "()V")), vec![0xB1]].concat()),
            },
            Method {
                name: "startApp",
                desc: "()V",
                stack: if saves { 4 } else { 3 },
                locals: if saves { 2 } else { 1 },
                code: Box::new(move |p| {
                    [
                        if saves { save(p) } else { Vec::new() },
                        vec![0x2A],
                        op_with(
                            0xB8,
                            p.method(
                                DISPLAY,
                                "getDisplay",
                                "(Ljavax/microedition/midlet/MIDlet;)Ljavax/microedition/lcdui/Display;",
                            ),
                        ),
                        op_with(0xBB, p.class("NgCan")),
                        vec![0x59],
                        op_with(0xB7, p.method("NgCan", "<init>", "()V")),
                        op_with(
                            0xB6,
                            p.method(DISPLAY, "setCurrent", "(Ljavax/microedition/lcdui/Displayable;)V"),
                        ),
                        vec![0xB1],
                    ]
                    .concat()
                }),
            },
            Method {
                name: "pauseApp",
                desc: "()V",
                stack: 0,
                locals: 1,
                code: Box::new(|_| vec![0xB1]),
            },
            Method {
                name: "destroyApp",
                desc: "(Z)V",
                stack: 0,
                locals: 2,
                code: Box::new(|_| vec![0xB1]),
            },
        ],
    );
    let can = class_file(
        "NgCan",
        CANVAS,
        &[
            Method {
                name: "<init>",
                desc: "()V",
                stack: 1,
                locals: 1,
                code: Box::new(|p| [vec![0x2A], op_with(0xB7, p.method(CANVAS, "<init>", "()V")), vec![0xB1]].concat()),
            },
            Method {
                name: "paint",
                desc: "(Ljavax/microedition/lcdui/Graphics;)V",
                stack: 5,
                locals: 2,
                code: Box::new(move |p| {
                    let c = p.int(rgb);
                    assert!(c < 256, "ldc takes a one-byte index");
                    [
                        vec![0x2B, 0x12, c as u8],
                        op_with(0xB6, p.method(GRAPHICS, "setColor", "(I)V")),
                        vec![0x2B, 0x03, 0x03, 0x2A],
                        op_with(0xB6, p.method("NgCan", "getWidth", "()I")),
                        vec![0x2A],
                        op_with(0xB6, p.method("NgCan", "getHeight", "()I")),
                        op_with(0xB6, p.method(GRAPHICS, "fillRect", "(IIII)V")),
                        vec![0xB1],
                    ]
                    .concat()
                }),
            },
        ],
    );
    vec![("NgMid.class", mid), ("NgCan.class", can)]
}

const FORM: &str = "javax/microedition/lcdui/Form";
const CONNECTOR: &str = "javax/microedition/io/Connector";
const STREAM: &str = "javax/microedition/io/StreamConnection";
const THREAD: &str = "java/lang/Thread";

/// `ldc` of a string (`ldc_w` past the pool's first 255).
fn ldc(p: &mut Pool, s: &str) -> Vec<u8> {
    let i = p.string(s);
    match u8::try_from(i) {
        Ok(b) => vec![0x12, b],
        Err(_) => op_with(0x13, i),
    }
}

/// `invokeinterface` of `class.name desc` taking `args` words besides the object.
fn invoke_interface(p: &mut Pool, class: &str, name: &str, desc: &str, args: u8) -> Vec<u8> {
    [op_with(0xB9, p.interface_method(class, name, desc)), vec![args + 1, 0]].concat()
}

/// A form titled with local 3's string made current: `Display.getDisplay(this).setCurrent(new Form(title))`.
fn show_local_3(p: &mut Pool) -> Vec<u8> {
    [
        vec![0x2A],
        op_with(
            0xB8,
            p.method(
                DISPLAY,
                "getDisplay",
                "(Ljavax/microedition/midlet/MIDlet;)Ljavax/microedition/lcdui/Display;",
            ),
        ),
        op_with(0xBB, p.class(FORM)),
        vec![0x59, 0x2D],
        op_with(0xB7, p.method(FORM, "<init>", "(Ljava/lang/String;)V")),
        op_with(
            0xB6,
            p.method(DISPLAY, "setCurrent", "(Ljavax/microedition/lcdui/Displayable;)V"),
        ),
    ]
    .concat()
}

/// The network's MIDlet class (`NgNet`): `startApp` shows a form titled `ngfxe` and starts a thread on
/// itself; `run` opens `url` (a `StreamConnection`), writes `line`, reads one octet, closes the streams and the
/// connection, and shows the octet's number (`-1` at the far end's close) as the form's title.
fn net_midlet_class(url: &str, line: &str) -> Vec<u8> {
    let (url, line) = (url.to_owned(), line.to_owned());
    class_file_with(
        "NgNet",
        MIDLET,
        &["java/lang/Runnable"],
        &[
            Method {
                name: "<init>",
                desc: "()V",
                stack: 1,
                locals: 1,
                code: Box::new(|p| [vec![0x2A], op_with(0xB7, p.method(MIDLET, "<init>", "()V")), vec![0xB1]].concat()),
            },
            Method {
                name: "startApp",
                desc: "()V",
                stack: 4,
                locals: 4,
                code: Box::new(|p| {
                    [
                        ldc(p, "ngfxe"),
                        vec![0x4E], // astore_3
                        show_local_3(p),
                        op_with(0xBB, p.class(THREAD)),
                        vec![0x59, 0x2A],
                        op_with(0xB7, p.method(THREAD, "<init>", "(Ljava/lang/Runnable;)V")),
                        op_with(0xB6, p.method(THREAD, "start", "()V")),
                        vec![0xB1],
                    ]
                    .concat()
                }),
            },
            Method {
                name: "run",
                desc: "()V",
                stack: 4,
                locals: 5,
                code: Box::new(move |p| {
                    [
                        // the connection (local 1), its output (local 2)
                        ldc(p, &url),
                        op_with(
                            0xB8,
                            p.method(
                                CONNECTOR,
                                "open",
                                "(Ljava/lang/String;)Ljavax/microedition/io/Connection;",
                            ),
                        ),
                        op_with(0xC0, p.class(STREAM)),
                        vec![0x4C, 0x2B],
                        invoke_interface(p, STREAM, "openOutputStream", "()Ljava/io/OutputStream;", 0),
                        vec![0x4D, 0x2C],
                        // the line out
                        ldc(p, &line),
                        op_with(0xB6, p.method("java/lang/String", "getBytes", "()[B")),
                        op_with(0xB6, p.method("java/io/OutputStream", "write", "([B)V")),
                        vec![0x2C],
                        op_with(0xB6, p.method("java/io/OutputStream", "flush", "()V")),
                        // its input (local 4), one octet back as the title (local 3)
                        vec![0x2B],
                        invoke_interface(p, STREAM, "openInputStream", "()Ljava/io/InputStream;", 0),
                        vec![0x3A, 4, 0x19, 4],
                        op_with(0xB6, p.method("java/io/InputStream", "read", "()I")),
                        op_with(0xB8, p.method("java/lang/Integer", "toString", "(I)Ljava/lang/String;")),
                        vec![0x4E],
                        // closed: the input, the output, the connection
                        vec![0x19, 4],
                        op_with(0xB6, p.method("java/io/InputStream", "close", "()V")),
                        vec![0x2C],
                        op_with(0xB6, p.method("java/io/OutputStream", "close", "()V")),
                        vec![0x2B],
                        invoke_interface(p, "javax/microedition/io/Connection", "close", "()V", 0),
                        show_local_3(p),
                        vec![0xB1],
                    ]
                    .concat()
                }),
            },
            Method {
                name: "pauseApp",
                desc: "()V",
                stack: 0,
                locals: 1,
                code: Box::new(|_| vec![0xB1]),
            },
            Method {
                name: "destroyApp",
                desc: "(Z)V",
                stack: 0,
                locals: 2,
                code: Box::new(|_| vec![0xB1]),
            },
        ],
    )
}

/// The web's MIDlet class (`NgNet`, as [`net_midlet_class`]'s, so [`net_jad`] names it): `startApp` shows a form titled
/// `ngfxe` and starts a thread on itself; `run` opens `url` (an `HttpConnection`: a GET), shows its response code as the
/// form's title and closes the connection (the 3220's Java reaching `http://`).
fn http_midlet_class(url: &str) -> Vec<u8> {
    const HTTP: &str = "javax/microedition/io/HttpConnection";
    let url = url.to_owned();
    class_file_with(
        "NgNet",
        MIDLET,
        &["java/lang/Runnable"],
        &[
            Method {
                name: "<init>",
                desc: "()V",
                stack: 1,
                locals: 1,
                code: Box::new(|p| [vec![0x2A], op_with(0xB7, p.method(MIDLET, "<init>", "()V")), vec![0xB1]].concat()),
            },
            Method {
                name: "startApp",
                desc: "()V",
                stack: 4,
                locals: 4,
                code: Box::new(|p| {
                    [
                        ldc(p, "ngfxe"),
                        vec![0x4E], // astore_3
                        show_local_3(p),
                        op_with(0xBB, p.class(THREAD)),
                        vec![0x59, 0x2A],
                        op_with(0xB7, p.method(THREAD, "<init>", "(Ljava/lang/Runnable;)V")),
                        op_with(0xB6, p.method(THREAD, "start", "()V")),
                        vec![0xB1],
                    ]
                    .concat()
                }),
            },
            Method {
                name: "run",
                desc: "()V",
                stack: 4,
                locals: 4,
                code: Box::new(move |p| {
                    [
                        // the connection (local 1)
                        ldc(p, &url),
                        op_with(
                            0xB8,
                            p.method(
                                CONNECTOR,
                                "open",
                                "(Ljava/lang/String;)Ljavax/microedition/io/Connection;",
                            ),
                        ),
                        op_with(0xC0, p.class(HTTP)),
                        vec![0x4C, 0x2B],
                        // its response code as the title (local 3)
                        invoke_interface(p, HTTP, "getResponseCode", "()I", 0),
                        op_with(0xB8, p.method("java/lang/Integer", "toString", "(I)Ljava/lang/String;")),
                        vec![0x4E, 0x2B],
                        invoke_interface(p, "javax/microedition/io/Connection", "close", "()V", 0),
                        show_local_3(p),
                        vec![0xB1],
                    ]
                    .concat()
                }),
            },
            Method {
                name: "pauseApp",
                desc: "()V",
                stack: 0,
                locals: 1,
                code: Box::new(|_| vec![0xB1]),
            },
            Method {
                name: "destroyApp",
                desc: "(Z)V",
                stack: 0,
                locals: 2,
                code: Box::new(|_| vec![0xB1]),
            },
        ],
    )
}

/// The web's MIDlet suite's JAR, stored, as [`net_jar`]'s (a JAD: [`net_jad`]) but with the web's class: `startApp`
/// shows a form titled `ngfxe` and starts a thread on itself; `run` opens `url` (an `HttpConnection`: a GET) and shows
/// its response code as the form's title.
pub fn http_jar(name: &str, url: &str) -> Vec<u8> {
    let m = format!(
        "Manifest-Version: 1.0\r\nMIDlet-Name: {name}\r\nMIDlet-Vendor: ngfxe\r\nMIDlet-Version: 1.0\r\n\
         MIDlet-1: {name}, , NgNet\r\nMicroEdition-Profile: MIDP-1.0\r\nMicroEdition-Configuration: CLDC-1.0\r\n\
         Nokia-MIDlet-Category: Game\r\n"
    );
    let class = http_midlet_class(url);
    build_stored(&[("META-INF/MANIFEST.MF", m.as_bytes()), ("NgNet.class", &class)])
}

/// The network's MIDlet suite's JAR, stored (MIDP 1.0, CLDC 1.0: its one class `NgNet`); its category a
/// game's (`Nokia-MIDlet-Category`), so that a phone lists it under *Games*, where the measurement's runs opened it.
pub fn net_jar(name: &str, url: &str, line: &str) -> Vec<u8> {
    let m = format!(
        "Manifest-Version: 1.0\r\nMIDlet-Name: {name}\r\nMIDlet-Vendor: ngfxe\r\nMIDlet-Version: 1.0\r\n\
         MIDlet-1: {name}, , NgNet\r\nMicroEdition-Profile: MIDP-1.0\r\nMicroEdition-Configuration: CLDC-1.0\r\n\
         Nokia-MIDlet-Category: Game\r\n"
    );
    let class = net_midlet_class(url, line);
    build_stored(&[("META-INF/MANIFEST.MF", m.as_bytes()), ("NgNet.class", &class)])
}

/// A JAD for [`net_jar`]'s `jar`.
pub fn net_jad(name: &str, jar: &[u8], url: &str) -> Vec<u8> {
    format!(
        "MIDlet-Name: {name}\r\nMIDlet-Vendor: ngfxe\r\nMIDlet-Version: 1.0\r\nMIDlet-1: {name}, , NgNet\r\n\
         MIDlet-Jar-URL: {url}\r\nMIDlet-Jar-Size: {}\r\nMicroEdition-Profile: MIDP-1.0\r\n\
         MicroEdition-Configuration: CLDC-1.0\r\nNokia-MIDlet-Category: Game\r\n",
        jar.len()
    )
    .into_bytes()
}

/// The MIDlet's manifest.
pub fn manifest(name: &str, extra: &str) -> String {
    format!(
        "Manifest-Version: 1.0\r\nMIDlet-Name: {name}\r\nMIDlet-Vendor: ngfxe\r\nMIDlet-Version: 1.0\r\n\
         MIDlet-1: {name}, , NgMid\r\nMicroEdition-Profile: MIDP-1.0\r\nMicroEdition-Configuration: CLDC-1.0\r\n{extra}"
    )
}

/// The MIDlet's JAR, stored.
pub fn jar(name: &str, rgb: i32, extra: &str) -> Vec<u8> {
    jar_of(&manifest(name, extra), &midlet_classes(rgb))
}

/// [`jar`] with its files deflated. The installers of the Nokia 7610 and 6600 end with "Authorisation failed" on
/// [`jar`]'s stored ones \[C:run\].
pub fn packed_jar(name: &str, rgb: i32, extra: &str) -> Vec<u8> {
    build_deflated(&members(&manifest(name, extra), &midlet_classes(rgb)))
}

/// [`jar`] whose MIDlet saves a record each time it starts, as a game keeps its scores: the phone holds the suite's record
/// store [`SAVED`] beside it.
pub fn saving_jar(name: &str, rgb: i32, extra: &str) -> Vec<u8> {
    jar_of(&manifest(name, extra), &midlet_classes_with(rgb, true))
}

/// A JAR's files: its manifest `m`, then its classes.
fn members<'a>(m: &'a str, classes: &'a [(&'a str, Vec<u8>)]) -> Vec<(&'a str, &'a [u8])> {
    let mut files: Vec<(&str, &[u8])> = vec![("META-INF/MANIFEST.MF", m.as_bytes())];
    for (n, b) in classes {
        files.push((n, b));
    }
    files
}

fn jar_of(m: &str, classes: &[(&str, Vec<u8>)]) -> Vec<u8> {
    build_stored(&members(m, classes))
}

/// The MIDlet's JAR with an extra stored entry of `pad` bytes (a JAR of a chosen size).
pub fn jar_padded(name: &str, pad: usize) -> Vec<u8> {
    let m = manifest(name, "");
    let classes = midlet_classes(0x00FF00);
    let fill: Vec<u8> = (0..pad).map(|i| (i * 31 + 7) as u8).collect();
    let mut files: Vec<(&str, &[u8])> = vec![("META-INF/MANIFEST.MF", m.as_bytes())];
    for (n, b) in &classes {
        files.push((n, b));
    }
    files.push(("pad.bin", &fill));
    build_stored(&files)
}

/// Symbian's 16-bit checksum of `data`, going on from `crc`: the polynomial 0x1021, the high bit first.
fn symbian_crc(crc: u16, data: impl IntoIterator<Item = u8>) -> u16 {
    data.into_iter().fold(crc, |c, b| {
        (0..8).fold(c ^ u16::from(b) << 8, |c, _| {
            if c & 0x8000 == 0 { c << 1 } else { c << 1 ^ 0x1021 }
        })
    })
}

/// A Symbian installation file for the releases before version 9, named `name` in English, that a Series 60 phone
/// installs: it puts `data` at `to`, uncompressed, and brings no program.
///
/// # Panics
/// A name or a file past 4 GiB: never a test's.
#[must_use]
pub fn sis_with(name: &str, to: &str, data: &[u8]) -> Vec<u8> {
    let wide = |s: &str| -> Vec<u8> { s.encode_utf16().flat_map(u16::to_le_bytes).collect() };
    let len = |b: &[u8]| u32::try_from(b.len()).expect("a test's file is small");
    let (named, target, platform) = (wide(name), wide(to), wide("Series60ProductID"));
    // the header, the language, the file's record, the platform's, the name's, then what they point at
    let (language, file, needs, called, texts) = (100u32, 102u32, 150u32, 170u32, 178u32);
    let (at_name, at_target) = (texts, texts + len(&named));
    let at_platform = at_target + len(&target);
    let at_data = at_platform + len(&platform);
    let mut b = Vec::new();
    // its own UID (one of those free for tests), the system's, the installer's, and their checksum
    for uid in [0x0100_0002u32, 0x1000_3A12, 0x1000_0419] {
        b.extend(uid.to_le_bytes());
    }
    let every_other = |from: usize| symbian_crc(0, b.iter().skip(from).step_by(2).copied());
    let uids = u32::from(every_other(1)) << 16 | u32::from(every_other(0));
    b.extend(uids.to_le_bytes());
    b.extend([0, 0]); // the checksum of the rest, below
    // one language, one file, one thing it needs; nothing installed yet, to the drive `!`
    for n in [1u16, 1, 1, 0, 0, 0x21, 0] {
        b.extend(n.to_le_bytes());
    }
    b.extend(200u32.to_le_bytes()); // the installer's version
    // its texts are UTF-16 and its file is not compressed; an application, version 1.0
    for n in [9u16, 0, 1, 0] {
        b.extend(n.to_le_bytes());
    }
    // no variant; the places; no certificate, signature or capability; the room it takes
    for n in [0, language, file, needs, 0, called, 0, called, 0, len(data)] {
        b.extend(n.to_le_bytes());
    }
    b.resize(language as usize, 0);
    b.extend(1u16.to_le_bytes());
    // a plain file: from no name, to `to`, its length, its place, its length again, no type
    for n in [
        0,
        0,
        0,
        0,
        0,
        len(&target),
        at_target,
        len(data),
        at_data,
        len(data),
        0,
        0,
    ] {
        b.extend(n.to_le_bytes());
    }
    // Series 60, any version
    b.extend(0x101F_6F88u32.to_le_bytes());
    b.extend([0; 8]);
    for n in [len(&platform), at_platform, len(&named), at_name] {
        b.extend(n.to_le_bytes());
    }
    for part in [&named, &target, &platform, data] {
        b.extend(part);
    }
    let sum = symbian_crc(0, b[..16].iter().chain(&b[18..]).copied());
    b[16..18].copy_from_slice(&sum.to_le_bytes());
    b
}

/// A JAD for `jar`.
pub fn jad(name: &str, jar: &[u8], url: &str) -> Vec<u8> {
    format!(
        "MIDlet-Name: {name}\r\nMIDlet-Vendor: ngfxe\r\nMIDlet-Version: 1.0\r\nMIDlet-1: {name}, , NgMid\r\n\
         MIDlet-Jar-URL: {url}\r\nMIDlet-Jar-Size: {}\r\n",
        jar.len()
    )
    .into_bytes()
}

fn vlq(mut n: u32) -> Vec<u8> {
    let mut b = vec![(n & 0x7F) as u8];
    n >>= 7;
    while n != 0 {
        b.push(0x80 | (n & 0x7F) as u8);
        n >>= 7;
    }
    b.reverse();
    b
}

/// A Symbian app's installation file for the releases before version 9, named `name` in English and holding no file:
/// what tells the kind and the name, and nothing a phone installs.
///
/// # Panics
/// A name past 4 GiB: never a test's.
#[must_use]
pub fn sis(name: &str) -> Vec<u8> {
    let text: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut b = vec![0u8; 100];
    // its own UID (one of those free for tests), the system's, the installer's
    for (at, uid) in [(0, 0x0100_0001u32), (4, 0x1000_3A12), (8, 0x1000_0419)] {
        b[at..at + 4].copy_from_slice(&uid.to_le_bytes());
    }
    b[0x12] = 1; // one language
    b[0x24] = 1; // its texts are UTF-16
    b[0x30] = 100; // where the language's code is
    b[0x40] = 102; // where the name's record is
    b.extend(1u16.to_le_bytes());
    b.extend(u32::try_from(text.len()).expect("a test's name is short").to_le_bytes());
    b.extend(110u32.to_le_bytes());
    b.extend(text);
    b
}

/// A type-0 MIDI file of `notes`, each a quarter note on the piano.
pub fn midi(notes: &[u8]) -> Vec<u8> {
    let mut ev = Vec::new();
    ev.extend_from_slice(&[0, 0xFF, 0x51, 3, 0x07, 0xA1, 0x20]); // 500,000 us a quarter
    ev.extend_from_slice(&[0, 0xC0, 0]);
    for &n in notes {
        ev.extend_from_slice(&[0, 0x90, n, 100]);
        ev.extend(vlq(240));
        ev.extend_from_slice(&[0x80, n, 0]);
    }
    ev.extend_from_slice(&[0, 0xFF, 0x2F, 0]);
    let mut out = b"MThd\0\0\0\x06\0\0\0\x01\x01\xE0MTrk".to_vec();
    out.extend_from_slice(&(ev.len() as u32).to_be_bytes());
    out.extend(ev);
    out
}

/// A GIF87a of one pixel: a two-colour table, the image's LZW data clear, pixel 0, end (codes 4, 0, 5 at three bits).
pub fn gif() -> Vec<u8> {
    let mut g = b"GIF87a".to_vec();
    g.extend_from_slice(&[1, 0, 1, 0, 0x80, 0, 0]);
    g.extend_from_slice(&[0x20, 0x60, 0xC8, 0xFA, 0xD2, 0x28]);
    g.extend_from_slice(&[0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0]);
    g.extend_from_slice(&[2, 2, 0x44, 0x01, 0, 0x3B]);
    g
}

/// A GIF87a of `w` x `h` in 128 greys. Every code is a byte: the table is cleared before one needs nine bits.
pub fn gif_of(w: u16, h: u16) -> Vec<u8> {
    const CLEAR: u8 = 128;
    let mut g = b"GIF87a".to_vec();
    g.extend(w.to_le_bytes());
    g.extend(h.to_le_bytes());
    g.extend_from_slice(&[0xF6, 0, 0]);
    g.extend((0..128u8).flat_map(|v| [v * 2; 3]));
    g.extend_from_slice(&[0x2C, 0, 0, 0, 0]);
    g.extend(w.to_le_bytes());
    g.extend(h.to_le_bytes());
    g.extend_from_slice(&[0, 7]);
    let greys: Vec<u8> = (0..u32::from(h))
        .flat_map(|y| (0..u32::from(w)).map(move |x| ((x + y) * 4 % 128) as u8))
        .collect();
    let mut codes = Vec::new();
    for run in greys.chunks(120) {
        codes.push(CLEAR);
        codes.extend_from_slice(run);
    }
    codes.push(CLEAR + 1);
    for block in codes.chunks(255) {
        g.push(block.len() as u8);
        g.extend_from_slice(block);
    }
    g.extend_from_slice(&[0, 0x3B]);
    g
}

/// A PNG of `w` x `h`, greyscale, its IDAT deflated.
pub fn png(w: u32, h: u32) -> Vec<u8> {
    fn chunk(out: &mut Vec<u8>, ty: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut c = ty.to_vec();
        c.extend_from_slice(data);
        out.extend_from_slice(&c);
        out.extend_from_slice(&ngfxe_digest::crc32(&c).to_be_bytes());
    }
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 0, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    let raw: Vec<u8> = (0..h)
        .flat_map(|y| core::iter::once(0).chain((0..w).map(move |x| ((x + y) * 8) as u8)))
        .collect();
    chunk(&mut out, b"IDAT", &miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6));
    chunk(&mut out, b"IEND", &[]);
    out
}

/// A 24-bit BMP of `w` x `h`.
pub fn bmp(w: u32, h: u32) -> Vec<u8> {
    let row = (w * 3).div_ceil(4) * 4;
    let size = 54 + row * h;
    let mut b = b"BM".to_vec();
    b.extend_from_slice(&size.to_le_bytes());
    b.extend_from_slice(&[0, 0, 0, 0, 54, 0, 0, 0, 40, 0, 0, 0]);
    b.extend_from_slice(&w.to_le_bytes());
    b.extend_from_slice(&h.to_le_bytes());
    b.extend_from_slice(&[1, 0, 24, 0, 0, 0, 0, 0]);
    b.extend_from_slice(&(row * h).to_le_bytes());
    b.extend_from_slice(&[0; 16]);
    b.extend((0..row * h).map(|i| (i % 251) as u8));
    b
}

/// A WBMP of `w` x `h` (both below 128).
pub fn wbmp(w: u8, h: u8) -> Vec<u8> {
    let mut b = vec![0, 0, w, h];
    b.extend((0..usize::from(w).div_ceil(8) * usize::from(h)).map(|i| if i % 2 == 0 { 0xAA } else { 0x55 }));
    b
}

/// A baseline JPEG of 8 x 8 flat grey: one component, a DC table of one code, an AC table of the end of block.
pub fn jpeg() -> Vec<u8> {
    let mut j = vec![0xFF, 0xD8];
    j.extend_from_slice(&[0xFF, 0xDB, 0, 67, 0]);
    j.extend_from_slice(&[1; 64]);
    j.extend_from_slice(&[0xFF, 0xC0, 0, 11, 8, 0, 8, 0, 8, 1, 1, 0x11, 0]);
    // DC table 0: one code of length 1 for category 0; AC table 0: one code of length 1 for EOB (0x00)
    j.extend_from_slice(&[
        0xFF, 0xC4, 0, 20, 0x00, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ]);
    j.extend_from_slice(&[
        0xFF, 0xC4, 0, 20, 0x10, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ]);
    j.extend_from_slice(&[0xFF, 0xDA, 0, 8, 1, 1, 0x00, 0, 63, 0]);
    j.push(0x3F); // DC "0", EOB "0", padded with ones
    j.extend_from_slice(&[0xFF, 0xD9]);
    j
}

/// A vCard 2.1.
pub fn vcard(given: &str, family: &str, number: &str) -> Vec<u8> {
    format!("BEGIN:VCARD\r\nVERSION:2.1\r\nN:{family};{given}\r\nTEL;CELL:{number}\r\nEND:VCARD\r\n").into_bytes()
}

/// A vCalendar 1.0 of one event.
pub fn vcalendar(summary: &str) -> Vec<u8> {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:1.0\r\nBEGIN:VEVENT\r\nCATEGORIES:MEETING\r\nSUMMARY:{summary}\r\n\
         DTSTART:20260927T100000\r\nDTEND:20260927T110000\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
    )
    .into_bytes()
}

#[cfg(test)]
mod tests {
    use super::{build_stored, jar, packed_jar};
    use crate::zip::{Entry, JAR, Zip};
    use alloc::vec::Vec;
    use ngfxe_digest::fnv::fnv1a64_of;

    #[test]
    fn the_stored_jar_is_the_bytes_it_always_has() {
        let z = build_stored(&[
            ("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\r\n"),
            ("a/B.class", &[1, 2, 3]),
        ]);
        assert_eq!((z.len(), fnv1a64_of(&z)), (258, 0x34c3_d1ad_73cd_f6f8));
    }

    #[test]
    fn the_packed_jar_has_the_same_files_all_deflated() {
        let (stored, packed) = (jar("T", 0xFF, ""), packed_jar("T", 0xFF, ""));
        let read = |jar| {
            let z = Zip::read(jar, JAR).unwrap();
            let one = |e: &Entry| (e.name.clone(), e.method, z.read_entry(e).unwrap());
            z.entries().iter().map(one).collect::<Vec<_>>()
        };
        let deflated: Vec<_> = read(&stored)
            .into_iter()
            .map(|(name, _, bytes)| (name, 8, bytes))
            .collect();
        assert_eq!(read(&packed), deflated);
    }
}
