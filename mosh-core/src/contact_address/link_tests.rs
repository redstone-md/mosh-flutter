use super::super::keys::request_handle;
use super::*;

fn keys() -> AddressKeys {
    AddressKeys::derive(&[7; 32])
}

/// The installations of a linked account, as the roster names them.
fn installations() -> Vec<String> {
    vec!["laptop".to_string(), "phone".to_string()]
}

fn render(keys: &AddressKeys, name: &str) -> Result<String, String> {
    ContactLink::render(keys, name, &installations())
}

fn payload(link: &str) -> Vec<u8> {
    URL_SAFE_NO_PAD
        .decode(link.strip_prefix(PREFIX).unwrap())
        .unwrap()
}

/// A link whose payload is `bytes`, validly signed, so only the structural
/// checks can reject it.
fn signed(bytes: &[u8]) -> String {
    let keys = keys();
    encode(&keys, &Route::of(&keys.address_public()), bytes.to_vec())
}

fn header(keys: &AddressKeys) -> Vec<u8> {
    let mut bytes = vec![2, 0];
    bytes.extend(keys.address_public());
    bytes.extend(keys.seal_public);
    bytes.push(1);
    bytes.extend(keys.host_of("phone").verifying_key().to_bytes());
    bytes
}

#[test]
fn a_link_carries_the_address_keys_and_name_and_renders_identically_from_one_secret() {
    let keys = keys();
    let name = "Ж".repeat(64);
    let link = render(&keys, &name).unwrap();
    assert!(link.starts_with("mosh://contact/"));
    assert_eq!(link.len(), 490);
    assert_eq!(link, render(&AddressKeys::derive(&[7; 32]), &name).unwrap());
    let parsed = ContactLink::parse(&link).unwrap();
    assert_eq!(parsed.address_key, keys.address_public());
    assert_eq!(parsed.seal_key, keys.seal_public);
    assert_eq!(
        parsed.hosts,
        vec![
            keys.host_of("laptop").verifying_key().to_bytes(),
            keys.host_of("phone").verifying_key().to_bytes(),
        ]
    );
    assert_eq!(parsed.name, name);
    assert_eq!(parsed.route(), keys.route());
}

#[test]
fn a_long_name_is_cut_to_128_bytes_at_a_character_boundary() {
    let link = render(&keys(), &format!("a{}", "Ж".repeat(70))).unwrap();
    let name = ContactLink::parse(&link).unwrap().name;
    assert_eq!(name, format!("a{}", "Ж".repeat(63)));
    assert_eq!(name.len(), 127);
    assert!(render(&keys(), "").is_err());
}

#[test]
fn every_signed_byte_and_the_signature_are_authenticated() {
    let link = render(&keys(), "Аня").unwrap();
    let bytes = payload(&link);
    for index in 0..bytes.len() {
        let mut changed = bytes.clone();
        changed[index] ^= 1;
        let forged = format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(changed));
        assert!(ContactLink::parse(&forged).is_err(), "byte {index}");
    }
}

#[test]
fn a_link_signed_by_another_address_is_rejected() {
    let other = AddressKeys::derive(&[8; 32]);
    let mut bytes = header(&keys());
    bytes.extend([3, b'B', b'o', b'b']);
    let forged = encode(&other, &keys().route(), bytes);
    assert!(ContactLink::parse(&forged).is_err());
}

#[test]
fn malformed_fields_are_rejected_even_when_validly_signed() {
    let keys = keys();
    let valid = {
        let mut bytes = header(&keys);
        bytes.extend([3, b'B', b'o', b'b']);
        bytes
    };
    assert!(ContactLink::parse(&signed(&valid)).is_ok());
    let mut cases: Vec<Vec<u8>> = Vec::new();
    let mut version = valid.clone();
    version[0] = 1;
    cases.push(version);
    let mut no_host = valid.clone();
    no_host[66] = 0;
    cases.push(no_host);
    let mut hosts_past_end = valid.clone();
    hosts_past_end[66] = 2;
    cases.push(hosts_past_end);
    let mut flags = valid.clone();
    flags[1] = 0x80;
    cases.push(flags);
    let mut empty = header(&keys);
    empty.push(0);
    cases.push(empty);
    let mut too_long = header(&keys);
    too_long.push(129);
    too_long.extend([b'a'; 129]);
    cases.push(too_long);
    let mut past_end = header(&keys);
    past_end.extend([9, b'a']);
    cases.push(past_end);
    let mut not_utf8 = header(&keys);
    not_utf8.extend([2, 0xff, 0xfe]);
    cases.push(not_utf8);
    let mut trailing = valid.clone();
    trailing.push(0);
    cases.push(trailing);
    cases.push(valid[..40].to_vec());
    for (index, bytes) in cases.iter().enumerate() {
        assert!(ContactLink::parse(&signed(bytes)).is_err(), "case {index}");
    }
}

