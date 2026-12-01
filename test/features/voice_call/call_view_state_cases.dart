// How a session's call dialog becomes the call a view shows.
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/voice_call/call_dialog.dart';
import 'package:mosh/src/features/voice_call/call_view_state.dart';
import 'package:mosh/src/rust/private_dm_runtime/contracts.dart';

IncomingCallDialog _incoming(
        {bool answerPending = false, String peer = 'Alice'}) =>
    IncomingCallDialog(
        pending: PendingCall(
            callId: 'call', fromDevice: peer, answerPending: answerPending),
        peerName: peer);

/// The call [dialog] shows: its id, peer, phase and start.
(String, String, CallViewPhase, int)? _shown(CallDialog dialog,
    {String? peerOverride}) {
  final call = CallViewState.fromDialog('dm', dialog,
      fallback: 'Contact',
      muted: false,
      audioReady: false,
      busy: false,
      peerOverride: peerOverride);
  if (call == null) return null;
  return (call.callId, call.peer, call.phase, call.startedAtMs);
}

void main() {
  group('CallViewState', () {
    group('fromDialog', () {
      test('no call', () {
        expect(_shown(const NoCallDialog()), isNull);
      });

      test('a ringing call', () {
        expect(
            _shown(_incoming()), ('call', 'Alice', CallViewPhase.incoming, 0));
      });

      test('an answer waiting for confirmation', () {
        expect(_shown(_incoming(answerPending: true)),
            ('call', 'Alice', CallViewPhase.confirming, 0));
      });

      test('an outgoing call', () {
        expect(
            _shown(const OutgoingCallDialog(
                call: OutgoingCall(callId: 'call'), peerName: 'Alice')),
            ('call', 'Alice', CallViewPhase.outgoing, 0));
      });

      test('an active call', () {
        expect(
            _shown(ActiveCallDialog(
                active: ActiveCall(
                    callId: 'call',
                    direction: 'caller',
                    startedAtMs: BigInt.from(1000)),
                peerName: 'Alice')),
            ('call', 'Alice', CallViewPhase.active, 1000));
      });

      test('a peer without a name', () {
        expect(_shown(_incoming(peer: '')),
            ('call', 'Contact', CallViewPhase.incoming, 0));
      });

      test('a name the caller gives in place of the peer\'s', () {
        expect(_shown(_incoming(), peerOverride: 'Hidden'),
            ('call', 'Hidden', CallViewPhase.incoming, 0));
      });
    });
  });

  group('CallViewCommand', () {
    group('matchesCall', () {
      test('the call it was shown for', () {
        expect(
            _command(CallViewAction.accept).matchesCall('dm', 'call'), isTrue);
      });

      test('another session', () {
        expect(_command(CallViewAction.accept).matchesCall('other', 'call'),
            isFalse);
      });

      test('a call since replaced', () {
        expect(_command(CallViewAction.end).matchesCall('dm', 'replacement'),
            isFalse);
      });

      test('an end pressed on the call a merge replaced', () {
        expect(
            _command(CallViewAction.end)
                .matchesCall('dm', 'merged', supersededCallId: 'call'),
            isTrue);
      });

      test('an accept pressed on the call a merge replaced', () {
        expect(
            _command(CallViewAction.accept)
                .matchesCall('dm', 'merged', supersededCallId: 'call'),
            isFalse);
      });
    });

    group('appliesTo', () {
      final shown = _outgoing('call');

      test('a mute on the shown call', () {
        expect(_command(CallViewAction.mute).appliesTo(shown, busy: false),
            isTrue);
      });

      test('a mute while the call\'s control is busy', () {
        expect(_command(CallViewAction.mute).appliesTo(shown, busy: true),
            isFalse);
      });

      test('an end while the call\'s control is busy', () {
        expect(
            _command(CallViewAction.end).appliesTo(shown, busy: true), isTrue);
      });

      test('opening the conversation while the call\'s control is busy', () {
        expect(
            _command(CallViewAction.openConversation)
                .appliesTo(shown, busy: true),
            isTrue);
      });

      test('an end on a call since replaced', () {
        expect(
            _command(CallViewAction.end)
                .appliesTo(_outgoing('replacement'), busy: false),
            isFalse);
      });

      test('an end on the call a merge replaced', () {
        expect(
            _command(CallViewAction.end).appliesTo(
                _outgoing('merged', superseded: 'call'),
                busy: false),
            isTrue);
      });
    });
  });
}

/// A command pressed on the call 'call' of session 'dm'.
CallViewCommand _command(CallViewAction action) =>
    CallViewCommand(sessionId: 'dm', callId: 'call', action: action);

OutgoingCallDialog _outgoing(String id, {String? superseded}) =>
    OutgoingCallDialog(
        call: OutgoingCall(callId: id, supersededCallId: superseded),
        peerName: 'Alice');
