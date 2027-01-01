// SPDX-License-Identifier: MPL-2.0

//! The two sides of the class `com.ngfxe.Core`, `java/com/ngfxe/Core.java` and `src/java.rs`, name the same methods in
//! the same form. No compiler sees both: Java looks them up when the library is loaded, and the app ends where one is
//! missing.

#![allow(clippy::disallowed_methods, reason = "a test: it reads the crate's own files")]

use std::collections::BTreeSet;
use std::path::Path;

fn read(file: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(file)).expect("the crate's own file")
}

/// `String start(int, boolean)`: a method in Java's words, without its parameters' names.
fn method(name: &str, takes: &[&str], gives: &str) -> String {
    format!("{gives} {name}({})", takes.join(", "))
}

/// The declaration `line` of Java's, from its result on: `String start(int page, boolean sound)`.
fn of_java(line: &str) -> String {
    let (head, rest) = line.split_once('(').expect("a method on one line");
    let (gives, name) = head.rsplit_once(' ').expect("a result and a name");
    let takes = rest.split(')').next().expect("its end").split(", ");
    let takes: Vec<&str> = takes.filter_map(|p| p.rsplit_once(' ')).map(|(t, _)| t).collect();
    method(name, &takes, gives)
}

/// Rust's name for a type of Java's, as Java has it.
fn java_type(rust: &str) -> &str {
    match rust {
        "jint" => "int",
        "jlong" => "long",
        "jboolean" => "boolean",
        "jbyte[]" => "byte[]",
        "JString" => "String",
        "android.content.Context" => "Context",
        other => panic!("{other}: a type this test does not know"),
    }
}

/// The declaration `line` of Rust's, from its name on: `start(page: jint, sound: jboolean) -> JString,`.
fn of_rust(line: &str) -> String {
    let (name, rest) = line.split_once('(').expect("a method on one line");
    let (takes, gives) = rest.split_once(')').expect("its end");
    let takes: Vec<&str> = takes
        .split(", ")
        .filter_map(|p| p.split_once(": "))
        .map(|(_, t)| java_type(t))
        .collect();
    let gives = gives
        .trim_end_matches(',')
        .strip_prefix(" -> ")
        .map_or("void", java_type);
    let mut words = name.split('_');
    let mut java = words.next().unwrap_or_default().to_owned();
    for w in words {
        java.push_str(&w[..1].to_uppercase());
        java.push_str(&w[1..]);
    }
    method(&java, &takes, gives)
}

/// The rest of each line of `text` that has `mark`, after it, read by `of`.
fn declared(text: &str, mark: &str, of: fn(&str) -> String) -> BTreeSet<String> {
    text.lines()
        .filter_map(|l| l.split_once(mark))
        .map(|(_, rest)| of(rest))
        .collect()
}

#[test]
fn java_and_the_library_name_the_same_methods() {
    let (java, rust) = (read("java/com/ngfxe/Core.java"), read("src/java.rs"));
    let (_, called) = java
        .split_once("// called by the library")
        .expect("Core.java's last part");
    for (what, java, rust) in [
        (
            "the library's methods",
            declared(&java, " native ", of_java),
            declared(&rust, " static extern fn ", of_rust),
        ),
        (
            "what the library calls",
            declared(called, "  private static ", of_java),
            declared(&rust, " static fn ", of_rust),
        ),
    ] {
        assert!(!java.is_empty(), "{what}");
        assert_eq!(java, rust, "{what}: Core.java's and java.rs's");
    }
}

#[test]
fn a_method_reads_alike_from_both_sides() {
    assert_eq!(
        of_java("byte[] drawn(int page, boolean late);"),
        "byte[] drawn(int, boolean)"
    );
    assert_eq!(
        of_rust("drawn(page: jint, late: jboolean) -> jbyte[],"),
        "byte[] drawn(int, boolean)"
    );
    assert_eq!(
        of_java("void onPicture(int page) {"),
        of_rust("on_picture(page: jint),")
    );
    assert_ne!(of_java("void back();"), of_rust("back() -> jboolean,"));
}
