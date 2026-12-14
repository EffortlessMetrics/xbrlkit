//! Interop test lane helpers.

use xbrlkit_receipts::Receipt;
use xbrlkit_receipts::oracle_comparison_receipt;

#[must_use]
pub fn interop_receipt(subject: &str) -> Receipt {
    oracle_comparison_receipt(subject)
}
