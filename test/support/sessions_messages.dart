// DM messages for the chat list's tests: what was said and when, a file
// sent without words, and a message deleted for everyone.
import 'package:mosh/src/rust/conversation/attachments.dart'
    show AttachmentDescriptor;
import 'package:mosh/src/rust/message_deletion/types.dart';
import 'package:mosh/src/rust/private_dm_runtime/contracts.dart';

import 'message_builders.dart';

/// A DM message [from] someone, sent at [at] when given.
ChatMessage said(String from, String body, [int? at]) => TestMessages.dm(
    fromDevice: from,
    body: body,
    sentAtMs: at == null ? null : BigInt.from(at));

/// An undated message of mine that is only the file `report.pdf`. Built
/// here rather than from the conversation fixtures, which load every chat
/// screen into a test of the list's logic.
ChatMessage sentReport() => TestMessages.dm(
    fromDevice: 'me',
    body: '',
    attachment: AttachmentDescriptor(
        attachmentId: 'report',
        contentHash: 'h-report',
        fileName: 'report.pdf',
        mime: 'application/pdf',
        totalSize: BigInt.from(1536)));

/// A message from Alice removed for everyone at [at], by an
/// [administrator] when one is named.
ChatMessage deletedMessage(int at, {String? administrator}) => ChatMessage(
    fromDevice: 'Alice',
    body: '',
    sentAtMs: BigInt.from(at),
    metadata: MessageMetadata(
        canDeleteForEveryone: false,
        localOnly: false,
        deletion: DeletionMarker(
            scope: DeleteScope.forEveryone,
            status: DeletionStatus.confirmed,
            administrator: administrator)));
