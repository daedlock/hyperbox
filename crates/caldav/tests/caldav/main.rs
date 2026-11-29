//! `hyperbox-caldav` against `FakeCalDav`: one test binary, so the conformance crate links once.

mod calendars;
mod discovery;
mod sync;
mod write;

use std::sync::Arc;

use hyperbox_caldav::{CalDav, Discovery, Found, Net, Service};
use hyperbox_conformance::caldav::{FakeCalDav, credentials};

pub async fn discover(fake: &Arc<FakeCalDav>, address: &str) -> Service {
    let net: Arc<dyn Net> = fake.clone();
    match Discovery::new(net, credentials(address))
        .unwrap()
        .find(address)
        .await
        .unwrap()
    {
        Found::Service(service) => service,
        found => panic!("{found:?}"),
    }
}

pub fn client(fake: &Arc<FakeCalDav>, address: &str, service: &Service) -> CalDav {
    CalDav::new(
        fake.clone(),
        credentials(address),
        service.home.clone(),
        service.quirks,
    )
    .unwrap()
}
