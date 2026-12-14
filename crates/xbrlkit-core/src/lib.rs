//! Facade crate for `XBRLKit` (published as `xbrlkit-rs`).

mod diff;
mod export;
mod oim;

pub use diff::diff_reports;
pub use export::export_json;
pub use oim::to_json_value;
pub use xbrlkit_profiles::*;
pub use xbrlkit_receipts::*;
pub use xbrlkit_report_types::*;
pub use xbrlkit_validation::*;
