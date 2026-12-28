//! K6 (micro-plan S7): what never travels with the shared knowledge. Before E1 or E2 write a
//! byte, every text of the export is read: a secret or an absolute path stops the whole export
//! and the refusal says file, node, field and kind, never the value. A path inside the target
//! repository becomes relative instead, and the result says where.

use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD as BASE64, STANDARD_NO_PAD, URL_SAFE_NO_PAD};
use serde::Serialize;
use serde_json::Value;

use crate::Result;
use crate::knowledge::ExportData;

/// A secret the owner declares without giving it: the BLAKE3 of its bytes and how many they are.
/// A fragment is found when its own hash is declared too.
#[derive(Debug, Clone)]
pub struct DeclaredSecret {
    pub blake3: blake3::Hash,
    pub bytes: usize,
}

/// A field where a path inside the repository was made relative.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Relativized {
    pub chiave: String,
    pub campo: String,
}

/// Refusals name at most this many places.
const NAMED: usize = 10;
/// Shortest run read as a high-entropy secret, and its least Shannon entropy in bits per byte.
const ENTROPY_LENGTH: usize = 32;
const ENTROPY_BITS: f64 = 4.3;

fn token_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'=' | b'_' | b'-')
}

/// `prefix` followed by at least `least` bytes that `body` accepts.
fn prefixed(text: &str, prefix: &str, least: usize, body: fn(u8) -> bool) -> bool {
    text.match_indices(prefix).any(|(at, _)| {
        text.as_bytes()[at + prefix.len()..]
            .iter()
            .take_while(|byte| body(**byte))
            .count()
            >= least
    })
}

fn known_secret(text: &str) -> bool {
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    if ["ghp_", "gho_", "ghu_", "ghs_", "ghr_"]
        .iter()
        .any(|p| prefixed(text, p, 20, |b| b.is_ascii_alphanumeric()))
        || prefixed(text, "github_pat_", 22, word)
    {
        return true;
    }
    if ["AKIA", "ASIA"].iter().any(|p| {
        prefixed(text, p, 16, |b| {
            b.is_ascii_uppercase() || b.is_ascii_digit()
        })
    }) {
        return true;
    }
    if text.split("-----BEGIN ").skip(1).any(|rest| {
        rest.lines()
            .next()
            .is_some_and(|l| l.contains("PRIVATE KEY-----"))
    }) {
        return true;
    }
    assigned(text, &["accountkey", "sharedaccesskey"], |value| {
        value.bytes().take_while(|b| token_byte(*b)).count() >= 20
    }) || assigned(text, &["password", "passwd", "pwd"], secret_value)
}

/// Whether what follows a password name is a value and not the neutral form `<...>`.
fn secret_value(value: &str) -> bool {
    value.chars().next().is_some_and(|c| {
        !matches!(
            c,
            '<' | '(' | '[' | '{' | ';' | '&' | '`' | ',' | '"' | '\''
        )
    })
}

/// `name = value` or `name: value`, any case, with spaces and quotes around the separator, so
/// that connection strings, YAML and JSON text are all read.
fn assigned(text: &str, names: &[&str], value: impl Fn(&str) -> bool) -> bool {
    let lower = text.to_ascii_lowercase();
    let pad = |c: char| matches!(c, ' ' | '\t' | '"' | '\'' | '\\');
    names.iter().any(|name| {
        lower.match_indices(name).any(|(at, _)| {
            let mut after = &text[at + name.len()..];
            // `password_hash`, `password-old`: the same name with a suffix.
            while let Some(suffix) = after.strip_prefix(['_', '-']) {
                after = suffix.trim_start_matches(|c: char| c.is_ascii_alphanumeric());
            }
            after
                .trim_start_matches(pad)
                .strip_prefix(['=', ':'])
                .is_some_and(|rest| {
                    let mut rest = rest.trim_start_matches(pad);
                    let next = rest.trim_start_matches(['\r', '\n']);
                    if next.len() < rest.len() && next.starts_with([' ', '\t']) {
                        rest = next.trim_start_matches(pad);
                    }
                    value(rest)
                })
        })
    })
}

/// A field whose name says it holds a password.
fn password_field(name: &str, value: &Value) -> bool {
    let name = name.to_ascii_lowercase();
    ["password", "passwd", "pwd"]
        .iter()
        .any(|n| name.split(['_', '-']).any(|part| part.ends_with(n)))
        && value.as_str().is_some_and(secret_value)
}

/// E-72d6: why a key cannot be used in a shared zone, or `None`: the same rule the export
/// applies, asked when the key is written.
pub fn forbidden_key(key: &str, declared: &[DeclaredSecret]) -> Option<&'static str> {
    forbidden(key, declared)
}

