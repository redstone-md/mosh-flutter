# Conversation redesign

The approved [wireframe](../Archive/chat-redesign-wireframe.html) guides the
Flutter chat list, messages and details for DMs, private groups and public channels.

## Implementation sequence

1. Build one recent list from existing per-kind snapshots, then add previews,
   local title/known-author search and kind filters.
2. Restyle the shared message row and composer while preserving selection,
   retry, attachment transfer, voice and call controls.
3. Share details content between a docked desktop column and the existing
   accessible modal. Verify responsive layouts and existing conversation flows.

## Behavior and ownership

- Enter submits and clears the current draft immediately, keeping focus on all
  platforms. Further text submissions remain available while native admission
  runs. A conversation-local FIFO preserves Enter order; native message rows
  retain their own queued/sent/delivered states. Refused admissions are retained
  separately for Retry, so a later success cannot erase an earlier failure.
  Completion never clears a newer draft, including an identical one. A refused
  send restores its text only if the empty draft has remained untouched. When
  the router reuses the chat screen for another conversation, each conversation
  keeps its own draft for as long as the screen stays mounted.

- `RailActivity` scans each history once. Text and attachments determine the
  latest activity; blank control/call events do not reorder chats. Dated activity
  precedes undated activity; chats without content are last. Equal times use the
  conversation key for stable order. Timestamps are local and localized.
- Invitations remain a separate section above recent chats. Existing organization
  actions remain below. Search and kind selection live in `SessionsScreen`;
  Riverpod still owns server snapshots. Ctrl+K (Cmd+K on macOS) focuses list search,
  returning to the list first on mobile.
- DM loading and errors stay inside the scrollable list with a retry action.
  Loaded groups, channels and invitations remain visible and filterable.
- On mobile, the chat is a page over the conversation list, also when a
  notification opens it directly. System Back and the iOS edge swipe return to
  the list; the draft waits for the next visit. With Android predictive back
  every new window is told that Mosh handles Back while a chat or settings
  page is open. Nested dialogs and message selection handle Back first and
  hold the swipe; Back from the list itself can leave the application.
  Narrow settings sections open as pages over the section list the same way.
- Desktop keeps list and chat together above 580px. The list grows from 268px to
  340px. At window widths of at least 1280px, details occupy a 320px third column
  and open initially. The header information button toggles them. Smaller windows
  use the existing focus-trapped overlay, including Escape and focus restoration;
  mobile keeps one navigation pane. An explicit details choice survives resizing
  and resets to the width's default when another conversation opens.
- Incoming bubbles are left aligned; outgoing bubbles are right aligned. Sender
  actions remain on incoming rows. Each dated message shows a time; adjacent
  messages across a local date boundary start a fresh sender block. DM delivery
  icons retain localized tooltips/semantics and real authenticated read status.
- Message search opens from the header: a button on the desktop, the chat
  menu on a phone, where the bar keeps only the call beside the menu so the
  name and status line fit. Closing it or changing conversations
  clears the query so a hidden search cannot suppress messages. The shared action menu exposes files,
  existing kind actions and the confirmed leave flow on desktop and mobile.
- Details consume the same snapshot as the chat, showing participants, files and
  expandable connection diagnostics. Public channels show their known authors,
  with no invented roster. Groups show actual roster identities when available; unresolved
  identities remain shortened identifiers. Existing diagnostics expand on demand.
- Shared files are deduplicated by attachment ID and reuse the message's File
  card (`FileCard`, `attachmentAction`) and controller callbacks for download, cancellation, retry and opening. Updating
  any conversation also refreshes its kind's list for current previews. Their
  icon backgrounds are 40px squares with centered glyphs.
- The public-channel and encrypted-group information notices can be closed.
  Each kind stays hidden across all conversations, app restarts, locale and copy
  changes on this installation. Stable marker files in the application data
  directory contain no conversation data. Dismissal hides the banner only after
  the marker is flushed; a failed save leaves it visible and reports the error.
  Hidden notices reserve no space or flash during loading. Visible notices have
  equal 14px margins above and below, with a separately accessible close button.

## Checks and limits

The follow-up [Chat visual consistency](chat-visual-consistency.md) records the
shared corner geometry, embedded attachment simplification and conversation
type cues requested after the first Windows evaluation.
The next [bubble/header polish](chat-message-header-polish.md) adds connected
sender-series corners, inline time where it fits, and the shared clickable
header identity with invitation actions in the menu.

Tests cover recency, filtering, known names, runtime protection, file actions,
details toggling and Escape, keyboard navigation, local date boundaries, bubble
alignment and existing send/leave/attachment behavior. Layout tests exercise all
three kinds at 390 and 1536px, with independent DM boundary cases at 320, 581
and 1280px. Desktop details checks share the existing per-kind header/rail
scenario rather than mounting the application again for each kind.
The [layout test audit](../Proposals/flutter-redesign-test-cleanup.md) records
the retained contracts and local timing measurements.

