# Desktop titlebar

The main window has one integrated top bar on Windows, macOS and Linux. It is
present in conversations, settings, first-run setup and loading/error screens.

The bar has Mosh branding and the chat-list toggle in chat routes. When a
conversation is selected, its current state opens the existing connection
details. A channel says Broadcast without claiming a verified connection.
Settings, setup and empty selection have no conversation indicator. The chat
name remains in the chat header. Unavailable snapshots say unknown; a pending
diagnostics refresh disables its refresh button.

At narrow widths the product wordmark and status text yield before controls.
The logo and buttons remain on one row. The bar follows the Window title bar
card: it lies on the panel level, has a 40 logical-pixel minimum height and
grows with text scaling. The window buttons are drawn by Mosh from its own
icons in the theme's colours, 48 by 40 pixels each; close turns to the error
colour under the pointer and a maximized window offers Restore. Caption and
diagnostic controls have localized tooltips, accessible names and keyboard
actions.

The media viewer opens under the bar, so the window can still be moved,
minimized and closed while a file is open. A dialog's scrim covers the bar.

## Native behavior

- Windows keeps its resize frame and Alt+Space menu. Right-clicking blank
  titlebar space opens the system menu. The rendered maximize rectangle returns
  HTMAXBUTTON on the top-level HWND for Windows 11 Snap Layouts. Flutter's child
  view passes these hits through on the same UI thread. Caption buttons take
  precedence over the top resize strip. Region changes follow
  window layout and DPI; blank space drags and double-clicks maximize/restore.
- macOS keeps AppKit traffic lights and fullscreen actions. Branding reserves
  their actual horizontal space. Double-click honors the system's titlebar
  minimize/zoom/none preference.
- Linux follows GTK's `gtk-decoration-layout`, including runtime changes and
  left-hand controls. Blank space drags, double-clicks maximize/restore and
  right-click opens the window menu. The existing resize-area widget provides
  borders when the desktop removes server decorations.

No Rust API, storage format, transport or package dependency changes.

## Checks

Widget tests exercise the real app across routes, selected diagnostics and
setup/error states. Caption commands, keyboard access, focus/fullscreen events,
DPI changes and Linux preferences use the real window frame and controller
without mounting unrelated chat content; see the
[fixture audit](../Proposals/flutter-titlebar-test-cleanup.md).
The Windows build runs native hit-test regressions, including an unconfigured
title bar, resize routing and replacing caption geometry. Linux
debug builds and a real first-run render check the GTK runner integration.

The OS owns the Windows 11 Snap flyout and macOS traffic-light animation.
Their visual appearance still depends on the installed desktop version.
