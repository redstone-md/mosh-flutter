import 'dart:async' show StreamController;
import 'package:mosh/src/rust/chat_names/types.dart';
import 'package:mosh/src/rust/native_call/types.dart' as native_media;

import 'package:mosh/src/gateway/bridge_facade.dart';
import 'package:mosh/src/rust/api/contact_address.dart'
    show ContactMeeting, ContactMeetingStatus, ContactOpenResult;
import 'package:mosh/src/rust/contact_address/snapshot.dart';
import 'package:mosh/src/rust/api/diagnostics.dart'
    show AppDiagnostics, AppLogLevel, MossLibraryInfo, NativeRuntimeStatus;
import 'package:mosh/src/rust/api/vpn.dart' show VpnDetection;
import 'package:mosh/src/rust/channel_runtime.dart' show JoinChannelRequest;
import 'package:mosh/src/rust/channel_runtime/types.dart'
    show ChannelListSnapshot, ChannelSnapshot;
import 'package:mosh/src/rust/network_inventory.dart' show NetworkInterfaceInfo;
import 'package:mosh/src/rust/org_runtime.dart'
    show JoinOrgRequest, OrgSnapshot;
import 'package:mosh/src/rust/private_dm_runtime/contracts.dart'
    show
        AcceptInviteRequest,
        CallStarted,
        InviteCreated,
        SessionListSnapshot,
        SessionSnapshot,
        StartSessionRequest;
import 'package:mosh/src/rust/private_group_runtime.dart'
    show
        CreateGroupRequest,
        GroupCreated,
        GroupListSnapshot,
        GroupSnapshot,
        JoinGroupRequest;
import 'package:mosh/src/rust/vpn_consent.dart' show VpnBypassConsent;
import 'package:mosh/src/rust/private_dm_runtime/transport/tor/status.dart';

import 'gateway_snapshots.dart';
import 'scripted_calls.dart';
import 'scripted_conversations.dart';

part 'scriptable_bridge_diagnostics.dart';
part 'scriptable_bridge_conversations.dart';
part 'scriptable_bridge_invitations.dart';
part 'scriptable_bridge_organizations.dart';
part 'scriptable_bridge_network.dart';
part 'scriptable_bridge_calls.dart';
part 'scriptable_bridge_native_calls.dart';
part 'scriptable_bridge_contact_address.dart';
part 'scriptable_bridge_anonymity.dart';

/// Every method on [BridgeFacade]. Tests name a method through this enum, so
/// a typo is a compile error instead of a call that is never scripted.
enum BridgeMethod {
  ensureContactAddress,
  contactAddressQr,
  contactMeeting,
  confirmContactMeeting,
  endContactMeeting,
  openContactAddress,
  sendContactRequestText,
  listContactRequests,
  dismissJoinedContactRequest,
  acceptContactRequest,
  deleteContactRequest,
  blockContactRequest,
  blockContactChat,
  resetContactAddress,
  hasContactAddress,
  personalNames,
  appDiagnostics,
  mossLibraryInfo,
  nativeRuntimeStatus,
  createInvite,
  createPendingInvite,
  listPendingInvites,
  replaceInvite,
  deletePendingInvite,
  openSession,
  acceptInvite,
  listSessions,
  readReceiptsEnabled,
  setReadReceiptsEnabled,
  crashReportingSalt,
  enableCrashReporting,
  disableCrashReporting,
  startEventCapture,
  stopEventCapture,
  reportStartupFailure,
  logFiles,
  detailedDiagnostics,
  setDetailedDiagnostics,
  writeAppLog,
  listChannels,
  listGroups,
  joinChannel,
  createGroup,
  joinGroup,
  sendChannelDmOffer,
  sendGroupDmOffer,
  joinOrg,
  leaveOrg,
  listOrgs,
  pollOrg,
  sendOrgDmOffer,
  acceptOrgDmOffer,
  dismissOrgDmOffer,
  createOrgGroup,
  acceptOrgGroupOffer,
  dismissOrgGroupOffer,
  orgGroupInviteMembers,
  listInterfaces,
  detectVpn,
  getBindInterface,
  vpnBypassBlocked,
  getVpnBypassConsent,
  setVpnBypassConsent,
  onionRelayEnabled,
  setOnionRelayEnabled,
  callStart,
  nativeCallPrepare,
  nativeCallChoices,
  nativeCallSnapshot,
  nativeCallDirectly,
  nativeCallShowVideoAt,
  nativeCallShowVideoIn,
  callAccept,
  callDecline,
  callEnd,
  torStatus,
  setTorAllowed,
  alwaysAnonymous,
  setAlwaysAnonymous,
  maxAnonymousCalls,
  setMaxAnonymousCalls,
  torBridges,
  setTorBridges,
  torBridgeTransports,
  setContactTrusted,
}

/// One recorded call to the bridge facade.
typedef BridgeCall = ScriptedCall<BridgeMethod>;

