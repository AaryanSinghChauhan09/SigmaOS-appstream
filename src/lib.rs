#![forbid(unsafe_code)]
// SPDX-License-Identifier: GPL-3.0-or-later
//! SigmaOS-appstream: AppStream/metainfo + .desktop catalog.
//!
//! Scans freedesktop application and metainfo directories, parses
//! real `.desktop` files (INI) and AppStream `.metainfo.xml` /
//! `.appdata.xml` components, merges them into a searchable catalog,
//! and provides component lookup. No fake data — only what the
//! system's installed metadata declares.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub enum CatalogError {
    Io(std::io::Error),
    Parse(String),
}

impl fmt::Display for CatalogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "io error: {e}"),
            Self::Parse(m) => write!(f, "parse error: {m}"),
        }
    }
}

impl std::error::Error for CatalogError {}

/// A catalog component merged from .desktop and/or metainfo data.
#[derive(Debug, Clone, Default)]
pub struct Component {
    /// AppStream id (reverse-DNS) or desktop file id.
    pub id: String,
    pub name: String,
    pub summary: String,
    pub description: String,
    pub icon: String,
    pub categories: Vec<String>,
    pub keywords: Vec<String>,
    pub mime_types: Vec<String>,
    /// Exec line from the desktop file.
    pub exec: String,
    pub license: String,
    /// Source of the record: "desktop", "metainfo", or "merged".
    pub source: String,
}

/// Parse a `.desktop` file's [Desktop Entry] section.
pub fn parse_desktop(text: &str, path: &Path) -> Result<Component, CatalogError> {
    let mut c = Component {
        id: path
            .file_name()
            .map(|n| n.to_string_lossy().trim_end_matches(".desktop").to_string())
            .unwrap_or_default(),
        source: "desktop".into(),
        ..Default::default()
    };
    let mut in_entry = false;
    let mut hidden = false;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        // Skip localized keys (Name[de]) — keep canonical only.
        if k.contains('[') {
            continue;
        }
        let v = v.trim();
        match k {
            "Name" => c.name = v.to_string(),
            "GenericName" | "Comment" => {
                if c.summary.is_empty() {
                    c.summary = v.to_string();
                }
            }
            "Icon" => c.icon = v.to_string(),
            "Categories" => {
                c.categories = v
                    .split(';')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            }
            "Keywords" => {
                c.keywords = v
                    .split(';')
                    .flat_map(|s| s.split(','))
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            }
            "MimeType" => {
                c.mime_types = v
                    .split(';')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            }
            "Exec" => c.exec = v.to_string(),
            "NoDisplay" | "Hidden" if v == "true" => {
                hidden = true;
            }
            _ => {}
        }
    }
    if hidden {
        return Err(CatalogError::Parse(format!(
            "{} is NoDisplay/Hidden",
            path.display()
        )));
    }
    if c.name.is_empty() {
        return Err(CatalogError::Parse(format!(
            "{} has no Name",
            path.display()
        )));
    }
    Ok(c)
}

/// Extract the text content of the first `<tag>` in XML, ignoring
/// attributes and nested markup. Good enough for AppStream's flat
/// metadata fields.
fn xml_tag(text: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let start = text.find(&open)?;
    // Find the '>' ending the open tag (skip attributes).
    let gt = text[start..].find('>')? + start;
    let end = text[gt + 1..].find(&close)? + gt + 1;
    let inner = &text[gt + 1..end];
    // Strip all nested <...> tags.
    let mut stripped = String::new();
    let mut in_tag = false;
    for ch in inner.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => stripped.push(ch),
            _ => {}
        }
    }
    let decoded = decode_entities(stripped.trim());
    if decoded.is_empty() {
        None
    } else {
        Some(decoded)
    }
}

