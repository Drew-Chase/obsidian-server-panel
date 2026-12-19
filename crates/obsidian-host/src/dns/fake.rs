use std::sync::Mutex;

use async_trait::async_trait;

use super::{DnsError, DnsProvider, DnsRecord, RecordSpec, RecordType, ZoneRecords};

/// An in-memory zone. `extra` counts records of types the agent never reads.
#[derive(Default)]
pub(crate) struct FakeDns {
	pub records: Mutex<Vec<DnsRecord>>,
	pub extra: Mutex<usize>,
	next: Mutex<u64>,
}

impl FakeDns {
	pub fn snapshot(&self) -> Vec<DnsRecord> {
		self.records.lock().unwrap().clone()
	}

	pub fn insert(&self, kind: RecordType, name: &str, content: &str, managed: bool) {
		let id = self.next_id();
		self.records.lock().unwrap().push(DnsRecord { id, kind, name: name.to_owned(), content: content.to_owned(), managed });
	}

	pub fn named(&self, kind: RecordType, name: &str) -> Vec<String> {
		let mut contents: Vec<String> = self.snapshot().into_iter().filter(|r| r.kind == kind && r.name == name).map(|r| r.content).collect();
		contents.sort();
		contents
	}

	fn next_id(&self) -> String {
		let mut next = self.next.lock().unwrap();
		*next += 1;
		format!("rec-{next}")
	}
}

#[async_trait]
impl DnsProvider for FakeDns {
	async fn list(&self) -> Result<ZoneRecords, DnsError> {
		let records = self.snapshot();
		let total = records.len() + *self.extra.lock().unwrap();
		Ok(ZoneRecords { records, total })
	}

	async fn create(&self, record: &RecordSpec) -> Result<DnsRecord, DnsError> {
		let created = DnsRecord { id: self.next_id(), kind: record.kind, name: record.name.clone(), content: record.content.clone(), managed: true };
		self.records.lock().unwrap().push(created.clone());
		Ok(created)
	}

	async fn update(&self, id: &str, record: &RecordSpec) -> Result<DnsRecord, DnsError> {
		let mut records = self.records.lock().unwrap();
		let existing = records.iter_mut().find(|r| r.id == id).ok_or(DnsError::Api { status: 404, message: "no record".to_owned() })?;
		*existing = DnsRecord { id: id.to_owned(), kind: record.kind, name: record.name.clone(), content: record.content.clone(), managed: true };
		Ok(existing.clone())
	}

	async fn delete(&self, id: &str) -> Result<(), DnsError> {
		self.records.lock().unwrap().retain(|r| r.id != id);
		Ok(())
	}
}