/// A piece of a name made of words: `Coder`, `32B`, `Q4`, `driverX`, `2025`, `1106b`.
fn word(piece: &str) -> bool {
    type Class = fn(&u8) -> bool;
    let (upper, lower, digit): (Class, Class, Class) = (
        u8::is_ascii_uppercase,
        u8::is_ascii_lowercase,
        u8::is_ascii_digit,
    );
    let shape = |parts: &[(Class, usize, usize)]| {
        let mut rest = piece.as_bytes();
        parts.iter().all(|(class, least, most)| {
            let n = rest.iter().take(*most).take_while(|b| class(b)).count();
            rest = &rest[n..];
            n >= *least
        }) && rest.is_empty()
    };
    compound(piece)
        || piece.len() <= 12
            && (shape(&[(upper, 0, 1), (lower, 1, 11), (upper, 0, 1), (digit, 0, 3)])
                || shape(&[
                    (upper, 1, 6),
                    (digit, 0, 4),
                    (u8::is_ascii_alphabetic, 0, 1),
                ])
                || shape(&[(digit, 1, 8), (u8::is_ascii_alphabetic, 0, 3)])
                || shape(&[(lower, 1, 8), (digit, 1, 4), (lower, 0, 1)]))
}

/// The longer words of real names: `DeepSeek`, `TheBloke`, `MiniCPM`, `cognitivecomputations`.
/// Every part is a word with a vowel and the whole is at least six letters, so that a random
/// group of four characters gains nothing from it.
fn compound(piece: &str) -> bool {
    let vowels = |part: &str| part.bytes().filter(|b| b"aeiouyAEIOUY".contains(b)).count();
    if piece.len() > 24 || !piece.is_ascii() {
        return false;
    }
    let letters = piece.trim_end_matches(|c: char| c.is_ascii_digit());
    if piece.len() - letters.len() > 3 {
        return false;
    }
    let body = letters.trim_end_matches(|c: char| c.is_ascii_uppercase());
    let capitals = letters.len() - body.len();
    if body.len() > 12 && capitals == 0 && body.bytes().all(|b| b.is_ascii_lowercase()) {
        return vowels(body) >= 4;
    }
    // The humps: each starts at a capital, the first one also at a small letter.
    let mut humps = Vec::new();
    let mut from = 0;
    for (at, byte) in body.bytes().enumerate() {
        if !byte.is_ascii_alphabetic() {
            return false;
        }
        if byte.is_ascii_uppercase() && at > 0 {
            humps.push(&body[from..at]);
            from = at;
        }
    }
    humps.push(&body[from..]);
    letters.len() >= 6
        && humps.len() <= 3
        && (humps.len() >= 2 && capitals <= 4 || (2..=4).contains(&capitals) && body.len() >= 4)
        && humps.iter().all(|hump| {
            hump.len() >= 3
                && vowels(hump) > 0
                && hump.bytes().skip(1).all(|b| b.is_ascii_lowercase())
        })
}

/// A long run that is a name (model, driver, engine) and not a token: at least three short
/// words between `-`, `_` or `/`. A random token does not come out this way.
fn name_like(run: &str) -> bool {
    let pieces: Vec<_> = run
        .split(['-', '_', '/'])
        .filter(|piece| !piece.is_empty())
        .collect();
    pieces.len() >= 3 && pieces.iter().all(|piece| word(piece))
}

fn high_entropy(text: &str) -> bool {
    text.split(|c: char| !c.is_ascii() || !token_byte(c as u8) || c == '=')
        .filter(|run| run.len() >= ENTROPY_LENGTH && !name_like(run))
        .any(|run| {
            let bytes = run.as_bytes();
            if !(bytes.iter().any(u8::is_ascii_lowercase)
                && bytes.iter().any(u8::is_ascii_uppercase)
                && bytes.iter().any(u8::is_ascii_digit))
            {
                return false;
            }
            let mut seen = [0_u32; 256];
            for byte in bytes {
                seen[usize::from(*byte)] += 1;
            }
            let length = bytes.len() as f64;
            let entropy: f64 = seen
                .iter()
                .filter(|n| **n > 0)
                .map(|n| {
                    let p = f64::from(*n) / length;
                    -p * p.log2()
                })
                .sum();
            entropy >= ENTROPY_BITS
        })
}

fn holds(bytes: &[u8], declared: &[DeclaredSecret]) -> bool {
    declared.iter().any(|secret| {
        secret.bytes > 0
            && bytes
                .windows(secret.bytes)
                .any(|window| blake3::hash(window) == secret.blake3)
    })
}

/// The bytes, and the bytes without the zeros UTF-16 puts between ASCII characters.
fn holds_text(bytes: &[u8], declared: &[DeclaredSecret]) -> bool {
    if holds(bytes, declared) {
        return true;
    }
    let narrow: Vec<u8> = bytes.iter().copied().filter(|b| *b != 0).collect();
    narrow.len() < bytes.len() && holds(&narrow, declared)
}