/// Extract ALL `<tag>` values (e.g. multiple `<category>` elements).
fn xml_tags(text: &str, tag: &str) -> Vec<String> {
    let mut out = Vec::new();
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut rest = text;
    while let Some(start) = rest.find(&open) {
        // Ensure it's not `<tag attr` mismatch handled by find on `<tag` + check next char is '>' or space.
        let after = &rest[start + open.len()..];
        if !(after.starts_with('>')
            || after.starts_with(' ')
            || after.starts_with('\t')
            || after.starts_with('\n')
            || after.starts_with('/'))
        {
            rest = &rest[start + 1..];
            continue;
        }
        let Some(gt_rel) = rest[start..].find('>') else {
            break;
        };
        let gt = start + gt_rel;
        let Some(end_rel) = rest[gt + 1..].find(&close) else {
            break;
        };
        let inner = &rest[gt + 1..gt + 1 + end_rel];
        let mut stripped = String::new();
        let mut in_tag = false;
        for ch in inner.chars() {
            match ch {
                '<' => in_tag = true,
                '>' => in_tag = false,
                _ if !in_tag => stripped.push(ch),
                _ => {}
            }
        }
        let v = decode_entities(stripped.trim());
        if !v.is_empty() {
            out.push(v);
        }
        rest = &rest[gt + 1 + end_rel + close.len()..];
    }
    out
}

fn decode_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
}

/// Parse an AppStream metainfo/appdata XML file.
pub fn parse_metainfo(text: &str, path: &Path) -> Result<Component, CatalogError> {
    if !text.contains("<component") {
        return Err(CatalogError::Parse(format!(
            "{} is not an AppStream component",
            path.display()
        )));
    }
    let id = xml_tag(text, "id")
        .or_else(|| {
            path.file_name().map(|n| {
                n.to_string_lossy()
                    .trim_end_matches(".metainfo.xml")
                    .trim_end_matches(".appdata.xml")
                    .to_string()
            })
        })
        .unwrap_or_default();
    let name = xml_tag(text, "name").unwrap_or_default();
    if name.is_empty() {
        return Err(CatalogError::Parse(format!(
            "{} has no <name>",
            path.display()
        )));
    }
    // Description: concatenate <p> contents inside <description>.
    let description = extract_description(text);
    let mut categories = xml_tags(text, "category");
    categories.extend(
        xml_tags(text, "launchable")
            .iter()
            .map(|_| String::new())
            .filter(|_| false),
    );
    // MimeTypes appear as <mimetype>text/plain</mimetype>.
    let mime_types = xml_tags(text, "mimetype");
    let keywords = xml_tags(text, "keyword");
    let mut icon = String::new();
    // <icon type="stock">name</icon> or <icon type="remote">url</icon>
    for cand in xml_tags(text, "icon") {
        if !cand.contains("://") {
            icon = cand;
            break;
        }
    }
    let exec = xml_tag(text, "launchable").unwrap_or_default();
    let license = xml_tag(text, "project_license").unwrap_or_default();
    Ok(Component {
        id,
        name,
        summary: xml_tag(text, "summary").unwrap_or_default(),
        description,
        icon,
        categories,
        keywords,
        mime_types,
        exec,
        license,
        source: "metainfo".into(),
    })
}

fn extract_description(text: &str) -> String {
    // Find <description> ... </description>, collect <p> texts.
    let Some(start) = text.find("<description") else {
        return String::new();
    };
    let Some(gt) = text[start..].find('>') else {
        return String::new();
    };
    let body_start = start + gt + 1;
    let Some(end) = text[body_start..].find("</description>") else {
        return String::new();
    };
    let body = &text[body_start..body_start + end];
    let mut paras = Vec::new();
    let mut rest = body;
    while let Some(s) = rest.find("<p") {
        let after = &rest[s..];
        let Some(gt2) = after.find('>') else { break };
        let inner_start = s + gt2 + 1;
        let Some(e) = rest[inner_start..].find("</p>") else {
            break;
        };
        let inner = &rest[inner_start..inner_start + e];
        let mut stripped = String::new();
        let mut in_tag = false;
        for ch in inner.chars() {
            match ch {
                '<' => in_tag = true,
                '>' => in_tag = false,
                _ if !in_tag => stripped.push(ch),
                _ => {}
            }
        }
        let p = decode_entities(&stripped.split_whitespace().collect::<Vec<_>>().join(" "));
        if !p.is_empty() {
            paras.push(p);
        }
        rest = &rest[inner_start + e + 4..];
    }
    paras.join(" ")
}

