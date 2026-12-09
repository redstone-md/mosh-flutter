import 'package:flutter/material.dart';

/// Shows [top] as a page over [base] on one Navigator, so leaving it is a
/// real page pop: the iOS edge swipe and the platform page transitions come
/// from the framework. [onPop] runs when the user pops [top] here; the owner
/// then drops [top] from its own state. Android system Back does not reach
/// this Navigator (go_router dispatches it), so the owner keeps a PopScope
/// for that path. Page storage (scroll offsets, open disclosures) outlives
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

  @override
  Widget build(BuildContext context) {
    final top = _popped ? null : widget.top;
    return Navigator(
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
  }
}
