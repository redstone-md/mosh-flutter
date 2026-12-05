//! Lock order: conversation/device-link owner -> PLUS. PLUS never locks those owners.
use super::fast_tokens::FastToken;
use super::{PlusFrame, PlusRuntime, PlusSnapshot};
use crate::private_dm_runtime::transport::FastTokens;
use crate::{conversation::now_ms, persistence::Persistence};
use std::sync::{Arc, Mutex};

static OWNER: Mutex<Option<(String, PlusRuntime)>> = Mutex::new(None);

pub(crate) fn reconcile_roster(
    account: &str,
    writer: &str,
    roster: &str,
    initializer: &str,
    members: &[String],
) -> Result<(), String> {
    let mut guard = OWNER.lock().map_err(|_| "PLUS owner unavailable")?;
    let Some((key, owner)) = guard.as_mut() else {
        return Ok(());
    };
    if owner.issuer.mainnet_key_id.is_none() {
        return Ok(());
    }
    if owner.state.account_id != account {
        *owner = PlusRuntime::open_mainnet(owner.store.clone(), account.into(), key, writer)?;
    }
    owner.reconcile_plus_roster(roster, initializer, members)
}

pub(crate) fn with_sync<T>(
    account: &str,
    action: impl FnOnce(&mut PlusRuntime) -> Result<T, String>,
) -> Result<Option<T>, String> {
    let mut guard = OWNER.lock().map_err(|_| "PLUS owner unavailable")?;
    match guard.as_mut() {
        Some((_, owner))
            if owner.state.account_id == account && owner.issuer.mainnet_key_id.is_some() =>
        {
            action(owner).map(Some)
        }
        _ => Ok(None),
    }
}

pub(crate) fn configure(
    store: Arc<Persistence>,
    account: String,
    key: &str,
) -> Result<PlusSnapshot, String> {
    configure_mode(store, account, key, None)
}

pub(crate) fn configure_mode(
    store: Arc<Persistence>,
    account: String,
    key: &str,
    writer: Option<&str>,
) -> Result<PlusSnapshot, String> {
    let mut guard = OWNER.lock().map_err(|_| "PLUS owner unavailable")?;
    if let Some((existing, owner)) = guard.as_ref() {
        if existing != key || owner.issuer.mainnet_key_id.is_some() != writer.is_some() {
            return Err("PLUS issuer is already configured".into());
        }
        if owner.state.account_id == account {
            return Ok(owner.snapshot(now_ms()));
        }
    }
    let owner = match writer {
        Some(writer) => PlusRuntime::open_mainnet(store, account, key, writer)?,
        None => PlusRuntime::open(store, account, key)?,
    };
    let snapshot = owner.snapshot(now_ms());
    *guard = Some((key.into(), owner));
    Ok(snapshot)
}

pub(crate) fn with_owner<T>(
    account: &str,
    action: impl FnOnce(&mut PlusRuntime) -> Result<T, String>,
) -> Result<T, String> {
    let mut guard = OWNER.lock().map_err(|_| "PLUS owner unavailable")?;
    let (key, owner) = guard.as_mut().ok_or("PLUS issuer not configured")?;
    if owner.state.account_id != account {
        *owner = PlusRuntime::open_with_issuer(
            owner.store.clone(),
            account.into(),
            if owner.issuer.mainnet_key_id.is_some() {
                super::Issuer::mainnet(key)?
            } else {
                super::Issuer::new(key)?
            },
            &owner.writer,
        )?;
    }
    action(owner)
}

/// The device's fast-relay tokens as the call path draws them: those of
/// whichever account the PLUS runtime serves, none while it is closed.
pub(crate) struct DeviceFastTokens;

impl FastTokens for DeviceFastTokens {
    fn issuer(&self, count: usize) -> Option<[u8; 32]> {
        with_open(|owner| owner.fast_token_issuer(count)).flatten()
    }

    fn take(&self, count: usize) -> Option<Vec<FastToken>> {
        with_open(|owner| owner.take_fast_tokens(count)).flatten()
    }

    fn restore(&self, tokens: &[FastToken]) {
        with_open(|owner| owner.restore_fast_tokens(tokens));
    }
}

fn with_open<T>(action: impl FnOnce(&mut PlusRuntime) -> T) -> Option<T> {
    let mut guard = OWNER.lock().ok()?;
    guard.as_mut().map(|(_, owner)| action(owner))
}

pub(crate) fn frame(
    context: &str,
    peer: &str,
    author: &str,
    sign: impl FnOnce(&[u8]) -> Result<Vec<u8>, String>,
    now: u64,
) -> Result<Option<PlusFrame>, String> {
    let mut guard = OWNER.lock().map_err(|_| "PLUS owner unavailable")?;
    let Some((_, owner)) = guard.as_mut() else {
        return Ok(None);
    };
    owner.frame(context, peer, author, sign, now)
}

pub(crate) fn accept(
    frame: &PlusFrame,
    context: &str,
    author: &str,
    aliases: &[String],
    now: u64,
) -> Result<(), String> {
    let mut guard = OWNER.lock().map_err(|_| "PLUS owner unavailable")?;
    let Some((_, owner)) = guard.as_mut() else {
        return Ok(());
    };
    owner.accept_peer(frame, context, author, aliases, now)
}