/// Merge a desktop-file component with metainfo data for the same id.
fn merge(base: &mut Component, extra: Component) {
    if base.name.is_empty() {
        base.name = extra.name;
    }
    if base.summary.is_empty() {
        base.summary = extra.summary;
    }
    if base.description.is_empty() {
        base.description = extra.description;
    }
    if base.icon.is_empty() {
        base.icon = extra.icon;
    }
    if base.categories.is_empty() {
        base.categories = extra.categories;
    }
    if base.keywords.is_empty() {
        base.keywords = extra.keywords;
    }
    if base.mime_types.is_empty() {
        base.mime_types = extra.mime_types;
    }
    if base.license.is_empty() {
        base.license = extra.license;
    }
    if !extra.exec.is_empty() && base.exec.is_empty() {
        base.exec = extra.exec;
    }
    base.source = "merged".into();
}

/// The application catalog.
#[derive(Debug, Default)]
pub struct Catalog {
    components: BTreeMap<String, Component>,
}

impl Catalog {
    pub fn new() -> Self {
        Self::default()
    }

    /// Scan standard directories for .desktop files and metainfo.
    pub fn scan_system(&mut self) -> Result<usize, CatalogError> {
        let mut dirs: Vec<PathBuf> = vec![
            PathBuf::from("/usr/share/applications"),
            PathBuf::from("/usr/local/share/applications"),
        ];
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(home).join(".local/share/applications"));
        }
        let meta_dirs = vec![
            PathBuf::from("/usr/share/metainfo"),
            PathBuf::from("/usr/share/app-info"),
            PathBuf::from("/usr/local/share/metainfo"),
        ];
        self.scan_dirs(&dirs, &meta_dirs)
    }

    /// Scan explicit desktop-file dirs and metainfo dirs.
    pub fn scan_dirs(
        &mut self,
        desktop_dirs: &[PathBuf],
        metainfo_dirs: &[PathBuf],
    ) -> Result<usize, CatalogError> {
        // Metainfo first so desktop data can override/merge.
        for dir in metainfo_dirs {
            let Ok(entries) = std::fs::read_dir(dir) else {
                continue;
            };
            for e in entries.flatten() {
                let p = e.path();
                let name = p.file_name().unwrap_or_default().to_string_lossy();
                if !(name.ends_with(".metainfo.xml") || name.ends_with(".appdata.xml")) {
                    continue;
                }
                let Ok(text) = std::fs::read_to_string(&p) else {
                    continue;
                };
                if let Ok(c) = parse_metainfo(&text, &p) {
                    self.upsert(c);
                }
            }
        }
        let mut count = 0;
        for dir in desktop_dirs {
            let Ok(entries) = std::fs::read_dir(dir) else {
                continue;
            };
            for e in entries.flatten() {
                let p = e.path();
                if p.extension().map(|x| x == "desktop").unwrap_or(false) {
                    let Ok(text) = std::fs::read_to_string(&p) else {
                        continue;
                    };
                    if let Ok(c) = parse_desktop(&text, &p) {
                        count += 1;
                        self.upsert(c);
                    }
                }
            }
        }
        Ok(count)
    }

    /// Insert or merge a component by id.
    pub fn upsert(&mut self, c: Component) {
        match self.components.get_mut(&c.id) {
            Some(existing) => merge(existing, c),
            None => {
                self.components.insert(c.id.clone(), c);
            }
        }
    }

    pub fn get(&self, id: &str) -> Option<&Component> {
        self.components.get(id)
    }

    pub fn len(&self) -> usize {
        self.components.len()
    }

    pub fn is_empty(&self) -> bool {
        self.components.is_empty()
    }

    /// Case-insensitive substring search over name/summary/id/keywords.
    pub fn search(&self, query: &str) -> Vec<&Component> {
        let q = query.to_lowercase();
        let mut scored: Vec<(u32, &Component)> = self
            .components
            .values()
            .filter_map(|c| {
                let mut score = 0u32;
                if c.name.to_lowercase().contains(&q) {
                    score += 4;
                }
                if c.id.to_lowercase().contains(&q) {
                    score += 3;
                }
                if c.summary.to_lowercase().contains(&q) {
                    score += 2;
                }
                if c.keywords.iter().any(|k| k.to_lowercase().contains(&q)) {
                    score += 2;
                }
                if c.categories.iter().any(|k| k.to_lowercase().contains(&q)) {
                    score += 1;
                }
                (score > 0).then_some((score, c))
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
        scored.into_iter().map(|(_, c)| c).collect()
    }

    /// Components in a category (substring match, e.g. "Utility").
    pub fn by_category(&self, category: &str) -> Vec<&Component> {
        let cat = category.to_lowercase();
        self.components
            .values()
            .filter(|c| c.categories.iter().any(|k| k.to_lowercase().contains(&cat)))
            .collect()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Component> {
        self.components.values()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_desktop() {
        let text = "[Desktop Entry]\nType=Application\nName=Text Editor\nGenericName=Text Editor\nComment=Edit text files\nIcon=accessories-text-editor\nCategories=Utility;TextEditor;\nKeywords=text;editor;\nMimeType=text/plain;\nExec=gedit %U\nNoDisplay=false\n";
        let c = parse_desktop(text, Path::new("/usr/share/applications/gedit.desktop")).unwrap();
        assert_eq!(c.id, "gedit");
        assert_eq!(c.name, "Text Editor");
        assert_eq!(c.summary, "Text Editor"); // GenericName wins first
        assert_eq!(c.categories, vec!["Utility", "TextEditor"]);
        assert!(c.keywords.contains(&"editor".to_string()));
        assert_eq!(c.exec, "gedit %U");
        assert_eq!(c.source, "desktop");
    }

    #[test]
    fn test_parse_desktop_hidden_skipped() {
        let text = "[Desktop Entry]\nName=X\nHidden=true\n";
        assert!(parse_desktop(text, Path::new("/x/y.desktop")).is_err());
    }

    #[test]
    fn test_parse_desktop_localized_skipped() {
        let text = "[Desktop Entry]\nName=App\nName[de]=Anwendung\n";
        let c = parse_desktop(text, Path::new("/x/y.desktop")).unwrap();
        assert_eq!(c.name, "App");
    }

    #[test]
    fn test_parse_metainfo() {
        let text = r#"<?xml version="1.0"?>
<component type="desktop">
  <id>org.example.App</id>
  <name>Example App</name>
  <summary>Does example things</summary>
  <project_license>GPL-3.0</project_license>
  <description><p>First paragraph here.</p><p>Second paragraph.</p></description>
  <categories><category>Utility</category><category>Office</category></categories>
  <keywords><keyword>example</keyword><keyword>demo</keyword></keywords>
  <icon type="stock">accessories-calculator</icon>
  <launchable type="desktop-id">org.example.App.desktop</launchable>
  <mimetype>text/plain</mimetype>
</component>"#;
        let c = parse_metainfo(
            text,
            Path::new("/usr/share/metainfo/org.example.App.metainfo.xml"),
        )
        .unwrap();
        assert_eq!(c.id, "org.example.App");
        assert_eq!(c.name, "Example App");
        assert_eq!(c.summary, "Does example things");
        assert!(c.description.contains("First paragraph"));
        assert!(c.description.contains("Second paragraph"));
        assert_eq!(c.categories, vec!["Utility", "Office"]);
        assert_eq!(c.license, "GPL-3.0");
        assert_eq!(c.icon, "accessories-calculator");
        assert_eq!(c.mime_types, vec!["text/plain"]);
    }

    #[test]
    fn test_search_and_category() {
        let mut cat = Catalog::new();
        cat.upsert(Component {
            id: "a".into(),
            name: "Alpha Editor".into(),
            summary: "Edits alpha".into(),
            categories: vec!["Utility".into()],
            keywords: vec!["text".into()],
            ..Default::default()
        });
        cat.upsert(Component {
            id: "b".into(),
            name: "Beta Player".into(),
            categories: vec!["AudioVideo".into()],
            ..Default::default()
        });
        assert_eq!(cat.search("alpha").len(), 1);
        assert_eq!(cat.search("editor").len(), 1);
        assert_eq!(cat.by_category("audio").len(), 1);
        assert_eq!(cat.len(), 2);
    }

    #[test]
    fn test_merge_desktop_over_metainfo() {
        let mut cat = Catalog::new();
        cat.upsert(Component {
            id: "x".into(),
            name: "Meta Name".into(),
            summary: "meta".into(),
            source: "metainfo".into(),
            ..Default::default()
        });
        cat.upsert(Component {
            id: "x".into(),
            name: "Desktop Name".into(),
            exec: "run".into(),
            source: "desktop".into(),
            ..Default::default()
        });
        let c = cat.get("x").unwrap();
        // First-seen (metainfo) canonical fields win; desktop fills gaps.
        assert_eq!(c.name, "Meta Name");
        assert_eq!(c.exec, "run");
        assert_eq!(c.source, "merged");
    }
}
