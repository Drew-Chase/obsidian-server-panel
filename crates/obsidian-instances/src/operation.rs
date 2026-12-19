//! Work that needs a server's files to itself. At most one operation holds a server at a time.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use obsidian_common::{CommonError, InstanceId, Result};
use strum::Display;

use crate::manager::InstanceManager;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Display)]
#[strum(serialize_all = "lowercase")]
pub enum Operation {
	Backup,
	Restore,
	Migration,
	Deletion,
	#[strum(serialize = "world change")]
	World,
	/// Reads the files for a clone or a template.
	Copy,
}

impl Operation {
	/// Backups and copies only read the files, so they are the operations that let a server run.
	fn needs_stopped_server(self) -> bool {
		!matches!(self, Self::Backup | Self::Copy)
	}
}

pub(crate) type Operations = Arc<Mutex<HashMap<InstanceId, Operation>>>;

/// Holds a server for one operation until it is dropped.
#[derive(Debug)]
pub struct OperationLock {
	id: InstanceId,
	operations: Operations,
}

impl OperationLock {
	pub fn instance_id(&self) -> InstanceId {
		self.id
	}
}

impl Drop for OperationLock {
	fn drop(&mut self) {
		lock(&self.operations).remove(&self.id);
	}
}

impl InstanceManager {
	pub fn begin_operation(&self, id: InstanceId, operation: Operation) -> Result<OperationLock> {
		match lock(&self.operations).entry(id) {
			Entry::Occupied(running) => return Err(busy(*running.get())),
			Entry::Vacant(free) => free.insert(operation),
		};
		let held = OperationLock { id, operations: Arc::clone(&self.operations) };
		// A start marks the server active before it looks for operations, so one of the two always sees the other.
		if operation.needs_stopped_server() && self.is_active_instance(id) {
			return Err(CommonError::Conflict("stop the server first".into()));
		}
		if self.is_installing(id) {
			return Err(CommonError::Conflict("the server is still installing".into()));
		}
		Ok(held)
	}

	pub(crate) fn ensure_startable(&self, id: InstanceId) -> Result<()> {
		if self.is_installing(id) {
			return Err(CommonError::Conflict("the server is still installing".into()));
		}
		self.ensure_no_exclusive_operation(id)
	}

	pub(crate) fn ensure_installable(&self, id: InstanceId) -> Result<()> {
		if self.is_active_instance(id) {
			return Err(CommonError::Conflict("stop the server first".into()));
		}
		match self.operation(id) {
			Some(running) if running != Operation::Migration => Err(busy(running)),
			_ => Ok(()),
		}
	}

	pub(crate) fn ensure_no_exclusive_operation(&self, id: InstanceId) -> Result<()> {
		match self.operation(id) {
			Some(running) if running.needs_stopped_server() => Err(busy(running)),
			_ => Ok(()),
		}
	}

	fn operation(&self, id: InstanceId) -> Option<Operation> {
		lock(&self.operations).get(&id).copied()
	}
}

fn busy(running: Operation) -> CommonError {
	CommonError::Conflict(format!("a {running} is running for this server; try again when it finishes"))
}

fn lock(operations: &Operations) -> MutexGuard<'_, HashMap<InstanceId, Operation>> {
	operations.lock().unwrap_or_else(PoisonError::into_inner)
}
