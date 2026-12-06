//! Reversible failures from real redb table validation, isolated to one store.
use super::*;
use redb::TableDefinition;
use redb::TableHandle;
use std::cell::RefCell;
use std::sync::Arc;

thread_local! {
    /// The key prefix of contact address rows this thread's writes refuse.
    static REFUSED_CONTACT_ADDRESS_KEYS: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Refused contact address rows (`refuse_contact_address_keys`) until dropped.
pub(crate) struct KeyFault;

impl Drop for KeyFault {
    fn drop(&mut self) {
        REFUSED_CONTACT_ADDRESS_KEYS.set(None);
    }
}

pub(crate) struct TableFault {
    store: Arc<Persistence>,
    table: Rows,
    rows: Vec<(String, Vec<u8>)>,
}

impl Persistence {
    pub(crate) fn refuse_background_delivery_writes(self: &Arc<Self>) -> TableFault {
        self.refuse_table_writes(BACKGROUND_DELIVERY)
    }

    pub(crate) fn refuse_message_writes(self: &Arc<Self>, tables: HistoryTables) -> TableFault {
        self.refuse_table_writes(tables.messages)
    }

    pub(crate) fn refuse_attempt_writes(self: &Arc<Self>) -> TableFault {
        self.refuse_table_writes(OUTBOUND_ATTEMPTS)
    }

    pub(crate) fn refuse_record_writes(self: &Arc<Self>, tables: HistoryTables) -> TableFault {
        self.refuse_table_writes(tables.conversations)
    }

    pub(crate) fn refuse_dm_snapshot_writes(self: &Arc<Self>) -> TableFault {
        self.refuse_table_writes(MLS_SNAPSHOT)
    }

    pub(crate) fn refuse_group_snapshot_writes(self: &Arc<Self>) -> TableFault {
        self.refuse_table_writes(GROUP_MLS_SNAPSHOT)
    }

    pub(crate) fn refuse_org_record_writes(self: &Arc<Self>) -> TableFault {
        self.refuse_table_writes(ORG_RECORDS)
    }

    pub(crate) fn refuse_org_roster_writes(self: &Arc<Self>) -> TableFault {
        self.refuse_table_writes(ORG_ROSTERS)
    }

    pub(crate) fn refuse_chat_name_writes(self: &Arc<Self>) -> TableFault {
        self.refuse_table_writes(CHAT_NAMES)
    }

    pub(crate) fn refuse_contact_address_writes(self: &Arc<Self>) -> TableFault {
        self.refuse_table_writes(CONTACT_ADDRESS)
    }

    pub(crate) fn refuse_deletion_reads(self: &Arc<Self>) -> TableFault {
        self.refuse_table_writes(MESSAGE_DELETIONS)
    }

    /// Refuses this thread's writes of contact address rows whose key starts
    /// with `prefix`, inside their transaction, until the fault is dropped.
    pub(crate) fn refuse_contact_address_keys(&self, prefix: &str) -> KeyFault {
        REFUSED_CONTACT_ADDRESS_KEYS.set(Some(prefix.to_string()));
        KeyFault
    }

    /// Fails a contact address row write [`Self::refuse_contact_address_keys`] refuses.
    pub(super) fn check_contact_address_key(key: &str) -> Result<(), PersistenceError> {
        REFUSED_CONTACT_ADDRESS_KEYS.with_borrow(|prefix| match prefix {
            Some(prefix) if key.starts_with(prefix.as_str()) => Err(PersistenceError::Db(format!(
                "refused contact address row {key}"
            ))),
            _ => Ok(()),
        })
    }

    fn refuse_table_writes(self: &Arc<Self>, table: Rows) -> TableFault {
        let tx = self.db.begin_write().expect("fault transaction");
        let rows = tx
            .open_table(table)
            .expect("original table")
            .iter()
            .expect("original rows")
            .map(|row| {
                let (key, value) = row.expect("original row");
                (key.value().to_string(), value.value().to_vec())
            })
            .collect();
        tx.delete_table(table).expect("replace original table");
        tx.open_table(TableDefinition::<&str, u64>::new(table.name()))
            .expect("incompatible table");
        tx.commit().expect("save incompatible table");
        TableFault {
            store: Arc::clone(self),
            table,
            rows,
        }
    }
}

impl Drop for TableFault {
    fn drop(&mut self) {
        let tx = self.store.db.begin_write().expect("repair transaction");
        tx.delete_table(self.table)
            .expect("remove incompatible table");
        {
            let mut table = tx.open_table(self.table).expect("restore table");
            for (key, value) in &self.rows {
                table
                    .insert(key.as_str(), value.as_slice())
                    .expect("restore row");
            }
        }
        tx.commit().expect("save repaired table");
    }
}