/// A declared secret as it is, or once encoded: percent, base64 (both alphabets, from any of
/// the four alignments) or hex, of UTF-8 or UTF-16 bytes.
fn declared_secret(text: &str, declared: &[DeclaredSecret]) -> bool {
    if declared.is_empty() {
        return false;
    }
    if holds_text(text.as_bytes(), declared) {
        return true;
    }
    for plain in [text.to_owned(), text.replace('+', " ")] {
        let percent: Vec<u8> = percent_encoding::percent_decode_str(&plain).collect();
        if holds_text(&percent, declared) {
            return true;
        }
    }
    text.split(|c: char| !c.is_ascii() || !token_byte(c as u8) || c == '=')
        .filter(|run| run.len() >= 8)
        .any(|run| {
            let base64 = (0..4).any(|skip| {
                let part = &run[skip..];
                let part = &part[..part.len() - usize::from(part.len() % 4 == 1)];
                STANDARD_NO_PAD
                    .decode(part)
                    .or_else(|_| URL_SAFE_NO_PAD.decode(part))
                    .is_ok_and(|bytes| holds_text(&bytes, declared))
            });
            if base64 {
                return true;
            }
            let hex: Option<Vec<u8>> = (run.len() % 2 == 0)
                .then(|| {
                    (0..run.len())
                        .step_by(2)
                        .map(|at| u8::from_str_radix(&run[at..at + 2], 16).ok())
                        .collect()
                })
                .flatten();
            hex.is_some_and(|bytes| holds_text(&bytes, declared))
        })
}

/// The shortest fragment of a declared secret that is recognised.
pub const FRAGMENT_BYTES: usize = 8;

/// What to declare for `value`: its hash and the hash of every window of [`FRAGMENT_BYTES`], so
/// that any longer fragment is found. The value itself is not kept.
pub fn declare_secret(value: &str) -> Vec<DeclaredSecret> {
    let bytes = value.as_bytes();
    let windows = (bytes.len() > FRAGMENT_BYTES)
        .then(|| bytes.windows(FRAGMENT_BYTES))
        .into_iter()
        .flatten();
    std::iter::once(bytes)
        .chain(windows)
        .filter(|part| !part.is_empty())
        .map(|part| DeclaredSecret {
            blake3: blake3::hash(part),
            bytes: part.len(),
        })
        .collect()
}

/// A UNC path starting at `at`, in any spelling: two or more separators, `\` or `/` mixed, a
/// server of one character or more and another separator; or `\\?\UNC\` and `//./UNC/`. A run of
/// `/` after `:` is the authority of a URL, not a share.
fn network_path(bytes: &[u8], at: usize) -> bool {
    let separator = |b: &u8| matches!(b, b'\\' | b'/');
    let run = bytes[at..].iter().take_while(|b| separator(b)).count();
    if run < 2 {
        return false;
    }
    if let Some(&previous) = at.checked_sub(1).and_then(|before| bytes.get(before)) {
        let url = previous == b':' && bytes[at..at + run].iter().all(|b| *b == b'/');
        if url || separator(&previous) || previous.is_ascii_alphanumeric() {
            return false;
        }
        if matches!(previous, b'.' | b'_') {
            return false;
        }
    }
    let after = &bytes[at + run..];
    if after.len() >= 2 && matches!(after[0], b'?' | b'.') && separator(&after[1]) {
        let device = &after[2..];
        return device.len() > 3
            && device[..3].eq_ignore_ascii_case(b"UNC")
            && separator(&device[3]);
    }
    let server = after
        .iter()
        .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
        .count();
    server >= 1 && after.get(server).is_some_and(separator)
}

/// Folders at the root of a Linux or macOS machine. A list, not "anything that starts with
/// a slash": the routes of an API start with one too.
const SYSTEM_FOLDERS: [&str; 22] = [
    "Applications",
    "Library",
    "System",
    "Volumes",
    "bin",
    "boot",
    "dev",
    "etc",
    "lib",
    "lib64",
    "media",
    "mnt",
    "opt",
    "private",
    "proc",
    "run",
    "sbin",
    "srv",
    "sys",
    "tmp",
    "usr",
    "var",
];

/// Names of no machine in particular, written in commands.
const NEUTRAL: [&str; 4] = ["/dev/null", "/dev/stdin", "/dev/stdout", "/dev/stderr"];

/// Whether the stars ending `before` open an emphasis that `rest` closes, as in
/// `**/etc/hosts**`. Stars that nothing closes belong to a pattern such as `**/bin/Release`.
fn emphasised(before: &str, rest: &str) -> bool {
    let stars = &before[before.trim_end_matches('*').len()..];
    !stars.is_empty()
        && rest.match_indices(stars).any(|(at, _)| {
            !rest[..at].ends_with(|c: char| c == '/' || c == '*' || c.is_whitespace())
        })
}

