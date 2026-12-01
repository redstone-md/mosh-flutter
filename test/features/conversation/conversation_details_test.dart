// The details panel and the drawer around it share one test
// process; each case library keeps its own fixtures and setup.
import 'package:flutter_test/flutter_test.dart';

import 'conversation_details_cases.dart' as conversation_details;
import 'conversation_details_model_cases.dart' as conversation_details_model;
import 'conversation_details_panel_cases.dart' as conversation_details_panel;
import 'peer_status_drawer_cases.dart' as peer_status_drawer;

void main() {
  group('conversation_details', conversation_details.main);
  group('conversation_details_model', conversation_details_model.main);
  group('conversation_details_panel', conversation_details_panel.main);
  group('peer_status_drawer', peer_status_drawer.main);
}
