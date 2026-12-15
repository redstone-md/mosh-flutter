//! Whatever the address is asked to do, and whichever of its writes the store
//! refuses, the address in memory is the one a restart would read: a write
//! that failed must not leave the running account ahead of, or behind, its
//! own storage. The commands are random and shrink to the shortest sequence
//! that breaks this.
use super::*;
use crate::test_temp_directory::TempDirectory;
use proptest::prelude::*;

const NAMES: [&str; 3] = ["Аня", "Анна", "Ann"];
const ACCOUNTS: [&str; 2] = ["first", "second"];
/// The row families of the address, as the store keys them.
const ROWS: [&str; 5] = ["state", "asked", "retired:", "past:", "wake-rotate:"];

#[derive(Debug, Clone)]
enum Command {
    Show {
        name: usize,
        account: usize,
    },
    Reset {
        has_requests: bool,
    },
    Bind {
        account: usize,
    },
    /// A linked device's sync brings back an address this run had before.
    Return {
        earlier: usize,
        has_requests: bool,
    },
    Hosted {
        has_requests: bool,
    },
    WakeRotated,
}

#[derive(Debug, Clone)]
enum Fault {
    None,
    /// Every write and delete of an address row fails.
    Table,
    /// Writes of the rows of one family fail inside their transaction.
    Rows(usize),
}

fn commands() -> impl Strategy<Value = Vec<(Command, Fault)>> {
    let command = prop_oneof![
        (0..NAMES.len(), 0..ACCOUNTS.len())
            .prop_map(|(name, account)| Command::Show { name, account }),
        any::<bool>().prop_map(|has_requests| Command::Reset { has_requests }),
        (0..ACCOUNTS.len()).prop_map(|account| Command::Bind { account }),
        (0..8usize, any::<bool>()).prop_map(|(earlier, has_requests)| Command::Return {
            earlier,
            has_requests
        }),
        any::<bool>().prop_map(|has_requests| Command::Hosted { has_requests }),
        Just(Command::WakeRotated),
    ];
    let fault = prop_oneof![
        3 => Just(Fault::None),
        1 => Just(Fault::Table),
        2 => (0..ROWS.len()).prop_map(Fault::Rows),
    ];
    prop::collection::vec((command, fault), 1..14)
}

/// Everything the address keeps, in memory or as a restart loads it.
#[derive(Debug, PartialEq)]
struct Kept {
    state: Option<AddressState>,
    asked: Option<String>,
    retired: Vec<(String, Retired)>,
    past: Vec<String>,
    rotations: Vec<String>,
}

fn kept(address: &Address) -> Kept {
    Kept {
        state: address.state.clone(),
        asked: address.asked.clone(),
        retired: address
            .generations
            .retired()
            .map(|(name, retired)| (name.clone(), retired.clone()))
            .collect(),
        past: address.generations.past().cloned().collect(),
        rotations: address
            .rotations
            .onto("current")
            .into_iter()
            .map(|rotation| rotation.from)
            .collect(),
    }
}

fn restarted(store: &Arc<Persistence>) -> Address {
    let mut address = Address::new(store.clone());
    for (key, row) in store.contact_address_rows().unwrap() {
        address.load(&key, &row).unwrap();
    }
    address
}

/// Runs `command`; its result does not matter here, only what it leaves.
fn run(address: &mut Address, command: &Command, seen: &[AddressState]) {
    match *command {
        Command::Show { name, account } => {
            let _ = address.show(NAMES[name], ACCOUNTS[account]);
        }
        Command::Reset { has_requests } => {
            let _ = address.reset(|_| has_requests);
        }
        Command::Bind { account } => {
            let _ = address.bind(ACCOUNTS[account]);
        }
        Command::Return {
            earlier,
            has_requests,
        } => {
            if let Some(state) = seen.get(earlier % seen.len().max(1)) {
                let _ = address.replace(state.clone(), |_| has_requests);
            }
        }
        Command::Hosted { has_requests } => {
            let _ = address.hosted(|_| has_requests);
        }
        Command::WakeRotated => {
            if let Some(rotation) = address.rotations.onto("current").first() {
                let _ = address.wake_rotated(&rotation.from);
            }
        }
    }
}

fn run_under(store: &Arc<Persistence>, fault: &Fault, step: impl FnOnce()) {
    match fault {
        Fault::None => step(),
        Fault::Table => {
            let _fault = store.refuse_contact_address_writes();
            step();
        }
        Fault::Rows(family) => {
            let _fault = store.refuse_contact_address_keys(ROWS[*family]);
            step();
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 512,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn the_address_in_memory_is_the_one_a_restart_reads(commands in commands()) {
        let directory = TempDirectory::new("mosh-address-crash");
        let store = Arc::new(
            Persistence::open_with_dek(&directory.path().join("history"), [5; 32]).unwrap(),
        );
        let mut address = Address::new(store.clone());
        let mut seen: Vec<AddressState> = Vec::new();
        for (step, (command, fault)) in commands.iter().enumerate() {
            run_under(&store, fault, || run(&mut address, command, &seen));
            prop_assert_eq!(
                kept(&address),
                kept(&restarted(&store)),
                "after step {} ({:?} under {:?}) memory and storage differ",
                step,
                command,
                fault
            );
            if let Some(state) = &address.state {
                if !seen.contains(state) {
                    seen.push(state.clone());
                }
            }
        }
    }
}
