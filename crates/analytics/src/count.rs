//! What is counted on the device and sent once a minute as one event per kind (docs/adr/0026):
//! features, sync errors, QML errors and mail pages litehtml could not lay out. A count is kept
//! across runs under a key such as `feature|reply|key|`.

use crate::event::{ErrorKind, Event, Feature, Page, Provider, QmlFile, Via};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Count {
    Feature {
        feature: Feature,
        via: Via,
        page: Option<Page>,
    },
    SyncError {
        provider: Provider,
        kind: ErrorKind,
    },
    QmlError {
        file: QmlFile,
        line: u32,
    },
    RenderFallback,
}

impl Count {
    pub fn key(&self) -> String {
        match self {
            Count::Feature { feature, via, page } => {
                format!(
                    "feature|{}|{}|{}",
                    feature.as_str(),
                    via.as_str(),
                    page.map_or("", |p| p.as_str())
                )
            }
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
            ["feature", f, v, p] => Some(Count::Feature {
                feature: Feature::parse(f)?,
                via: Via::parse(v)?,
                page: if p.is_empty() {
                    None
                } else {
                    Some(Page::parse(p)?)
                },
            }),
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
            Count::Feature { feature, via, page } => Event::FeatureUsed {
                feature,
                via,
                page,
                count,
            },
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