#[test]
fn noncanonical_encodings_queries_and_fragments_are_rejected() {
    let link = render(&keys(), "Аня!").unwrap();
    for suffix in ["?x=1", "#name", "/", "="] {
        assert!(ContactLink::parse(&format!("{link}{suffix}")).is_err());
    }
    // 235 payload bytes leave four unused bits in the last character.
    assert_eq!(payload(&link).len() % 3, 1);
    let mut trailing_bits = link.clone();
    let last = trailing_bits.pop().unwrap();
    let alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let index = alphabet.find(last).unwrap();
    trailing_bits.push(alphabet.as_bytes()[index ^ 1] as char);
    assert!(ContactLink::parse(&trailing_bits).is_err());
    assert!(ContactLink::parse(&link.replace("mosh://contact/", "mosh://invite/")).is_err());
    assert!(ContactLink::parse(&link.replace("mosh://contact/", "MOSH://contact/")).is_err());
}

/// HKDF-SHA256 of the address secret `[7; 32]` with info
/// `mosh-contact-wake-v1`, then mosh-wake's handle of it, both computed
/// outside Rust.
const WAKE_SECRET_OF_7: &str = "6N7qrC204ICBx53iYj1XBq_eJzdoDF7sHThvwEFKL30";
const WAKE_HANDLE_OF_7: &str = "jEbTIKVh5xsgwNRMTgXy5ca2haOAeevVzgraBefAPC0";

#[test]
fn a_link_carries_the_request_wake_handle_of_its_address_but_not_its_secret() {
    let keys = keys();
    let link = render(&keys, "Аня").unwrap();
    let parsed = ContactLink::parse(&link).unwrap();
    assert_eq!(
        parsed
            .wake_handle
            .map(|handle| URL_SAFE_NO_PAD.encode(handle)),
        Some(WAKE_HANDLE_OF_7.to_string())
    );
    assert_eq!(keys.wake_secret(), WAKE_SECRET_OF_7);
    assert!(!link.contains(WAKE_SECRET_OF_7));
    assert_eq!(payload(&link)[1], 1, "the wake flag");
}

// The vector mosh-wake's tests pin too (mosh-wake/test/requests.test.ts).
#[test]
fn the_request_handle_is_the_one_mosh_wake_derives_from_the_secret() {
    let secret = URL_SAFE_NO_PAD.encode(std::array::from_fn::<u8, 32, _>(|index| index as u8));
    assert_eq!(secret, "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8");
    assert_eq!(
        URL_SAFE_NO_PAD.encode(request_handle(&secret)),
        "J9VsDYAx-Euop8-PPeXQ0o4HgMFMopRIw__7rrxvXzo"
    );
}

#[test]
fn a_link_from_before_request_wakes_still_opens_without_a_handle() {
    let mut bytes = header(&keys());
    bytes.extend([3, b'B', b'o', b'b']);
    let parsed = ContactLink::parse(&signed(&bytes)).unwrap();
    assert_eq!(parsed.wake_handle, None);
    assert_eq!(parsed.name, "Bob");
}

#[test]
fn a_wake_flag_needs_its_handle_and_other_flags_stay_reserved() {
    let keys = keys();
    let mut missing = header(&keys);
    missing[1] = 1;
    missing.extend([3, b'B', b'o', b'b']);
    let mut unknown = header(&keys);
    unknown[1] = 3;
    unknown.extend([0; 32]);
    unknown.extend([3, b'B', b'o', b'b']);
    for bytes in [missing, unknown] {
        assert!(ContactLink::parse(&signed(&bytes)).is_err());
    }
}

#[test]
fn every_device_renders_the_same_link_naming_each_installation_once() {
    let keys = keys();
    let shuffled = ["phone", "laptop", "phone"].map(String::from);
    assert_eq!(
        ContactLink::render(&keys, "Аня", &shuffled).unwrap(),
        render(&keys, "Аня").unwrap()
    );
    let parsed = ContactLink::parse(&render(&keys, "Аня").unwrap()).unwrap();
    assert_eq!(parsed.hosts.len(), 2);
    let too_many: Vec<String> = (0..17).map(|index| index.to_string()).collect();
    assert!(ContactLink::render(&keys, "Аня", &too_many).is_err());
    assert!(ContactLink::render(&keys, "Аня", &[]).is_err());
}
