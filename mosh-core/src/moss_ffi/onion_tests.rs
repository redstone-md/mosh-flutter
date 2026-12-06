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
fn every_node_pins_the_build_s_fast_relay_authority_and_only_a_valid_one() {
    let authority = "PFOVB6H2jbY/CGlxljQZTRyfvcQepzi+BpvY9FWOspI=";
    for refused in ["", "not base64", "AAAA"] {
        assert!(super::config::pin_fast_relay_authority(refused).is_err());
    }
    super::config::pin_fast_relay_authority(authority).unwrap();
    let shipped = shipped(&MossNodeConfig::default());
    assert_eq!(shipped["onion_fast_authority"], authority);

    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let runtime = Arc::new(MossFfiRuntime::load_default().unwrap());
    let config = MossNodeConfig {
        listen_port: dual_protocol_port(),
        ..MossNodeConfig::default()
    };
    let node = runtime
        .init_default_node("fast-authority", &config)
        .unwrap();
    node.start().unwrap();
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

#[test]
fn a_lone_node_opens_no_rendezvous_and_names_no_route() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let runtime = Arc::new(MossFfiRuntime::load_default().unwrap());
    let config = MossNodeConfig {
        listen_port: dual_protocol_port(),
        ..MossNodeConfig::default()
    };
    let node = runtime
        .init_default_node("onion-rendezvous", &config)
        .unwrap();
    node.start().unwrap();
    let timeout = std::time::Duration::from_millis(200);
    assert!(matches!(
        node.open_onion_rendezvous(None, false, timeout),
        Err(MossFfiError::Operation { .. })
    ));
    let route = "ab".repeat(32);
    assert!(node.onion_route_relays(&route).is_empty());
    assert!(node.send_onion(&route, b"packet").is_err());
}

// The owner took relay consent back after the node was born with it: a
// node that moves to a new network id is told so before it starts, so it
// never relays without consent.
#[test]
fn a_moved_node_starts_with_the_consent_given_last() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut runtime = MossFfiRuntime::load_default().unwrap();
    runtime.record_onion_relay();
    runtime.record_starts();
    let config = MossNodeConfig {
        listen_port: dual_protocol_port(),
        onion_relay: OnionRelay::consent(true, false).unwrap(),
        ..MossNodeConfig::default()
    };
    let node = Arc::new(runtime)
        .init_default_node("onion-relay-moved", &config)
        .unwrap();
    node.start().unwrap();
    node.set_onion_relay(OnionRelay::OFF).unwrap();
    take_native_steps();

    node.rotate_network_id();

    assert_eq!(
        take_native_steps(),
        [NativeStep::Relay(false), NativeStep::Start]
    );
}
