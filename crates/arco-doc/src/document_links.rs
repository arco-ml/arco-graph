//! Explicit documentary references, derived from the source bytes without a target catalog.
use std::collections::BTreeSet;

use arco_core::{DocumentLinkInput, DocumentReference, DocumentTarget};
use percent_encoding::percent_decode_str;
use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

/// The optional tldr convention recognizes command references in a page's opening summary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocumentLinkProfile {
    #[default]
    Structural,
    Tldr,
}

/// `key` is a logical slash-delimited corpus path. Its first directory names the
/// publication; flat keys share the anonymous publication. Citations are one-based
/// physical source lines. A Markdown reference link cites its use, not its definition.
pub fn markdown_document_links(
    key: &str,
    text: &str,
    profile: DocumentLinkProfile,
) -> DocumentLinkInput {
    if key.split('/').any(|part| matches!(part, "" | "." | ".."))
        || key.contains('\\')
        || key.chars().any(char::is_control)
    {
        return DocumentLinkInput::default();
    }
    let filename = key.rsplit('/').next().unwrap_or(key);
    let stem = markdown_stem(filename);
    let alias = wiki_alias(key, stem);
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let summary = (profile == DocumentLinkProfile::Tldr)
        .then(|| tldr_summary(text, stem))
        .flatten();
    let mut line_starts = vec![0];
    line_starts.extend(text.match_indices('\n').map(|(i, _)| i + 1));
    let mut references = BTreeSet::new();
    let mut image_depth = 0;
    let mut link_depth = 0;
    let options = Options::ENABLE_WIKILINKS | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
        let target = match event {
            Event::Start(Tag::Image { .. }) => {
                image_depth += 1;
                None
            }
            Event::End(TagEnd::Image) => {
                image_depth -= 1;
                None
            }
            Event::Start(Tag::Link {
                dest_url,
                link_type,
                ..
            }) => {
                link_depth += 1;
                if image_depth > 0 {
                    None
                } else if matches!(link_type, LinkType::WikiLink { .. }) {
                    wiki_target(key, &dest_url)
                } else {
                    markdown_target(key, &dest_url)
                }
            }
            Event::End(TagEnd::Link) => {
                link_depth -= 1;
                None
            }
            Event::Code(code)
                if image_depth == 0
                    && link_depth == 0
                    && summary.as_ref().is_some_and(|s| s.contains(&range.start)) =>
            {
                command_name(&code).and_then(|name| {
                    let extension = &filename[stem.len()..];
                    local_key(key, &format!("{name}{extension}"), false)
                })
            }
            _ => None,
        };
        if let Some(target) = target {
            if matches!(&target, DocumentTarget::Key(path) if path == key) {
                continue;
            }
            let physical_line = line_starts.partition_point(|offset| *offset <= range.start);
            if let Ok(line) = u32::try_from(physical_line) {
                references.insert((line, target));
            }
        }
    }
    DocumentLinkInput {
        aliases: vec![alias],
        references: references
            .into_iter()
            .map(|(line, target)| DocumentReference { line, target })
            .collect(),
    }
}

fn markdown_stem(file: &str) -> &str {
    if let Some((stem, ext)) = file.rsplit_once('.')
        && (ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown"))
    {
        stem
    } else {
        file
    }
}

fn wiki_alias(key: &str, name: &str) -> String {
    let namespace = key.split_once('/').map_or("", |(root, _)| root);
    let title: String = name.nfc().collect();
    format!("wiki/{namespace}/{title}")
}

fn markdown_target(key: &str, destination: &str) -> Option<DocumentTarget> {
    // Remove the URL fragment/query before decoding; %23 can occur in an actual filename.
    let raw = destination.split(['#', '?']).next()?;
    let path = percent_decode_str(raw).decode_utf8().ok()?;
    local_key(key, &path, false)
}

fn wiki_target(key: &str, destination: &str) -> Option<DocumentTarget> {
    let path = destination.split('#').next()?.trim();
    if !local_destination(path) {
        return None;
    }
    if !path.contains('/') {
        return Some(DocumentTarget::Alias(wiki_alias(key, markdown_stem(path))));
    }
    let relative = path.starts_with("./") || path.starts_with("../");
    let filename = path.rsplit('/').next()?;
    let target = if filename.contains('.') {
        path.to_owned()
    } else {
        format!("{path}.md")
    };
    local_key(key, &target, !relative)
}

fn local_destination(path: &str) -> bool {
    if path.is_empty()
        || path.starts_with('/')
        || path.ends_with('/')
        || path.contains('\\')
        || path.chars().any(char::is_control)
    {
        return false;
    }
    // URI schemes and drive prefixes occupy the first component before a colon.
    let first = path.split('/').next().unwrap_or_default();
    if let Some((scheme, _)) = first.split_once(':')
        && scheme
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphabetic)
        && scheme
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'-' | b'.'))
    {
        return false;
    }
    !matches!(path.rsplit('/').next(), Some("." | ".."))
}

fn local_key(source: &str, path: &str, publication_root: bool) -> Option<DocumentTarget> {
    if !local_destination(path) {
        return None;
    }
    let mut components: Vec<_> = source.split('/').collect();
    components.pop();
    let floor = usize::from(!components.is_empty());
    if publication_root {
        components.truncate(floor);
    }
    for component in path.split('/') {
        match component {
            "." | "" => (),
            ".." if components.len() > floor => {
                components.pop();
            }
            ".." => return None,
            component => components.push(component),
        }
    }
    Some(DocumentTarget::Key(components.join("/")))
}

fn command_name(text: &str) -> Option<String> {
    let mut parts = Vec::new();
    for word in text.split(' ') {
        if !word
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
            || !word
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'-' | b'_' | b'.'))
        {
            return None;
        }
        parts.push(word);
    }
    Some(parts.join("-"))
}

/// In a tldr page only the consecutive summary block after the command heading
/// uses code spans as names of other commands. Later snippets are usage examples.
fn tldr_summary(text: &str, stem: &str) -> Option<std::ops::Range<usize>> {
    let mut lines = text.split_inclusive('\n').scan(0, |offset, line| {
        let start = *offset;
        *offset += line.len();
        Some((start, line))
    });
    let (_, heading) = lines.find(|(_, line)| !line.trim().is_empty())?;
    let heading = heading.trim_end();
    if command_name(heading.strip_prefix("# ")?).as_deref() != Some(stem) {
        return None;
    }
    let (start, summary) = lines.find(|(_, line)| !line.trim().is_empty())?;
    if !summary.starts_with("> ") {
        return None;
    }
    let length = summary.len()
        + lines
            .take_while(|(_, line)| line.starts_with("> "))
            .map(|(_, line)| line.len())
            .sum::<usize>();
    Some(start..start + length)
}
