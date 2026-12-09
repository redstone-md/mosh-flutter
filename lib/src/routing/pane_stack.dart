import 'package:flutter/material.dart';

/// Shows [top] as a page over [base] on one Navigator, so leaving it is a
/// real page pop: the iOS edge swipe and the platform page transitions come
/// from the framework. [onPop] runs when the user pops [top] here; the owner
/// then drops [top] from its own state. go_router sends system Back only to
/// its own Navigators: this one claims Back just for a route pushed over a
/// page (a licenses page, a sheet), and the owner keeps a PopScope for the
/// pages themselves. Page storage (scroll offsets, open disclosures) outlives
/// [top], as it did when both shared one route.
class PaneStack extends StatefulWidget {
  const PaneStack({
    super.key,
    required this.base,
    required this.top,
    required this.onPop,
  });

  final Widget base;

  /// The page over [base], or null when only [base] shows.
  final Widget? top;

  final VoidCallback onPop;

  @override
  State<PaneStack> createState() => _PaneStackState();
}

class _PaneStackState extends State<PaneStack> {
  static const _baseKey = ValueKey('base');
  static const _topKey = ValueKey('top');

  /// The user popped [PaneStack.top] and the owner has not dropped it yet.
  /// Keeps the page from being pushed again in between.
  bool _popped = false;
  final PageStorageBucket _storage = PageStorageBucket();
  final GlobalKey<NavigatorState> _navigator = GlobalKey();

  @override
  void didUpdateWidget(PaneStack oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.top == null) _popped = false;
  }

  void _removed(Page<Object?> page) {
    if (page.key != _topKey || widget.top == null || _popped) return;
    setState(() => _popped = true);
    widget.onPop();
  }

  /// Pops the topmost route when it is not one of the two pages. A dialog on
  /// the root Navigator sits above this one, so it goes first, via go_router.
  Future<bool> _popPushedRoute() async {
    final navigator = _navigator.currentState;
    if (navigator == null ||
        Navigator.of(context, rootNavigator: true).canPop()) {
      return false;
    }
    // Navigator exposes no top route; popUntil that stops at once reads it.
    Route<Object?>? topmost;
    navigator.popUntil((route) {
      topmost = route;
      return true;
    });
    if (topmost == null || topmost!.settings is Page) return false;
    return navigator.maybePop();
  }

  @override
  Widget build(BuildContext context) {
    final top = _popped ? null : widget.top;
    final navigator = Navigator(
      key: _navigator,
      pages: [
        MaterialPage(
            key: _baseKey,
            child: PageStorage(bucket: _storage, child: widget.base)),
        if (top != null)
          MaterialPage(
              key: _topKey, child: PageStorage(bucket: _storage, child: top)),
      ],
      onDidRemovePage: _removed,
    );
    if (Router.maybeOf(context)?.backButtonDispatcher == null) return navigator;
    return BackButtonListener(
        onBackButtonPressed: _popPushedRoute, child: navigator);
  }
}
