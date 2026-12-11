import 'dart:convert' show utf8;
import 'dart:io' show InternetAddress, InternetAddressType;

import 'package:cryptography/dart.dart' show DartSha256;

/// Hex characters kept from the salted hash: enough to tell ids apart in one
/// report or one log, too few to brute-force back.
const int _hashHexLength = 8;

final RegExp _invite = RegExp(r'mosh://\S+');
final RegExp _multiaddr =
    RegExp(r'/(?:ip4|ip6|dns|dns4|dns6|dnsaddr)/[^\s,;"' "'" r')\]]+');
// Tor onion services, and Moss rendezvous `<mailbox>.<relay>.<key>` in hex.
final RegExp _onion = RegExp(
  r'\b(?:[a-z2-7]{16,56}\.onion'
  r'|[0-9a-f]{8,66}\.[0-9a-f]{8,66}\.[0-9a-f]{8,66})\b',
);
final RegExp _ipv4 = RegExp(r'\b\d{1,3}(?:\.\d{1,3}){3}\b');
// Candidates only; `InternetAddress.tryParse` decides, so a clock such as
// 12:34:56 survives.
final RegExp _ipv6Candidate =
    RegExp(r'[0-9A-Fa-f]*:[0-9A-Fa-f]*:[0-9A-Fa-f:.]*');
final RegExp _homeDir = RegExp(r'([\\/](?:Users|home)[\\/])[^\\/\s]+');
// Account and node ids (hex keys), UUIDs and libp2p peer ids.
final RegExp _id = RegExp(
  r'\b(?:[0-9a-fA-F]{16,}'
  r'|[0-9a-fA-F]{8}(?:-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}'
  r'|(?:12D3Koo|Qm)[1-9A-HJ-NP-Za-km-z]{30,})\b',
);
// Long base64 or base58 runs with a digit: keys, tokens and sealed blobs,
// not a path spelled out in words.
final RegExp _opaque = RegExp(r'(?=[A-Za-z+/_-]*\d)[A-Za-z0-9+/_-]{40,}={0,2}');

/// Rewrites what identifies a person, a device or a node in free text: each
/// address, onion, id or key becomes a label hashed with [salt], so the same
/// token gets the same label wherever it recurs under one salt. Invites go
/// whole and OS user names are cut out of paths.
class IdentifierScrubber {
  const IdentifierScrubber({required this.salt, this.hashAddresses = true});

  final String salt;

  /// Whether addresses and onions get a label each, as a log needs to follow
  /// one relay; crash reports pass false so the same failure at two
  /// addresses stays one issue.
  final bool hashAddresses;

  String scrub(String text) => text
      .replaceAll(_invite, '<invite>')
      .replaceAllMapped(_multiaddr, (m) => _address('addr', m[0]!))
      .replaceAllMapped(_onion, (m) => _address('onion', m[0]!))
      .replaceAllMapped(_ipv4, (m) => _address('ip', m[0]!))
      .replaceAllMapped(_ipv6Candidate, _maskIpv6)
      .replaceAllMapped(_homeDir, (m) => '${m[1]}<user>')
      .replaceAllMapped(_id, (m) => label('id', m[0]!))
      .replaceAllMapped(_opaque, (m) => label('key', m[0]!));

  /// `<kind:hash>` for [token].
  String label(String kind, String token) => '<$kind:${_hash(token)}>';

  String _address(String kind, String token) =>
      hashAddresses ? label(kind, token) : '<$kind>';

  String _maskIpv6(Match match) {
    final address = InternetAddress.tryParse(match[0]!);
    return address?.type == InternetAddressType.IPv6
        ? _address('ip', match[0]!)
        : match[0]!;
  }

  String _hash(String token) {
    final bytes =
        const DartSha256().hashSync(utf8.encode('$salt:$token')).bytes;
    return bytes
        .map((b) => b.toRadixString(16).padLeft(2, '0'))
        .join()
        .substring(0, _hashHexLength);
  }
}
