//! Row lookup and family costs for a large session catalog.

pub use vcode_runtime::catalog::*;

pub(crate) static CATALOG: vcode_kernel::Slot<Catalog> = vcode_kernel::Slot::new();
