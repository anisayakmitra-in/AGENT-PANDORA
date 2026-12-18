// Copyright (c) 2026 AGENT-PANDORA Contributors
// Licensed under GPL-3.0-or-later

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:pandora_flutter/data/repositories/cockpit_repository.dart';
import 'package:pandora_flutter/data/services/cockpit_http_service.dart';
import 'package:pandora_flutter/domain/models/cockpit_models.dart';
import 'package:pandora_flutter/main.dart';
import 'package:pandora_flutter/ui/features/mission_control/view_models/mission_control_vm.dart';

class _FakeCockpitRepo extends CockpitRepository {
  _FakeCockpitRepo() : super(service: CockpitHttpService());

  @override
  Future<CockpitTelemetry> loadTelemetry() async {
    return const CockpitTelemetry(
      panelCount: 12,
      healthyPanels: 12,
      jepaSurprise: 0.425,
      jepaVicregLoss: 0.0123,
      panels: [
        CockpitPanel(
          kind: 'JepaWorldModel',
          title: 'JEPA World Model',
          health: 'Healthy',
        ),
        CockpitPanel(
          kind: 'FactoryContainment',
          title: 'Factory Containment',
          health: 'Healthy',
        ),
      ],
    );
  }
}

void main() {
  testWidgets('renders KPIs, filters panels, navigates tabs, and confirms purge', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(1280, 800);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.resetPhysicalSize);

    final vm = MissionControlViewModel(repository: _FakeCockpitRepo());
    await vm.refresh();

    await tester.pumpWidget(PandoraCockpitApp(viewModel: vm));
    await tester.pumpAndSettle();

    expect(find.byType(NavigationRail), findsOneWidget);
    expect(find.text('12/12'), findsOneWidget);
    expect(find.text('0.425'), findsOneWidget);
    expect(find.text('JEPA World Model'), findsOneWidget);
    expect(find.text('Factory Containment'), findsOneWidget);

    await tester.enterText(
      find.byKey(const ValueKey('panel_search_field')),
      'Factory',
    );
    await tester.pumpAndSettle();
    expect(find.text('JEPA World Model'), findsNothing);
    expect(find.text('Factory Containment'), findsOneWidget);

    await tester.tap(find.text('JEPA'));
    await tester.pumpAndSettle();
    expect(find.text('JEPA Latent World Model'), findsOneWidget);

    await tester.tap(find.text('Factory'));
    await tester.pumpAndSettle();
    expect(find.text('Software Factory Pipeline'), findsOneWidget);

    await tester.tap(find.text('Privacy'));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('purge_button')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('confirm_purge_button')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('purged_notice')), findsOneWidget);
  });

  testWidgets('toggles EN/BN locale live and uses NavigationBar on mobile', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(400, 800);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.resetPhysicalSize);

    final vm = MissionControlViewModel(repository: _FakeCockpitRepo());
    await vm.refresh();

    await tester.pumpWidget(PandoraCockpitApp(viewModel: vm));
    await tester.pumpAndSettle();

    expect(find.byType(NavigationBar), findsOneWidget);
    expect(find.text('Pandora Cockpit'), findsOneWidget);

    await tester.tap(find.byKey(const ValueKey('locale_toggle')));
    await tester.pumpAndSettle();
    expect(find.text('প্যান্ডোরা ককপিট'), findsOneWidget);
  });
}
