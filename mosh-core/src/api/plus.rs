//! Durable PLUS state. Blinding secrets stay native; wallet keys stay in the wallet.
pub use crate::plus::{
    PlusCheckoutIntent, PlusOrder, PlusPaymentStatus, PlusPeerBadge, PlusRecoveryIssuance,
    PlusRecoverySession, PlusSeries, PlusSnapshot,
};
use crate::{conversation::now_ms, plus::global};

fn with_owner<T>(
    action: impl FnOnce(&mut crate::plus::PlusRuntime) -> Result<T, String>,
) -> Result<T, String> {
    super::device_link::with_runtime(|runtime| {
        let account = runtime.snapshot()?.user_id;
        Ok::<_, super::device_link::DeviceLinkError>(global::with_owner(&account, action))
    })
    .map_err(|_| "PLUS account unavailable")?
}

pub fn configure_issuer(public_key_b64: String) -> Result<PlusSnapshot, String> {
    let identity = super::device_link::snapshot().map_err(|_| "PLUS account unavailable")?;
    let resources = super::shared_runtime::ensure_shared_resources()?;
    let store = resources
        .persistence
        .ok_or("PLUS requires encrypted storage")?;
    global::configure(store, identity.user_id, &public_key_b64)
}

pub fn snapshot() -> Result<PlusSnapshot, String> {
    with_owner(|owner| Ok(owner.snapshot(now_ms())))
}

pub fn configure_mainnet_issuer(public_key_b64: String) -> Result<PlusSnapshot, String> {
    let identity = super::device_link::snapshot().map_err(|_| "PLUS account unavailable")?;
    let resources = super::shared_runtime::ensure_shared_resources()?;
    let store = resources
        .persistence
        .ok_or("PLUS requires encrypted storage")?;
    global::configure_mode(
        store,
        identity.user_id,
        &public_key_b64,
        Some(&identity.own_device_id),
    )
}

pub fn prepare_series() -> Result<PlusSeries, String> {
    with_owner(|owner| owner.prepare_series())
}

pub fn confirm_series_registered(id: String) -> Result<PlusSnapshot, String> {
    with_owner(|owner| {
        owner.confirm_series_registered(&id)?;
        Ok(owner.snapshot(now_ms()))
    })
}

pub fn prepare_checkout(asset: String) -> Result<PlusCheckoutIntent, String> {
    with_owner(|owner| owner.prepare_checkout(&asset))
}

pub fn bind_checkout_offer(offer_json: String) -> Result<PlusCheckoutIntent, String> {
    with_owner(|owner| owner.bind_checkout_offer(&offer_json))
}

pub fn cancel_checkout() -> Result<PlusSnapshot, String> {
    with_owner(|owner| {
        owner.cancel_checkout()?;
        Ok(owner.snapshot(now_ms()))
    })
}

pub fn save_schedule(id: String, reserved_until_ms: u64) -> Result<PlusSnapshot, String> {
    with_owner(|owner| {
        owner.save_schedule(&id, reserved_until_ms)?;
        Ok(owner.snapshot(now_ms()))
    })
}

pub fn prepare_recovery() -> Result<PlusRecoverySession, String> {
    with_owner(|owner| owner.prepare_recovery(now_ms()))
}

pub fn save_recovery_status(status_json: String) -> Result<PlusSnapshot, String> {
    with_owner(|owner| {
        owner.save_recovery_status(&status_json, now_ms())?;
        Ok(owner.snapshot(now_ms()))
    })
}

pub fn prepare_recovery_issuance(order_id: String) -> Result<PlusRecoveryIssuance, String> {
    with_owner(|owner| owner.prepare_recovery_issuance(&order_id))
}

pub fn prepare_order_issuance(order_id: String) -> Result<String, String> {
    with_owner(|owner| owner.prepare_order_issuance(&order_id))
}

pub fn complete_order_issuance(
    order_id: String,
    blind_signature_b64: String,
) -> Result<PlusSnapshot, String> {
    with_owner(|owner| {
        owner.complete_order_issuance(&order_id, &blind_signature_b64, now_ms())?;
        Ok(owner.snapshot(now_ms()))
    })
}

pub fn save_order(order_json: String) -> Result<PlusSnapshot, String> {
    with_owner(|owner| {
        owner.save_order(&order_json, now_ms())?;
        Ok(owner.snapshot(now_ms()))
    })
}

pub fn prepare_issuance() -> Result<String, String> {
    with_owner(|owner| owner.prepare_issuance())
}

pub fn complete_issuance(blind_signature_b64: String) -> Result<PlusSnapshot, String> {
    with_owner(|owner| {
        owner.complete_issuance(&blind_signature_b64, now_ms())?;
        Ok(owner.snapshot(now_ms()))
    })
}

/// A refill request for `count` fast-relay tokens (MOSH-180), as JSON the
/// app posts to the token issuer through Tor. `issuer_key_b64` is the
/// build's pinned token key.
pub fn prepare_fast_tokens(issuer_key_b64: String, count: u32) -> Result<String, String> {
    let resources = super::shared_runtime::ensure_shared_resources()?;
    let node = resources
        .shared_node
        .current()
        .ok_or("Moss is not running")?;
    let installation = node.account();
    with_owner(|owner| {
        let count = usize::try_from(count).unwrap_or(usize::MAX);
        owner.prepare_fast_tokens(&issuer_key_b64, count, installation.as_str(), now_ms())
    })
}

/// Keeps the tokens of the issuer's answer; answers how many the device
/// holds now.
pub fn complete_fast_tokens(issuer_key_b64: String, response_json: String) -> Result<u32, String> {
    with_owner(|owner| owner.complete_fast_tokens(&issuer_key_b64, &response_json))
        .map(|stock| u32::try_from(stock).unwrap_or(u32::MAX))
}

/// Pins the build's fast relay authority, base64 of its Ed25519 public key
/// (MOSH-180). Called at launch, before Moss starts: every node started
/// later trusts only relays that authority certified as fast.
pub fn pin_fast_relay_authority(key_b64: String) -> Result<(), String> {
    crate::moss_ffi::pin_fast_relay_authority(&key_b64)
}

/// How many unspent fast-relay tokens the device holds.
pub fn fast_token_stock() -> Result<u32, String> {
    with_owner(|owner| Ok(owner.fast_token_stock()))
        .map(|stock| u32::try_from(stock).unwrap_or(u32::MAX))
}

pub fn set_visible(visible: bool) -> Result<PlusSnapshot, String> {
    with_owner(|owner| {
        owner.set_visible(visible)?;
        Ok(owner.snapshot(now_ms()))
    })
}

#[cfg(test)]
#[path = "plus_tests.rs"]
mod tests;
