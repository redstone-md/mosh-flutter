//! The bound on untrusted pending group evidence: 32 rows and 1 MiB per prefix.

/// The keys of the stored rows to drop so that, with an incoming row of
/// `incoming` bytes, at most 32 rows and 1 MiB stay. `retained` holds each
/// other stored row's key and size in key order; the earliest keys go first.
pub(super) fn evicted_pending_evidence(
    retained: Vec<(String, usize)>,
    incoming: usize,
) -> Vec<String> {
    let mut size = retained.iter().map(|(_, size)| *size).sum::<usize>() + incoming;
    let mut count = retained.len() + 1;
    let mut evicted = Vec::new();
    for (old_key, old_size) in retained {
        if count <= 32 && size <= 1024 * 1024 {
            break;
        }
        evicted.push(old_key);
        count -= 1;
        size -= old_size;
    }
    evicted
}

#[cfg(test)]
mod tests {
    mod evicted_pending_evidence {
        use super::super::evicted_pending_evidence;

        const MIB: usize = 1024 * 1024;

        /// `count` stored rows of `size` bytes each, keyed in order.
        fn rows(count: usize, size: usize) -> Vec<(String, usize)> {
            (0..count)
                .map(|index| (format!("k{index:02}"), size))
                .collect()
        }

        #[test]
        fn an_empty_prefix() {
            assert_eq!(
                evicted_pending_evidence(Vec::new(), 10),
                Vec::<String>::new()
            );
        }

        #[test]
        fn thirty_one_stored_rows() {
            assert_eq!(
                evicted_pending_evidence(rows(31, 10), 10),
                Vec::<String>::new()
            );
        }

        #[test]
        fn thirty_two_stored_rows() {
            assert_eq!(evicted_pending_evidence(rows(32, 10), 10), vec!["k00"]);
        }

        #[test]
        fn thirty_four_stored_rows() {
            assert_eq!(
                evicted_pending_evidence(rows(34, 10), 10),
                vec!["k00", "k01", "k02"]
            );
        }

        #[test]
        fn exactly_one_mebibyte_with_the_incoming_row() {
            let stored = vec![("k00".to_string(), MIB / 2)];
            assert_eq!(
                evicted_pending_evidence(stored, MIB / 2),
                Vec::<String>::new()
            );
        }

        #[test]
        fn one_byte_over_a_mebibyte() {
            let stored = vec![("k00".to_string(), MIB / 2), ("k01".to_string(), 1)];
            assert_eq!(evicted_pending_evidence(stored, MIB / 2), vec!["k00"]);
        }

        #[test]
        fn an_incoming_row_that_needs_room_from_several() {
            assert_eq!(
                evicted_pending_evidence(rows(4, MIB / 4), MIB / 2),
                vec!["k00", "k01"]
            );
        }
    }
}
