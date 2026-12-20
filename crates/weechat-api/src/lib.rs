//! Client for the WeeChat relay **api** protocol (WeeChat ≥ 4.x).
//!
//! * [`auth`] — handshake negotiation and credential construction (plain, sha256/512,
//!   pbkdf2+sha256/512, TOTP), verified against a live WeeChat 4.10.5 relay.
//! * [`transport`] — TCP, TLS (with certificate pinning) and UNIX-socket endpoints.
//! * [`http`] — minimal HTTP/1.1 client used for the unauthenticated handshake and REST calls.
//! * [`connection`] — authenticated WebSocket with request/response correlation and pushed events.
//! * [`session`] — reconnecting supervisor that performs the race-free initial sync.

pub mod auth;
pub mod connection;
pub mod error;
pub mod event;
pub mod http;
pub mod proxy;
pub mod roots;
pub mod session;
pub mod transport;
pub mod types;

pub use auth::{Credentials, HashAlgo};
pub use connection::{Connection, Eager, Incoming};
pub use error::{Error, Result};
pub use event::Event;
pub use proxy::{Proxy, ProxyKind};
pub use session::{Session, SessionConfig, SessionUpdate};
pub use transport::{CertProblem, Endpoint, TlsConfig};
pub use types::*;

/// Lowest relay api version this client is tested against (`relay_api_version_number`).
/// WeeChat 4.10.5 reports "0.6.0" = 1536.
pub const MIN_RELAY_API_VERSION: i64 = 0x0600;