/// Whether an absolute path into a system folder starts at `at`: `/var/log`, not
/// `/v1/models`, not `<root>/var/x`, `@/lib/x`, `$(pwd)/tmp` or `**/bin/x`, and not the line
/// `#!/bin/sh` of a script.
fn system_path(text: &str, at: usize) -> bool {
    let (before, rest) = text.split_at(at);
    let Some(path) = rest.strip_prefix('/') else {
        return false;
    };
    // After a placeholder or a variable the path is relative to it; after `#!` it is a shebang.
    // `file:///var` is the one place where a slash stands before the path.
    let file_url = before.to_ascii_lowercase().ends_with("file://");
    if (before.ends_with(['>', '}', ']', ')', '%', '@', '/', '\\']) && !file_url)
        || before.ends_with("#!")
        || (before.ends_with('*') && !emphasised(before, rest))
    {
        return false;
    }
    if NEUTRAL.iter().any(|name| {
        rest.strip_prefix(name)
            .is_some_and(|after| !after.starts_with('/'))
    }) {
        return false;
    }
    path.split_once('/').is_some_and(|(folder, inside)| {
        // A hidden name such as `.env` is a name too.
        let name = inside.strip_prefix('.').unwrap_or(inside);
        SYSTEM_FOLDERS.contains(&folder)
            && name.starts_with(|c: char| c.is_alphanumeric() || c == '_')
    })
}

fn absolute_path(text: &str) -> Option<&'static str> {
    let bytes = text.as_bytes();
    let starts_word = |at: usize| {
        at == 0 || !(bytes[at - 1].is_ascii_alphanumeric() || matches!(bytes[at - 1], b'.' | b'_'))
    };
    for at in 0..bytes.len() {
        let rest = &bytes[at..];
        if rest.len() >= 3
            && rest[0].is_ascii_alphabetic()
            && rest[1] == b':'
            && matches!(rest[2], b'\\' | b'/')
            && starts_word(at)
        {
            return Some("percorso assoluto di Windows");
        }
        if network_path(bytes, at) {
            return Some("percorso di rete");
        }
        if !starts_word(at) {
            continue;
        }
        if rest.len() > 7 && rest[..7].eq_ignore_ascii_case(b"file://") {
            let host = &rest[7..];
            if host.len() > 10 && host[..10].eq_ignore_ascii_case(b"localhost/") {
                if let Some(kind) = absolute_path(&text[at + 16..]) {
                    return Some(kind);
                }
            } else if (host
                .first()
                .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
                && host.get(1) != Some(&b':'))
                // `file:////server/share`.
                || (host.len() > 2 && host.starts_with(b"//"))
            {
                return Some("percorso di rete");
            }
        }
        // Any case: macOS does not tell `/users` from `/Users`.
        for (prefix, kind) in [
            (&b"/Users/"[..], "percorso assoluto /Users"),
            (b"/home/", "percorso assoluto /home"),
            (b"/root/", "percorso assoluto /root"),
            (b"~/", "percorso della cartella utente"),
        ] {
            if rest
                .get(..prefix.len())
                .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
            {
                return Some(kind);
            }
        }
        if rest.len() >= 7
            && rest.starts_with(b"/mnt/")
            && rest[5].is_ascii_alphabetic()
            && rest[6] == b'/'
        {
            return Some("percorso assoluto /mnt");
        }
        if rest.starts_with(b"/") && system_path(text, at) {
            return Some("percorso assoluto di sistema");
        }
    }
    None
}

/// Why a text written by a person, such as a name or a reason, cannot go into a shared folder.
pub fn forbidden_text(text: &str, declared: &[DeclaredSecret]) -> Option<&'static str> {
    forbidden(text, declared)
}

const HIGH_ENTROPY: &str = "testo ad alta entropia";

pub(crate) fn forbidden(text: &str, declared: &[DeclaredSecret]) -> Option<&'static str> {
    if declared_secret(text, declared) {
        Some("segreto dichiarato")
    } else if known_secret(text) {
        Some("segreto in forma nota")
    } else if let Some(kind) = absolute_path(text) {
        Some(kind)
    } else if high_entropy(text) {
        Some(HIGH_ENTROPY)
    } else {
        None
    }
}

/// The ways the repository root can be written: as given, with `/`, and as WSL sees a drive.
fn roots(repo: &Path) -> Vec<String> {
    let Ok(absolute) = std::path::absolute(repo) else {
        return Vec::new();
    };
    let native = absolute
        .to_string_lossy()
        .trim_end_matches(['/', '\\'])
        .to_owned();
    let slashed = native.replace('\\', "/");
    let mut roots = vec![native, slashed.clone()];
    if let Some((drive, rest)) = slashed.split_once(":/")
        && drive.len() == 1
    {
        roots.push(format!("/mnt/{}/{rest}", drive.to_ascii_lowercase()));
    }
    roots.dedup();
    // A root that is a whole disk or `/` would make every path "inside".
    roots.retain(|root| root.matches(['/', '\\']).count() >= 2);
    roots
}

