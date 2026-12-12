//! An always-online Mosh contact for people who test the app alone, such as
//! App Review: it takes every contact request, repeats every message and
//! answers every call. One installation per process, kept in `--data-dir`.

use std::path::PathBuf;
use std::thread::sleep;
use std::time::Duration;

use clap::Parser;
use mosh_core::api::contact_address::{accept_contact_request, list_contact_requests};
use mosh_core::api::conversation::{send, BridgeConversationKind, BridgeConversationRef};
use mosh_core::api::private_dm::list_sessions;
use mosh_core::contact_address::ContactRequestStatus;

mod calls;
mod echo;
mod identity;

/// How often the contact looks for new requests, messages and calls. The
/// runtime receives on its own thread in between.
const TICK: Duration = Duration::from_secs(1);

#[derive(Parser)]
#[command(name = "mosh-echo", about = "Always-online Mosh test contact")]
struct Args {
    /// Where the installation lives between runs.
    #[arg(long)]
    data_dir: PathBuf,
    /// The name people see for this contact.
    #[arg(long, default_value = "Mosh test contact")]
    name: String,
    /// A call is hung up after this many seconds.
    #[arg(long, default_value_t = 300)]
    longest_call_secs: u64,
}

fn main() {
    if let Err(error) = run(Args::parse()) {
        eprintln!("mosh-echo: {error}");
        std::process::exit(1);
    }
}

fn run(args: Args) -> Result<(), String> {
    identity::open(&args.data_dir)?;
    let link = identity::contact_link(&args.name)?;
    std::fs::write(args.data_dir.join("contact-link.txt"), format!("{link}\n"))
        .map_err(|error| format!("contact-link.txt: {error}"))?;
    println!("contact link: {link}");

    let longest = Duration::from_secs(args.longest_call_secs);
    let mut calls = calls::Calls::default();
    loop {
        // A failed step is reported and tried again on the next tick.
        if let Err(error) = step(&mut calls, longest) {
            eprintln!("mosh-echo: {error}");
        }
        sleep(TICK);
    }
}

/// Accepts what waits, answers what was written and moves calls on.
fn step(calls: &mut calls::Calls, longest: Duration) -> Result<(), String> {
    for request in list_contact_requests().map_err(|failure| failure.message)? {
        if request.incoming && request.status == ContactRequestStatus::Pending {
            accept_contact_request(request.request_id).map_err(|failure| failure.message)?;
            println!("accepted a request from {}", request.name);
        }
    }
    let chats = list_sessions()?.sessions;
    for chat in &chats {
        for reply in echo::replies(&chat.messages, &chat.display_name) {
            let chat_ref = BridgeConversationRef {
                kind: BridgeConversationKind::Dm,
                id: chat.session_id.clone(),
            };
            send(chat_ref, reply).map_err(|error| error.to_string())?;
        }
        calls.step(chat, longest)?;
    }
    calls.retain(&chats);
    Ok(())
}
