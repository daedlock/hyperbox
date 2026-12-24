//! The Worker of a mailbox with its marks, for as long as one set-up or removal has it. Its random
//! word is in the marks: when another one wrote its own word since, this one stops.

use crate::account::{self, Worker, Zone};
use crate::address::random;
use crate::api::Api;
use crate::marks::Marks;
use crate::permission::Permission;
use crate::setup::{Done, Reason, needs};

/// Letters and digits of the word.
const WORD: usize = 12;

pub(crate) struct Claim<'a> {
    pub api: &'a Api,
    pub zone: &'a Zone,
    /// The name of the Worker.
    pub name: &'a str,
    pub address: &'a str,
    pub word: String,
}

impl<'a> Claim<'a> {
    pub fn new(api: &'a Api, zone: &'a Zone, name: &'a str, address: &'a str) -> Done<Self> {
        Ok(Self {
            api,
            zone,
            name,
            address,
            word: random(WORD).map_err(Reason::Failed)?,
        })
    }

    /// Our Worker with its marks; `None` when there is none.
    pub async fn worker(&self) -> Done<Option<(Worker, Marks)>> {
        let worker = account::worker(self.api, &self.zone.account, self.name)
            .await
            .map_err(needs(Permission::Workers))?;
        worker
            .map(|worker| {
                // Without our marks it is somebody else's.
                let marks = Marks::read(&worker.tags, self.address);
                marks.map(|m| (worker, m)).ok_or(Reason::Changed)
            })
            .transpose()
    }

    /// The Worker, while no other set-up or removal has it.
    pub async fn ours(&self) -> Done<(Worker, Marks)> {
        let found = self.worker().await?;
        found
            .filter(|(_, marks)| marks.run == self.word)
            .ok_or(Reason::Changed)
    }

    pub async fn mark(&self, worker: &Worker, marks: &Marks) -> Done<()> {
        let tags = marks.write(&worker.tags, self.address);
        account::tag_worker(self.api, &self.zone.account, &worker.id, &tags)
            .await
            .map_err(needs(Permission::Workers))
    }
}
