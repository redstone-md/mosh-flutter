//! The owner's relay consent on the way into a Moss node.
use super::config::shipping_config_json;
use super::*;
use crate::onion_relay::OnionRelay;

fn shipped(config: &MossNodeConfig) -> serde_json::Value {
    serde_json::from_str(&shipping_config_json(config)).unwrap()
}

#[test]
fn a_node_relays_only_with_consent() {
    let default = shipped(&MossNodeConfig::default());
    assert!(default.get("onion_relay").is_none());

    let consenting = shipped(&MossNodeConfig {
        onion_relay: OnionRelay::consent(true, false).unwrap(),
        ..MossNodeConfig::default()
    });
    assert_eq!(
        consenting["onion_relay"],
        serde_json::json!({"enabled": true})
    );
}

#[test]
fn a_relaying_node_starts_and_takes_a_change_of_mind() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let runtime = Arc::new(MossFfiRuntime::load_default().unwrap());
    let config = MossNodeConfig {
        listen_port: dual_protocol_port(),
        onion_relay: OnionRelay::consent(true, false).unwrap(),
        ..MossNodeConfig::default()
    };
    let node = runtime.init_default_node("onion-relay", &config).unwrap();
    node.start().unwrap();
    node.set_onion_relay(OnionRelay::OFF).unwrap();
    node.set_onion_relay(config.onion_relay).unwrap();
}

#[test]
fn a_library_without_onion_routes_says_so() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut legacy = MossFfiRuntime::load_default().unwrap();
    legacy.set_onion_relay = None;
    let node = Arc::new(legacy)
        .init_default_node(
            "onion-relay-legacy",
            &MossNodeConfig {
                listen_port: dual_protocol_port(),
                ..MossNodeConfig::default()
            },
        )
        .unwrap();
    assert!(matches!(
        node.set_onion_relay(OnionRelay::OFF),
        Err(MossFfiError::Symbol(_))
    ));
}
