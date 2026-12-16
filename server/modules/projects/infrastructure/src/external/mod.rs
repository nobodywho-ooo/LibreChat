//! Adapters for the systems outside our process that the application ports name: the
//! container engine running project sandboxes.

mod sandbox_runtime;

pub use sandbox_runtime::EngineSandboxRuntime;
