//! Filing manifest and attachment inventory (folded from the former
//! `xbrlkit-edgar-attachments`).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Attachment {
    pub name: String,
    pub kind: String,
}
