//! Agent access over MCP (docs/adr/0022): AI agents on this computer use Hyperbox through the
//! running app, with the access the person allows for each Account and action. No Qt: the app
//! gives the tools its mail and calendar through [`Host`], and Settings › AI uses [`Agents`].

pub mod access;
pub mod agents;
pub mod host;
pub mod hub;
pub mod ids;
pub mod keys;
pub mod relay;
pub mod server;
pub mod settings;
pub mod tools;

pub use access::{Access, Action, Column, Preset};
pub use agents::{Agent, Agents, Kind};
pub use host::Host;
pub use hub::Hub;
pub use ids::Id;
