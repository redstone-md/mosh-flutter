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
/// handles Back. [holdsBack] supplies the app's own answer, and either one
/// claims Back. Claiming too much is safe; Flutter leaves the app when
/// nothing pops.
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
    final window = WidgetsBinding.instance.lifecycleState;
    if (window != null && window != AppLifecycleState.detached) _report();
    return true;
  }

  void _report() {
    final navigator = _navigatorHandlesBack;
    if (navigator == null) return;
    SystemNavigator.setFrameworkHandlesBack(navigator || widget.holdsBack());
  }

  @override
  Widget build(BuildContext context) =>
      NotificationListener<NavigationNotification>(
          onNotification: _record, child: widget.child);
}
