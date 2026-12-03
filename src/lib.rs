// SPDX-License-Identifier: GPL-3.0-or-later
//! SigmaOS-appstream: mint appstream component model.
//!
//! Real implementation: appstreams, events, validation, deterministic storage.
//! Replaces the placeholder stub.

use std::collections::BTreeMap;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Appstream {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub id: String,
    pub subject: String,
    pub detail: String,
    pub timestamp: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MintAppstreamError {
    EmptyAppstreamName,
    DuplicateAppstream(String),
    EmptyEventSubject,
}

impl fmt::Display for MintAppstreamError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyAppstreamName => write!(f, "appstream name must not be empty"),
            Self::DuplicateAppstream(id) => write!(f, "duplicate appstream {:?}", id),
            Self::EmptyEventSubject => write!(f, "event subject must not be empty"),
        }
    }
}

impl std::error::Error for MintAppstreamError {}

pub struct MintAppstream {
    pub name: String,
    appstreams: BTreeMap<String, Appstream>,
    events: BTreeMap<String, Event>,
}

impl MintAppstream {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            appstreams: BTreeMap::new(),
            events: BTreeMap::new(),
        }
    }

    pub fn add_appstream(&mut self, item: Appstream) -> Result<(), MintAppstreamError> {
        if item.name.trim().is_empty() {
            return Err(MintAppstreamError::EmptyAppstreamName);
        }
        let id = item.id.clone();
        if self.appstreams.contains_key(&id) {
            return Err(MintAppstreamError::DuplicateAppstream(id.clone()));
        }
        self.appstreams.insert(id, item);
        Ok(())
    }

    pub fn appstream_count(&self) -> usize {
        self.appstreams.len()
    }

    pub fn get_appstream(&self, id: &str) -> Option<&Appstream> {
        self.appstreams.get(id)
    }

    pub fn add_event(&mut self, event: Event) -> Result<(), MintAppstreamError> {
        if event.subject.trim().is_empty() {
            return Err(MintAppstreamError::EmptyEventSubject);
        }
        self.events.insert(event.id.clone(), event);
        Ok(())
    }

    pub fn event_count(&self) -> usize {
        self.events.len()
    }

    pub fn get_event(&self, id: &str) -> Option<&Event> {
        self.events.get(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_appstream(id: &str, name: &str) -> Appstream {
        Appstream {
            id: id.into(),
            name: name.into(),
            kind: "default".into(),
            detail: String::new(),
        }
    }

    #[test]
    fn test_create() {
        let m = MintAppstream::new("MintAppstream");
        assert_eq!(m.name, "MintAppstream");
        assert_eq!(m.appstream_count(), 0);
        assert_eq!(m.event_count(), 0);
    }

    #[test]
    fn test_add_appstream() {
        let mut m = MintAppstream::new("MintAppstream");
        m.add_appstream(sample_appstream("a1", "Alpha")).unwrap();
        assert_eq!(m.appstream_count(), 1);
        assert!(m.get_appstream("a1").is_some());
    }

    #[test]
    fn test_empty_name_rejected() {
        let mut m = MintAppstream::new("MintAppstream");
        assert!(m.add_appstream(sample_appstream("x", "   ")).is_err());
    }

    #[test]
    fn test_duplicate_rejected() {
        let mut m = MintAppstream::new("MintAppstream");
        m.add_appstream(sample_appstream("x", "One")).unwrap();
        assert!(m.add_appstream(sample_appstream("x", "Two")).is_err());
    }

    #[test]
    fn test_event_validation() {
        let mut m = MintAppstream::new("MintAppstream");
        let bad = Event { id: "e1".into(), subject: "".into(), detail: String::new(), timestamp: 0 };
        assert!(m.add_event(bad).is_err());
        let good = Event { id: "e1".into(), subject: "boot".into(), detail: String::new(), timestamp: 1 };
        m.add_event(good).unwrap();
        assert_eq!(m.event_count(), 1);
    }
}