/// `text` with every path under one of `roots` written relative to it, with `/`.
fn relativize(text: &str, roots: &[String]) -> Option<String> {
    let mut out = text.to_owned();
    for root in roots {
        let windows = root.as_bytes().get(1) == Some(&b':');
        let mut from = 0;
        loop {
            let at = {
                let hay = &out.as_bytes()[from..];
                hay.windows(root.len()).position(|w| {
                    if windows {
                        // Either separator at every step, any case.
                        w.iter().zip(root.as_bytes()).all(|(a, b)| {
                            a.eq_ignore_ascii_case(b)
                                || (matches!(a, b'/' | b'\\') && matches!(b, b'/' | b'\\'))
                        })
                    } else {
                        w == root.as_bytes()
                    }
                })
            };
            let Some(at) = at.map(|at| at + from) else {
                break;
            };
            let end = at + root.len();
            from = end;
            let before = out[..at].chars().next_back();
            if before.is_some_and(|c| c.is_alphanumeric() || matches!(c, '.' | '_')) {
                continue;
            }
            let after = &out[end..];
            let mut next = after.chars();
            match next.next() {
                Some(c) if c.is_alphanumeric() || matches!(c, '_' | '-') => continue,
                Some('.') if next.next().is_some_and(char::is_alphanumeric) => continue,
                _ => {}
            }
            let mut length = after
                .find(|c: char| {
                    c.is_whitespace() || matches!(c, '"' | '\'' | '`' | ')' | ']' | '<' | '>' | '|')
                })
                .unwrap_or(after.len());
            // The full stop of a sentence is not part of the path.
            if let Some(before) = after[..length].strip_suffix('.')
                && before.chars().next_back().is_none_or(char::is_alphanumeric)
            {
                length -= 1;
            }
            let tail = after[..length].replace('\\', "/");
            if tail.split('/').any(|part| part == "..") {
                continue;
            }
            let tail = tail.trim_start_matches('/');
            let relative = if tail.is_empty() { "./" } else { tail };
            // `file://<root>` and `\\?\<root>` lose their prefix with the root.
            let start = ["file:///", "file://", "\\\\?\\", "//?/"]
                .iter()
                .find(|scheme| out[..at].ends_with(**scheme))
                .map_or(at, |scheme| at - scheme.len());
            let relative = relative.to_owned();
            out.replace_range(start..end + length, &relative);
            from = start + relative.len();
        }
    }
    (out != text).then_some(out)
}

/// A field name of the export holding the bytes of a text in base64.
fn encoded_field(name: &str) -> bool {
    matches!(name, "testo_base64" | "non_json_base64")
}

fn decoded(value: &Value) -> Option<Vec<u8>> {
    BASE64.decode(value.as_str()?).ok()
}