`chat_redesign_layout_test.dart` optionally exports screenshots with
`--dart-define=MOSH_REDESIGN_SCREENSHOTS=/tmp/mosh-redesign-preview`.
`MOSH_REDESIGN_FONT` can name a local font for inspection; CI uses its normal
test fonts. These exports are not build artifacts shipped with the app.

Existing orchestration methods in `ConversationScreen`, `ConversationScreenBody`,
`ConversationComposer` and `SessionsScreen` exceed the 50-line function limit;
their declarative widget trees and screen-owned lifecycle remain together.
The existing state types in `ConversationScreen`, `ConversationScreenBody` and
`ConversationComposer` also exceed 200 lines. Feature models,
presentation helpers, list aggregation and diagnostics are separate modules.

Native transport, Rust APIs, dependencies and persisted schemas are unchanged.
Physical Windows/Android runtime verification remains separate from widget tests.

## Verification results

- PR #39 follow-up: `gen-l10n` succeeds, analysis is clean, and the full Flutter
  suite passes (1008 tests, 5 existing native-library skips). The three stale UI
  checks now exercise row opening, conversation warnings and current link guidance.
  Added checks cover DM loading/error recovery and details reset across chats.
  Follow-up production changes have 34/34 covered lines and 8/8 covered branches.
  Notice persistence checks stub recorder creation/disposal and unmount the chat
  before restoring the plugin channel, keeping real file I/O independent of audio.
- `flutter analyze --no-pub`: no issues.
- `flutter test --no-pub --branch-coverage`: 986 passed, 5 skipped by existing
  native-library gates (four require Windows DLLs; one requires libmpv).
- Changed executable lines: 664/691 (96.1%); changed branches: 184/201 (91.5%).
  Counts intersect LCOV data with added/modified production Dart lines.
- Changed Dart files are formatted; `git diff --check` is clean.
- Desktop and mobile screenshots were inspected using the optional export.
- Physical Windows/Android transport, recording and playback were not exercised.

## Changed files

### `docs/`

- `Architecture.md`

### `docs/Features/`

- `chat-redesign.md`

### `lib/l10n/`

- `app_en.arb`
- `app_ru.arb`

### `lib/src/features/conversation/`

- `channel_screen.dart`
- `chat_header_menu.dart`
- `conversation_app_bar.dart`
- `conversation_composer.dart`
- `conversation_date_divider.dart`
- `conversation_details_model.dart`
- `conversation_details_panel.dart`
- `conversation_diagnostics_content.dart`
- `conversation_helpers.dart`
- `conversation_message_list_view.dart`
- `conversation_message_row.dart`
- `conversation_peer_status.dart`
- `conversation_screen.dart`
- `conversation_screen_body.dart`
- `conversation_search_row.dart`
- `conversation_sender_meta.dart`
- `conversation_shared_file.dart`
- `dm_screen_header.dart`
- `group_screen_header.dart`
- `peer_status_drawer.dart`

### `lib/src/features/sessions/`

- `rail_activity.dart`
- `rail_entry.dart`
- `rail_item.dart`
- `sessions_list_controls.dart`
- `sessions_rail_list.dart`
- `sessions_screen.dart`

### `lib/src/routing/`

- `mosh_shell.dart`

### `lib/src/state/`

- `conversation_providers.dart`

### `test/features/conversation/`

- `conversation_close_flow_cases.dart`: each kind's confirmed target dispatch,
  and on the screen the kinds share, the prompt and cancellation and the
  send-drain/refused-leave recovery. The ordering per kind is
  `conversation_leave_order_test.dart`; see also the earlier
  [test audit](../Proposals/flutter-close-flow-test-cleanup.md).
- `conversation_leave_prompt_cases.dart`: each kind's prompt wording, and no
  raw ids for an unnamed DM or group.
- `conversation_details_cases.dart`
- `conversation_filter_cases.dart`
- `conversation_grouping_cases.dart`
- `conversation_message_row_cases.dart`: also a queued text and a failed file.
- `conversation_peer_status_cases.dart`
- `delivery_ticks_read_test.dart`
- `dm_screen_mobile_breakpoint_cases.dart`

### `test/features/routing/`

- `chat_redesign_layout_test.dart`
- `mosh_shell_test.dart`

### `test/features/sessions/`

- `recent_chats_test.dart`

### `test/features/shared/`

- `conversation_action_error_test.dart`

### `test/state/`

- `conversation_refresh_test.dart` (group `conversation_providers`)

### `test/support/`

- `message_builders.dart`
