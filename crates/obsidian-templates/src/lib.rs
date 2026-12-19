//! Server clones and templates: copy a server with or without its worlds, save one as a template, and create
//! servers from templates.

mod copy;
mod filter;
mod manager;
mod model;
mod run;
mod store;

#[cfg(test)]
mod tests;

pub use manager::{PendingClone, PendingCreate, PendingSave, TemplateManager};
pub use model::{CloneRequest, CopyStarted, CreateFromTemplateRequest, SaveTemplateRequest, Template, TemplateList, UpdateTemplateRequest};
