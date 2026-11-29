//! `hyperbox-graph` against `FakeGraph`: one test binary, so the conformance crate links once.

mod calendars;
mod send;
mod sync;
mod throttle;
mod write;

use std::sync::Arc;

use hyperbox_conformance::gmail::FakeToken;
use hyperbox_conformance::graph::{FakeGraph, TOKEN};
use hyperbox_graph::{Calendar, Graph};

pub const MAIN: &str = "cal-main";
pub const SHARED: &str = "cal-shared";

pub fn client(fake: &FakeGraph) -> Graph {
    Graph::routed(FakeToken::new(TOKEN), &fake.uri()).unwrap()
}

pub fn client_with(fake: &FakeGraph, token: Arc<FakeToken>) -> Graph {
    Graph::routed(token, &fake.uri()).unwrap()
}

pub async fn calendar(graph: &Graph, id: &str) -> Calendar {
    graph
        .calendars()
        .await
        .unwrap()
        .into_iter()
        .find(|c| c.id == id)
        .unwrap()
}
