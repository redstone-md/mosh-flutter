//! OS work reads are bounded independently of retained historical Send admissions.
use super::*;
use serde::{Deserialize, Serialize};

const CURRENT: &str = "transfer-current/";
#[derive(Serialize, Deserialize)]
struct Current {
    view: UserTransfer,
    updated_ms: u64,
}

impl Persistence {
    /// Repair pre-index live admissions once during installation-owner startup.
    /// Historical quiescent Send records remain outside the OS work set.
    pub(crate) fn restore_current_transfer_index(&self) -> Result<(), PersistenceError> {
        let present: std::collections::BTreeSet<_> = self
            .current_user_transfers()?
            .into_iter()
            .map(|view| view.id)
            .collect();
        let missing: Vec<_> = self
            .user_transfers()?
            .into_iter()
            .filter(|view| {
                matches!(
                    view.state,
                    State::Running | State::WaitingExecution | State::Paused
                ) && !present.contains(&view.id)
            })
            .collect();
        if missing.is_empty() {
            return Ok(());
        }
        self.write(|tx| {
            for view in missing {
                self.write_current_transfer(tx, &view)?;
            }
            Ok(())
        })
    }

    pub(crate) fn current_user_transfers(&self) -> Result<Vec<UserTransfer>, PersistenceError> {
        let tx = self.db.begin_read().map_err(db_error)?;
        let rows = tx.open_table(BACKGROUND_DELIVERY).map_err(db_error)?;
        rows.range(CURRENT.."transfer-current0")
            .map_err(db_error)?
            .map(|row| {
                let (_, bytes) = row.map_err(db_error)?;
                let current: Current = decode(&decrypt_blob(&self.dek, bytes.value())?)?;
                Ok(current.view)
            })
            .collect()
    }

    pub(super) fn write_current_transfer(
        &self,
        tx: &redb::WriteTransaction,
        view: &UserTransfer,
    ) -> Result<(), PersistenceError> {
        let current = Current {
            view: view.clone(),
            updated_ms: crate::conversation::now_ms(),
        };
        Self::update_row(
            tx,
            BACKGROUND_DELIVERY,
            &format!("{CURRENT}{}", view.id),
            Some(&encrypt_blob(&self.dek, &encode(&current)?)?),
        )?;
        if !quiescent(view.state) {
            return Ok(());
        }
        let quiet = {
            let rows = tx.open_table(BACKGROUND_DELIVERY).map_err(db_error)?;
            let mut quiet = Vec::new();
            for row in rows.range(CURRENT.."transfer-current0").map_err(db_error)? {
                let (key, bytes) = row.map_err(db_error)?;
                let row: Current = decode(&decrypt_blob(&self.dek, bytes.value())?)?;
                if quiescent(row.view.state) && row.view.id != view.id {
                    quiet.push((row.updated_ms, key.value().to_owned()));
                }
            }
            quiet
        };
        for key in evicted_quiet_rows(quiet) {
            Self::update_row(tx, BACKGROUND_DELIVERY, &key, None)?;
        }
        Ok(())
    }

    pub(super) fn remove_current_transfer(
        tx: &redb::WriteTransaction,
        id: &str,
    ) -> Result<(), PersistenceError> {
        Self::update_row(tx, BACKGROUND_DELIVERY, &format!("{CURRENT}{id}"), None)
    }
}

/// The keys of the quiet rows a newly written quiet transfer pushes out: the
/// oldest by update time, ties by key, so that 63 others stay beside it.
fn evicted_quiet_rows(mut quiet: Vec<(u64, String)>) -> Vec<String> {
    quiet.sort();
    let excess = quiet.len().saturating_sub(63);
    quiet.into_iter().take(excess).map(|(_, key)| key).collect()
}

fn quiescent(state: State) -> bool {
    !matches!(
        state,
        State::Running | State::WaitingExecution | State::Paused
    )
}

#[cfg(test)]
mod tests {
    mod write_current_transfer {
        use super::super::*;
        use crate::api::conversation::BridgeConversationKind;
        use crate::test_temp_directory::TempDirectory;

        fn target() -> BridgeConversationRef {
            BridgeConversationRef {
                kind: BridgeConversationKind::Dm,
                id: "private-conversation".into(),
            }
        }

        /// Stores quiet transfer `index` as last updated at `1000 - index` ms,
        /// so the later an id sorts, the older its row.
        fn put_quiet(store: &Persistence, index: u64) {
            let current = Current {
                view: UserTransfer {
                    id: format!("transfer-{index:02}"),
                    target: target(),
                    attachment_id: None,
                    direction: Direction::Upload,
                    state: State::WaitingReceiver,
                    completed_bytes: 0,
                    total_bytes: 9,
                    revision: 1,
                },
                updated_ms: 1000 - index,
            };
            let key = format!("{CURRENT}{}", current.view.id);
            let blob = encrypt_blob(&store.dek, &encode(&current).unwrap()).unwrap();
            store
                .write(|tx| Persistence::update_row(tx, BACKGROUND_DELIVERY, &key, Some(&blob)))
                .unwrap();
        }

        #[test]
        fn the_least_recently_updated_quiet_transfer_leaves() {
            let directory = TempDirectory::new("transfer-current-eviction");
            let store =
                Persistence::open_with_dek(&directory.path().join("history.redb"), [49; 32])
                    .unwrap();
            (0..64).for_each(|index| put_quiet(&store, index));
            let admission = store
                .prepare_user_transfer(target(), Direction::Upload, None, 9)
                .unwrap();
            let mut current: Vec<_> = store
                .current_user_transfers()
                .unwrap()
                .into_iter()
                .map(|view| view.id)
                .collect();
            current.sort();
            let mut expected: Vec<_> = (0..63)
                .map(|index| format!("transfer-{index:02}"))
                .collect();
            expected.push(admission.id);
            expected.sort();
            assert_eq!(current, expected);
        }
    }

    mod evicted_quiet_rows {
        use super::super::evicted_quiet_rows;

        /// Quiet rows updated at `1..=count` ms, keyed by their time.
        fn rows(count: u64) -> Vec<(u64, String)> {
            (1..=count).map(|ms| (ms, format!("k{ms:03}"))).collect()
        }

        #[test]
        fn no_other_quiet_rows() {
            assert_eq!(evicted_quiet_rows(Vec::new()), Vec::<String>::new());
        }

        #[test]
        fn sixty_three_others() {
            assert_eq!(evicted_quiet_rows(rows(63)), Vec::<String>::new());
        }

        #[test]
        fn sixty_four_others() {
            assert_eq!(evicted_quiet_rows(rows(64)), vec!["k001"]);
        }

        #[test]
        fn sixty_five_others() {
            assert_eq!(evicted_quiet_rows(rows(65)), vec!["k001", "k002"]);
        }

        #[test]
        fn the_oldest_written_last() {
            let mut quiet = rows(64);
            quiet.rotate_left(1);
            assert_eq!(evicted_quiet_rows(quiet), vec!["k001"]);
        }

        #[test]
        fn two_oldest_updated_in_one_millisecond() {
            let mut quiet = rows(64);
            quiet[0] = (2, "k900".into());
            assert_eq!(evicted_quiet_rows(quiet), vec!["k002"]);
        }
    }
}
