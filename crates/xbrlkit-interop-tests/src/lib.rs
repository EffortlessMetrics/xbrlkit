//! Interop test lane helpers.

use receipt_types::Receipt;
use receipt_types::oracle_comparison_receipt;

#[must_use]
pub fn interop_receipt(subject: &str) -> Receipt {
    oracle_comparison_receipt(subject)
}
