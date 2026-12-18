// Copyright (c) 2026 AGENT-PANDORA Contributors
// Licensed under GPL-3.0-or-later

import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:pandora_flutter/data/repositories/cockpit_repository.dart';
import 'package:pandora_flutter/data/services/cockpit_http_service.dart';
import 'package:pandora_flutter/main.dart';
import 'package:pandora_flutter/ui/features/mission_control/view_models/mission_control_vm.dart';

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  testWidgets('Cockpit shell mounts and opens Privacy tab', (tester) async {
    final vm = MissionControlViewModel(
      repository: CockpitRepository(service: CockpitHttpService()),
    );
    await tester.pumpWidget(PandoraCockpitApp(viewModel: vm));
    await tester.pumpAndSettle();

    expect(find.byKey(const ValueKey('kpi_panels')), findsOneWidget);
    await tester.tap(find.text('Privacy'));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('purge_button')), findsOneWidget);
  });
}
