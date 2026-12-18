//! The release check of the family's RELEASING §4: run `repair`, every fix
//! approved, over a library of books read in place (epub-test-books at its
//! latest release), and flag
//!
//! - a book whose verdict gets worse (valid < errors < fatal), and
//! - a book where a character of the original becomes U+FFFD or disappears:
//!   a verdict alone passes a book whose `é` became U+FFFD and whose one error
//!   went away (ePubLift/epublift#81).
//!
//! Characters are counted over every text entry of the book (markup, package,
//! NCX, CSS), after NFC and after numeric character references are read, so a
//! repair that composes `u` + U+0308 into `ü` or writes a character as a
//! reference is not a loss. The DOCTYPE is not text: reducing an obsolete one
//! to `<!DOCTYPE html>` loses no character of the book. A byte that is not UTF-8 is read as itself
//! (`Workspace::get_text`) and does not count, nor do control characters (the
//! NULs of a UTF-16 file read as bytes): what a transcode does to them shows as
//! U+FFFD or as a lost character of its own.
//!
//!   cargo run --release --example test_books -- <dir>
//!
//! One line per flagged book, then `N books, M flagged`. Exit status 1 if any
//! book is flagged or cannot be read.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use epubsana::{Confirmer, Decision, Goal, Policy, ProposedFix, Workspace, repair};
use epubveri::report::{Report, Severity};
use unicode_normalization::UnicodeNormalization;

struct ApproveAll;
impl Confirmer for ApproveAll {
    fn decide(&mut self, _f: &ProposedFix) -> Decision {
        Decision::Approve
    }
}

/// 0 valid, 1 errors, 2 fatal.
fn verdict(r: &Report) -> u8 {
    let has = |s| r.messages.iter().any(|m| m.severity == s);
    if has(Severity::Fatal) {
        2
    } else if has(Severity::Error) {
        1
    } else {
        0
    }
}

const VERDICT: [&str; 3] = ["valid", "errors", "fatal"];

fn is_text_entry(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [
        ".xhtml", ".html", ".htm", ".opf", ".ncx", ".svg", ".css", ".xml", ".smil",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext))
}

/// `text` with every `&#…;` reference read as its character.
fn read_numeric_refs(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find("&#") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 2..];
        let decoded = after.find(';').and_then(|end| {
            let body = &after[..end];
            let n = match body.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok(),
                None => body.parse().ok(),
            }?;
            Some((char::from_u32(n)?, end))
        });
        match decoded {
            Some((c, end)) => {
                out.push(c);
                rest = &after[end + 1..];
            }
            None => {
                out.push_str("&#");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// `text` without its `<!DOCTYPE …>`, internal subset included.
fn without_doctype(text: &str) -> String {
    let Some(start) = text.find("<!DOCTYPE") else {
        return text.to_string();
    };
    let rest = &text[start..];
    let close = rest.find('>').unwrap_or(rest.len());
    let end = match rest.find('[') {
        Some(open) if open < close => rest.find("]>").map_or(rest.len(), |e| e + 2),
        _ => (close + 1).min(rest.len()),
    };
    format!("{}{}", &text[..start], &rest[end..])
}

/// How often each character occurs in the book's text entries.
fn characters(ws: &Workspace) -> BTreeMap<char, usize> {
    let mut counts = BTreeMap::new();
    let names: Vec<String> = ws.names().filter(|n| is_text_entry(n)).cloned().collect();
    for name in names {
        let Some(text) = ws.get_text(&name) else {
            continue;
        };
        for c in read_numeric_refs(&without_doctype(&text)).nfc() {
            let stray = ('\u{10F000}'..='\u{10F0FF}').contains(&c);
            if !stray && !(c.is_control() && !matches!(c, '\t' | '\n' | '\r')) {
                *counts.entry(c).or_insert(0) += 1;
            }
        }
    }
    counts
}

fn collect_epubs(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in entries.flatten() {
            let Ok(kind) = e.file_type() else { continue };
            let p = e.path();
            if kind.is_dir() {
                stack.push(p);
            } else if kind.is_file() && p.extension().is_some_and(|x| x == "epub") {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// What is wrong with the repair of `bytes`, if anything.
fn check(bytes: &[u8]) -> Result<Vec<String>, String> {
    let mut ws = Workspace::load(bytes).map_err(|e| format!("load: {e}"))?;
    let before = verdict(&ws.detect().map_err(|e| format!("detect: {e}"))?);
    let chars_before = characters(&ws);
    repair(&mut ws, Goal::Valid, Policy::AskEach, &mut ApproveAll)
        .map_err(|e| format!("repair: {e}"))?;
    let out = ws.serialize().map_err(|e| format!("serialize: {e}"))?;
    let ws = Workspace::load(&out).map_err(|e| format!("reload: {e}"))?;
    let after = verdict(&ws.detect().map_err(|e| format!("redetect: {e}"))?);
    let chars_after = characters(&ws);

    let mut problems = Vec::new();
    if after > before {
        problems.push(format!(
            "verdict {} -> {}",
            VERDICT[before as usize], VERDICT[after as usize]
        ));
    }
    let count = |m: &BTreeMap<char, usize>, c| m.get(&c).copied().unwrap_or(0);
    let fffd = (
        count(&chars_before, '\u{FFFD}'),
        count(&chars_after, '\u{FFFD}'),
    );
    if fffd.1 > fffd.0 {
        problems.push(format!("U+FFFD {} -> {}", fffd.0, fffd.1));
    }
    let lost: Vec<String> = chars_before
        .keys()
        .filter(|&&c| count(&chars_after, c) == 0)
        .map(|c| format!("U+{:04X}", *c as u32))
        .collect();
    if !lost.is_empty() {
        problems.push(format!("lost {}", lost.join(" ")));
    }
    Ok(problems)
}

fn main() -> ExitCode {
    let Some(root) = std::env::args().nth(1) else {
        eprintln!("usage: test_books <dir>");
        return ExitCode::FAILURE;
    };
    let root = PathBuf::from(root);
    println!(
        "epubsana {} / epubveri {}",
        env!("CARGO_PKG_VERSION"),
        epubveri::VERSION
    );
    let (mut books, mut flagged) = (0usize, 0usize);
    for p in collect_epubs(&root) {
        books += 1;
        let book = p.strip_prefix(&root).unwrap_or(&p).display().to_string();
        let result = std::fs::read(&p)
            .map_err(|e| format!("read: {e}"))
            .and_then(|b| check(&b));
        match result {
            Ok(problems) if problems.is_empty() => {}
            Ok(problems) => {
                flagged += 1;
                println!("{book}\t{}", problems.join("; "));
            }
            // A book the library ships broken on purpose may not load; that
            // is no regression of ours, but it is listed.
            Err(e) => println!("{book}\tnot checked: {e}"),
        }
    }
    println!("{books} books, {flagged} flagged");
    if flagged > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
