//! What is counted on the device and sent once a minute as one event per kind (docs/adr/0026):
//! sync errors, QML errors and mail pages litehtml could not lay out, which can come in bursts.
//! A count is kept across runs under a key such as `sync_error|gmail|auth`. A feature is not
//! counted: each use goes out as its own event.

use crate::event::{ErrorKind, Event, Provider, QmlFile};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Count {
    SyncError { provider: Provider, kind: ErrorKind },
    QmlError { file: QmlFile, line: u32 },
    RenderFallback,
}

impl Count {
    pub fn key(&self) -> String {
        match self {
            Count::SyncError { provider, kind } => {
                format!("sync_error|{}|{}", provider.as_str(), kind.as_str())
            }
            Count::QmlError { file, line } => format!("qml_error|{}|{line}", file.as_str()),
            Count::RenderFallback => "render_fallback".into(),
        }
    }

    pub fn parse(key: &str) -> Option<Count> {
        let parts: Vec<&str> = key.split('|').collect();
        match parts.as_slice() {
            ["sync_error", p, k] => Some(Count::SyncError {
                provider: Provider::parse(p)?,
                kind: ErrorKind::parse(k)?,
            }),
            ["qml_error", f, l] => Some(Count::QmlError {
                file: QmlFile::of(f)?,
                line: l.parse().ok()?,
            }),
            ["render_fallback"] => Some(Count::RenderFallback),
            _ => None,
        }
    }

    pub fn event(self, count: u64) -> Event {
        match self {
            Count::SyncError { provider, kind } => Event::SyncError {
                provider,
                kind,
                count,
            },
            Count::QmlError { file, line } => Event::QmlError { file, line, count },
            Count::RenderFallback => Event::RenderFallback { count },
        }
    }
}