/// Record and script facade calls; share conversation state with the gateway fake.
class ScriptableBridge extends _ScriptableBridgeState
    with
        _BridgeDiagnostics,
        _BridgeConversations,
        _BridgeInvitations,
        _BridgeOrganizations,
        _BridgeNetwork,
        _BridgeCalls,
        _BridgeNativeCalls,
        _BridgeContactAddress,
        _BridgeAnonymity {
  ScriptableBridge({super.conversations});
}

abstract class _ScriptableBridgeState
    with ScriptedEngine<BridgeMethod>
    implements BridgeFacade {
  _ScriptableBridgeState({ScriptedConversations? conversations})
      : conversations = conversations ?? ScriptedConversations();

  /// The seeded conversations `listSessions`/`listChannels`/`listGroups`
  /// serve and the invite paths insert into. Share the gateway double's
  /// instance so both surfaces see one runtime's state.
  final ScriptedConversations conversations;

  final Map<String, OrgSnapshot> _orgs = {};

  InviteCreated? _invite;
  int _inviteRevision = 0;
  NativeRuntimeStatus? _nativeStatus;
  MossLibraryInfo? _mossLibraryInfo;
  List<NetworkInterfaceInfo> _interfaces = const [];
  VpnDetection? _vpnDetection;
  String? _bindInterface;
  bool _vpnBypassBlocked = false;
  VpnBypassConsent? _vpnConsent;
  bool _onionRelayEnabled = false;
  native_media.Snapshot? _nativeCallSnapshot;
  bool _readReceiptsEnabled = false;
  bool _detailedDiagnostics = false;
  String? _crashReportingSalt;
  List<String> _logFiles = const [];

  void seedSessions(Iterable<SessionSnapshot> seeded) =>
      conversations.seedSessions(seeded);

  void seedChannels(Iterable<ChannelSnapshot> seeded) =>
      conversations.seedChannels(seeded);

  void seedGroups(Iterable<GroupSnapshot> seeded) =>
      conversations.seedGroups(seeded);

  void seedOrgs(Iterable<OrgSnapshot> orgs) {
    _orgs
      ..clear()
      ..addEntries(orgs.map((o) => MapEntry(o.orgPubkey, o)));
  }

  void seedInvite(InviteCreated invite) => _invite = invite;

  void seedPendingInvites(Iterable<InviteCreated> invitations) {
    for (final invite in invitations) {
      conversations.pendingInvites[invite.sessionId] = invite;
      conversations.hiddenSessions.add(invite.sessionId);
      conversations.sessions[invite.sessionId] = fakeSession(
        sessionId: invite.sessionId,
        meshId: invite.meshId,
        displayName: '',
        role: 'inviter',
        inviteUri: invite.inviteUri,
        fingerprint: invite.fingerprint,
        inviteAvailable: true,
      );
    }
  }

  InviteCreated _createInvite(StartSessionRequest request) {
    final sessionId =
        _invite?.sessionId ?? 'fake-${conversations.sessions.length + 1}';
    final fingerprint = _invite?.fingerprint ?? fakeFingerprint(sessionId);
    final invite = _invite ??
        InviteCreated(
          inviteUri:
              'mosh://invite?mesh=fakemesh&session=$sessionId#fp=$fingerprint',
          sessionId: sessionId,
          meshId: 'fakemesh',
          fingerprint: fingerprint,
          listenAddress: '127.0.0.1:${request.listenPort}',
        );
    conversations.sessions[sessionId] = fakeSession(
      sessionId: sessionId,
      meshId: invite.meshId,
      displayName: request.displayName,
      role: 'inviter',
      inviteUri: invite.inviteUri,
      fingerprint: fingerprint,
      inviteAvailable: true,
    );
    return invite;
  }

  void seedNativeRuntimeStatus(NativeRuntimeStatus status) =>
      _nativeStatus = status;

  void seedMossLibraryInfo(MossLibraryInfo info) => _mossLibraryInfo = info;

  void seedInterfaces(List<NetworkInterfaceInfo> interfaces) =>
      _interfaces = interfaces;

  void seedVpnDetection(VpnDetection detection) => _vpnDetection = detection;

  void seedBindInterface(String? name) => _bindInterface = name;

  void seedVpnBypassBlocked(bool blocked) => _vpnBypassBlocked = blocked;

  void seedVpnConsent(VpnBypassConsent? consent) => _vpnConsent = consent;

  /// What `nativeCallSnapshot` answers unless a test scripts a response.
  void seedNativeCallSnapshot(native_media.Snapshot? snapshot) =>
      _nativeCallSnapshot = snapshot;

  void seedReadReceiptsEnabled(bool enabled) => _readReceiptsEnabled = enabled;

  void seedCrashReportingSalt(String? salt) => _crashReportingSalt = salt;

  /// The field log's files `logFiles` reports, freshest first.
  void seedLogFiles(List<String> paths) => _logFiles = paths;

  /// What `startEventCapture` streams; tests add Rust event JSON here.
  final StreamController<String> rustEvents = StreamController.broadcast();
}
