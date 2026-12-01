import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/deeplink/join_link_gate.dart';

const _invite = 'mosh://invite?mesh=7x9v&session=drift-41#fp=91A4-D2C8-77B0';
const _other = 'mosh://invite?mesh=7x9v&session=other#fp=91A4';

JoinLinkGate _readyGate() => JoinLinkGate()..routerReady();

void main() {
  group('receive', () {
    test('a mosh link once the router is ready', () {
      final gate = _readyGate();
      expect(gate.receive(Uri.parse(_invite)), _invite);
    });

    test('a mosh link before the first frame', () {
      final gate = JoinLinkGate();
      expect(gate.receive(Uri.parse(_invite)), isNull);
    });

    test('an https link once the router is ready', () {
      final gate = _readyGate();
      expect(gate.receive(Uri.parse('https://example.com/invite')), isNull);
    });
  });

  group('routerReady', () {
    test('a mosh link held before the first frame', () {
      final gate = JoinLinkGate()..receive(Uri.parse(_invite));
      expect(gate.routerReady(), _invite);
    });

    test('an https link before the first frame', () {
      final gate = JoinLinkGate()
        ..receive(Uri.parse('https://example.com/invite'));
      expect(gate.routerReady(), isNull);
    });

    test('two mosh links before the first frame (the latest is kept)', () {
      final gate = JoinLinkGate()
        ..receive(Uri.parse(_other))
        ..receive(Uri.parse(_invite));
      expect(gate.routerReady(), _invite);
    });

    test('a second first frame after a replay', () {
      final gate = JoinLinkGate()
        ..receive(Uri.parse(_invite))
        ..routerReady();
      expect(gate.routerReady(), isNull);
    });
  });

  group('dropHeld', () {
    test('a held link', () {
      final gate = JoinLinkGate()
        ..receive(Uri.parse(_invite))
        ..dropHeld();
      expect(gate.routerReady(), isNull);
    });

    test('a ready router stays ready', () {
      final gate = _readyGate()..dropHeld();
      expect(gate.receive(Uri.parse(_invite)), _invite);
    });
  });

  group('reset', () {
    test('a ready router waits for its first frame again', () {
      final gate = _readyGate()..reset();
      expect(gate.receive(Uri.parse(_invite)), isNull);
    });

    test('a held link', () {
      final gate = JoinLinkGate()
        ..receive(Uri.parse(_invite))
        ..reset();
      expect(gate.routerReady(), isNull);
    });
  });
}