/// Makes the paths under the repository relative, in texts and in encoded texts.
fn rewrite(value: &mut Value, path: &str, roots: &[String], changed: &mut Vec<String>) {
    match value {
        Value::String(text) => {
            if let Some(new) = relativize(text, roots) {
                *text = new;
                changed.push(path.to_owned());
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter_mut().enumerate() {
                rewrite(item, &format!("{path}[{index}]"), roots, changed);
            }
        }
        Value::Object(map) => {
            for (name, item) in map.iter_mut() {
                let inner = join(path, name);
                if encoded_field(name)
                    && let Some(text) = decoded(item).and_then(|b| String::from_utf8(b).ok())
                {
                    if let Some(new) = relativize(&text, roots) {
                        *item = Value::String(BASE64.encode(new));
                        changed.push(inner);
                    }
                } else {
                    rewrite(item, &inner, roots, changed);
                }
            }
        }
        _ => {}
    }
}

fn join(path: &str, name: &str) -> String {
    if path.is_empty() {
        name.to_owned()
    } else {
        format!("{path}.{name}")
    }
}

/// Every forbidden text of `value` as (field, kind). A field name that is itself forbidden is
/// written `…`.
pub(crate) fn find(
    value: &Value,
    path: &str,
    declared: &[DeclaredSecret],
    // Fields that hold proper names (`finding.names` of a layer), by field path.
    proper: &[String],
    found: &mut Vec<(String, &'static str)>,
) {
    match value {
        Value::String(text) => {
            let kind = forbidden(text, declared).filter(|kind| {
                // A proper name is excused from the entropy rule only.
                *kind != HIGH_ENTROPY
                    || !proper
                        .iter()
                        .any(|name| path == name || *path == format!("campi.valori.{name}"))
            });
            if let Some(kind) = kind {
                found.push((path.to_owned(), kind));
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                find(item, &format!("{path}[{index}]"), declared, proper, found);
            }
        }
        Value::Object(map) => {
            for (name, item) in map {
                let kind = forbidden(name, declared);
                let inner = join(path, if kind.is_some() { "…" } else { name });
                if let Some(kind) = kind {
                    found.push((inner.clone(), kind));
                }
                if password_field(name, item) {
                    found.push((inner.clone(), "segreto in forma nota"));
                }
                match decoded(item).filter(|_| encoded_field(name)) {
                    Some(bytes) => {
                        let text = String::from_utf8_lossy(&bytes);
                        if let Some(kind) = forbidden(&text, declared) {
                            found.push((inner, kind));
                        }
                    }
                    None => find(item, &inner, declared, proper, found),
                }
            }
        }
        _ => {}
    }
}

/// Names a key without repeating it.
pub fn locator(key: &str) -> String {
    format!("@{}", &blake3::hash(key.as_bytes()).to_hex()[..12])
}

/// A key as a message may show it: by its code when it is itself forbidden.
pub(crate) fn shown(key: &str) -> String {
    if forbidden(key, &[]).is_some() {
        locator(key)
    } else {
        format!("\"{key}\"")
    }
}

/// Relativizes the paths under `repo`, then refuses the export if anything forbidden is left.
/// `folder` and `extension` say where each node would have gone. Nothing is written here.
pub(crate) fn guard(
    data: &mut ExportData,
    repo: &Path,
    folder: &str,
    extension: &str,
) -> Result<()> {
    let roots = roots(repo);
    // Old and new BLAKE3 of the originals a rewrite changed: citations pin them.
    let mut hashes = std::collections::BTreeMap::new();
    for (key, (_, entry)) in &mut data.files {
        let mut changed = Vec::new();
        rewrite(entry, "", &roots, &mut changed);
        if changed.iter().any(|f| f == "testo" || f == "testo_base64") {
            let original = match entry["testo"].as_str() {
                Some(text) => text.as_bytes().to_vec(),
                None => decoded(&entry["testo_base64"]).ok_or("export lost an original")?,
            };
            let new = blake3::hash(&original).to_hex().to_string();
            if let Some(old) = entry["blake3"].as_str() {
                hashes.insert((key.clone(), old.to_owned()), new.clone());
            }
            entry["blake3"] = Value::String(new);
        }
        data.report
            .percorsi_resi_relativi
            .extend(changed.into_iter().map(|campo| Relativized {
                chiave: key.clone(),
                campo,
            }));
    }
    for (_, entry) in data.files.values_mut() {
        for edge in entry
            .get_mut("archi")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            let Some(citation) = edge.get_mut("citazione") else {
                continue;
            };
            let cited = citation["documento"]
                .as_str()
                .zip(citation["blake3"].as_str());
            if let Some(new) = cited.and_then(|(k, h)| hashes.get(&(k.to_owned(), h.to_owned()))) {
                citation["blake3"] = Value::String(new.clone());
            }
        }
    }

    for (index, sequence) in data.sequences.iter_mut().enumerate() {
        let mut changed = Vec::new();
        rewrite(
            sequence,
            &format!("sequenze[{index}]"),
            &roots,
            &mut changed,
        );
        data.report
            .percorsi_resi_relativi
            .extend(changed.into_iter().map(|campo| Relativized {
                chiave: "indice.json".into(),
                campo,
            }));
    }

    let declared = &data.declared;
    let mut places = Vec::new();
    for (key, (file, entry)) in &data.files {
        let mut found = Vec::new();
        find(entry, "", declared, &data.proper, &mut found);
        if found.is_empty() {
            continue;
        }
        // A key that holds the value would put it in the message, and so would its file name.
        let node = if forbidden(key, declared).is_some() {
            format!(
                "a node of {folder} whose key is forbidden, {}",
                locator(key)
            )
        } else {
            let stem = file.strip_suffix(".json").unwrap_or(file);
            format!("{folder}/{stem}.{extension} node {key}")
        };
        places.extend(
            found
                .into_iter()
                .map(|(field, kind)| format!("{node} field {field}: {kind}")),
        );
    }
    for (index, sequence) in data.sequences.iter().enumerate() {
        let mut found = Vec::new();
        find(
            sequence,
            &format!("sequenze[{index}]"),
            declared,
            &[],
            &mut found,
        );
        places.extend(
            found
                .into_iter()
                .map(|(field, kind)| format!("{folder}/indice.json field {field}: {kind}")),
        );
    }
    if let Some(kind) = forbidden(&data.report.progetto, declared) {
        places.push(format!("{folder}/indice.json field progetto: {kind}"));
    }
    if places.is_empty() {
        return Ok(());
    }
    let total = places.len();
    places.truncate(NAMED);
    Err(format!(
        "export refused, nothing written: forbidden content in {total} places: {}. To fix it, write that note again without that content. A note whose key is forbidden is named by a code: retire-knowledge VAULT @code takes it out, then write it under another key. The history of the vault keeps what was retired: a real secret must be changed, and corpus_purge removes a document for good. A real secret stays blocked",
        places.join("; ")
    )
    .into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// E-72d6: real names of models, drivers and engines pass; secrets of the usual forms stay
    /// blocked. What is not blocked is listed here and in the contract.
    #[test]
    fn model_names_pass_and_the_adversarial_cases_are_known() {
        for name in [
            "llm:scoperta/b60-x1-driverX-motoreM-vulkan",
            "Qwen2.5-Coder-32B-Instruct-Q4_K_M",
            "Qwen2.5-Coder-32B-Instruct-abliterated-Q6_K_L",
            "Meta-Llama-3.1-70B-Instruct-GGUF-Q5_K_M",
            "DeepSeek-R1-Distill-Qwen-14B-Q4_K_M",
            "intel-level-zero-gpu-1.6.32224-B580-oneAPI-2025",
            "Mistral-Small-24B-Instruct-2501-IQ4_XS",
        ] {
            assert_eq!(forbidden_key(name, &[]), None, "{name}");
        }
        for (secret, blocked) in [
            // Random tokens, base64url with - and _ included.
            ("k7Qp-9xLm_2RtVb8NcYd4WzHs6JfGa1Ue3Tq5Po0Xi", true),
            ("Zx8_vB3nQ-mK7pL2wR9tY4uI6oP1aS5dF0gHjKlZcVbN", true),
            // JWT.
            (
                "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJVadQssw5c",
                true,
            ),
            // Not blocked, as before this change: license keys in groups (29 characters, one
            // case), a UUID used as a secret (one case), words joined by hyphens.
            ("XK4F9-QWE7R-TY2UI-OP8AS-DF3GH", false),
            ("3f2b8c1a-9d4e-4f6a-b7c8-1e2d3a4b5c6d", false),
            ("Correct-Horse-Battery-Staple-2024", false),
        ] {
            assert_eq!(forbidden_key(secret, &[]).is_some(), blocked, "{secret}");
        }
    }

    /// E-72d6, after the refusal of vault-01: CamelCase and long words of real names.
    #[test]
    fn camel_case_and_long_words_of_real_names_pass() {
        for name in [
            "DeepSeek-Coder-V2-Lite-Instruct-Q4_K_M",
            "bartowski/DeepSeek-Coder-V2-Lite-Instruct-GGUF-Q4_K_M",
            "TheBloke/CodeLlama-34B-Instruct-GGUF-Q4_K_M",
            "lmstudio-community/DeepSeek-R1-0528-Qwen3-8B-GGUF",
            "NousResearch/Hermes-3-Llama-3_1-8B-GGUF-Q5_K_M",
            "cognitivecomputations/Dolphin-Mistral-24B-Venice-Edition-Q6_K",
            "openbmb/MiniCPM-V-4_5-GGUF-Q8_0-AutoTokenizer-2025",
            "HuggingFaceTB/SmolLM2-1_7B-Instruct-GGUF-Q4_K_M",
            "OpenVINO/TinyLlama-1_1B-ChatML-OpenVINO-int4-ov",
        ] {
            assert_eq!(forbidden_key(name, &[]), None, "{name}");
        }
    }

    /// The price of letting names through: how many random grouped tokens read as a name.
    #[test]
    fn random_tokens_do_not_read_as_names() {
        const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        let mut random = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            ALPHABET[(state % ALPHABET.len() as u64) as usize] as char
        };
        for (groups, size) in [(1, 40), (3, 12), (4, 8), (5, 7), (6, 6), (8, 4), (10, 4)] {
            let samples = 50_000;
            let passed = (0..samples)
                .filter(|_| {
                    let token: Vec<String> = (0..groups)
                        .map(|_| (0..size).map(|_| random()).collect())
                        .collect();
                    name_like(&token.join("-"))
                })
                .count();
            println!("{groups}x{size}: {passed}/{samples}");
            assert!(passed * 500 <= samples, "{groups}x{size}: {passed}");
        }
    }

    #[test]
    fn neutral_forms_and_ordinary_text_pass() {
        for text in [
            "https://example.com/home/page",
            "<radice>\\dati e <radice>/Users",
            "password=<valore>",
            "password= (vuota)",
            "la password si chiede al titolare",
            "\"password\": \"<valore>\"",
            "file:///<radice>/x",
            "docs/micropiano_conoscenza-condivisa.md",
            "4d04e2e45fda10a34d04e2e45fda10a34d04e2e45fda10a34d04e2e45fda10a3",
            "arco-graph:decisione/solo-rust",
            "../home/x e ./root/y",
            "regex \\\\d+ e \\\\s*",
        ] {
            assert_eq!(forbidden(text, &[]), None, "{text}");
        }
    }

    #[test]
    fn system_folders_are_refused_and_routes_pass() {
        for text in [
            "/var/log/arco.log",
            "vedi /etc/hosts",
            "log=/tmp/x",
            "(/usr/local/bin/x)",
            "`/opt/arco`",
            "/mnt/dati/x",
            "/proc/meminfo",
            "/dev/dri/renderD128",
            "/Library/Logs/x",
            "/private/var/x",
            "file:///var/log/x",
            "file://localhost/etc/passwd",
            "/dev/null/x",
            "/etc/.env",
            "/var/.cache/x",
            "/etc/_local",
            "**/etc/hosts**",
            "il file *`/var/log/x`* e **/opt/arco/bin**",
        ] {
            assert!(forbidden(text, &[]).is_some(), "{text}");
        }
        for text in [
            "/v1/models",
            "GET /api/chat e /v1/dev/x",
            "/media",
            "https://example.com/var/log/x",
            "cmd > /dev/null 2>&1 </dev/null",
            "#!/usr/bin/env python",
            "<radice>/var/x e ${HOME}/tmp/x e %DATI%/etc/x",
            "docs/var/x e ./tmp/x",
            "i/o, 3/4, 27/12/2026, e/o",
            "/variabili/x",
            "import { cn } from \"@/lib/utils\"",
            "**/bin/Release/net10.0",
            "**/bin/** e **/tmp/*.log",
            "$(pwd)/tmp/out",
            "/var/... e /etc/..",
        ] {
            assert_eq!(forbidden(text, &[]), None, "{text}");
        }
    }

    #[test]
    fn password_forms_and_file_urls_are_found() {
        for text in [
            "password = gatto",
            "Password: gatto",
            "{\"password\": \"gatto\"}",
            "accountkey= abcdefghijklmnopqrstuvwx",
            "file://server/quota/x",
            "FILE://localhost/home/tizio",
            "file://_srv/quota",
            "Server=x;pwd=gatto",
            "password:\n  gatto",
            "password_hash: abc123",
        ] {
            assert!(forbidden(text, &[]).is_some(), "{text}");
        }
    }

    #[test]
    fn every_spelling_of_a_network_or_drive_path_is_refused() {
        for text in [
            "\\\\server\\quota\\x",
            "vedi \\\\server/quota/x",
            "vedi //server/quota/x",
            "vedi /\\server\\quota",
            "\\\\s\\quota\\x",
            "//s/quota",
            "\\\\?\\UNC\\server\\quota",
            "//?/UNC/server/quota",
            "\\\\.\\unc\\server\\quota",
            "\\\\\\\\server\\\\quota",
            "unc:\\\\server\\quota",
            "file:////server/quota",
            "C:/fuori/x",
            "c:\\fuori",
            "\\\\?\\C:\\fuori",
            "//?/C:/fuori",
            "/users/tizio/x",
            "/USERS/tizio/x",
            "/HOME/tizio/x",
        ] {
            assert!(forbidden(text, &[]).is_some(), "{text}");
        }
        for text in [
            "vedi https://example.com/a/b",
            "git@host:org/repo e docs//img/x.png",
            "// commento, a // b",
            "<radice>\\dati e <radice>/users",
            "api/users/elenco",
        ] {
            assert_eq!(forbidden(text, &[]), None, "{text}");
        }
    }

    #[test]
    fn a_nested_object_is_read_at_every_depth() {
        let value = serde_json::json!({"archi":[{"attributi":{"a":{"b":["C:\\fuori\\x"]},
            "db":{"pwd":"gatto"}}}]});
        let mut found = Vec::new();
        find(&value, "", &[], &[], &mut found);
        let fields: Vec<&str> = found.iter().map(|(field, _)| field.as_str()).collect();
        assert_eq!(
            fields,
            ["archi[0].attributi.a.b[0]", "archi[0].attributi.db.pwd"]
        );
    }

    #[test]
    fn a_path_leaves_the_repository_root_only_when_it_is_inside() {
        let roots = vec!["C:\\lavoro\\repo".to_owned(), "C:/lavoro/repo".to_owned()];
        let inside = |text| relativize(text, &roots);
        assert_eq!(
            inside("vedi c:\\Lavoro\\repo\\src\\a.rs qui").as_deref(),
            Some("vedi src/a.rs qui")
        );
        assert_eq!(inside("file:///C:/lavoro/repo/a").as_deref(), Some("a"));
        assert_eq!(inside("in C:/lavoro/repo.").as_deref(), Some("in ./."));
        assert_eq!(inside("C:\\lavoro/repo\\a").as_deref(), Some("a"));
        assert_eq!(inside("\\\\?\\C:\\lavoro\\repo\\a").as_deref(), Some("a"));
        assert_eq!(inside("C:\\lavoro\\repo-altro\\a"), None);
        assert_eq!(inside("C:\\lavoro\\repo.bak"), None);
        assert_eq!(inside("C:\\lavoro\\repo\\..\\segreto"), None);
    }
}
