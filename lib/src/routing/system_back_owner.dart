import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

/// Tells the platform whether Back stays inside Mosh, and tells every window.
///
/// [WidgetsApp] forwards each [NavigationNotification] to the engine once and
/// drops it while no window is attached. Mosh's Android engine outlives
/// MainActivity, so a later window (a tapped notification, a relaunch) starts
/// with Back unclaimed and predictive Back closes the app from an open chat.
/// This widget takes over that forwarding and repeats the latest answer
/// whenever a window resumes. Mount it above the router.
///
/// The latest notification alone can be wrong: closing a dialog makes the
/// root Navigator report that it cannot pop, while a nested Navigator still
/// handles Back. [holdsBack] supplies the app's routing answer and a
/// [SystemBackClaim] a layer's own; any one claims Back. Claiming too much is
/// safe; Flutter leaves the app when nothing pops.
class SystemBackOwner extends StatefulWidget {
  const SystemBackOwner(
      {super.key, required this.holdsBack, required this.child});

  final bool Function() holdsBack;
  final Widget child;

  @override
  State<SystemBackOwner> createState() => _SystemBackOwnerState();
}

class _SystemBackOwnerState extends State<SystemBackOwner>
    with WidgetsBindingObserver {
  bool? _navigatorHandlesBack;
  final Set<State<SystemBackClaim>> _claims = {};

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) _report();
  }

  bool _record(NavigationNotification notification) {
    _navigatorHandlesBack = notification.canHandlePop;
    _reportToWindow();
    return true;
  }

  void _claim(State<SystemBackClaim> claim, bool holds) {
    final changed = holds ? _claims.add(claim) : _claims.remove(claim);
    if (changed) _reportToWindow();
  }

  void _reportToWindow() {
    final window = WidgetsBinding.instance.lifecycleState;
    if (window != null && window != AppLifecycleState.detached) _report();
  }

  void _report() {
    final navigator = _navigatorHandlesBack;
    if (navigator == null && _claims.isEmpty) return;
    SystemNavigator.setFrameworkHandlesBack(
        (navigator ?? false) || _claims.isNotEmpty || widget.holdsBack());
  }

  @override
  Widget build(BuildContext context) =>
      NotificationListener<NavigationNotification>(
          onNotification: _record, child: widget.child);
}

/// Holds Back inside Mosh while [holds] is true, for a layer that is no route
/// (the open call) and handles Back with a [BackButtonListener]. Without it,
/// predictive Back on the chat list would close the app under the call.
class SystemBackClaim extends StatefulWidget {
  const SystemBackClaim({super.key, required this.holds, required this.child});

  final bool holds;
  final Widget child;

  @override
  State<SystemBackClaim> createState() => _SystemBackClaimState();
}

class _SystemBackClaimState extends State<SystemBackClaim> {
  _SystemBackOwnerState? _owner;

  @override
  void initState() {
    super.initState();
    _owner = context.findAncestorStateOfType<_SystemBackOwnerState>();
    _owner?._claim(this, widget.holds);
  }

  @override
  void didUpdateWidget(SystemBackClaim oldWidget) {
    super.didUpdateWidget(oldWidget);
    _owner?._claim(this, widget.holds);
  }

  @override
  void dispose() {
    _owner?._claim(this, false);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}
