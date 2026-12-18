import 'package:flutter_test/flutter_test.dart';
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
      ],
    );
  }
}

void main() {
  testWidgets('renders Cockpit KPIs and switches to Privacy tab', (
    WidgetTester tester,
  ) async {
    final vm = MissionControlViewModel(repository: _FakeCockpitRepo());
    await tester.pumpWidget(PandoraFlutterApp(viewModel: vm));
    await tester.pumpAndSettle();

    expect(find.text('AGENT-PANDORA Studio'), findsOneWidget);
    expect(find.text('0.425'), findsOneWidget);
    expect(find.text('JEPA World Model'), findsOneWidget);

    await tester.tap(find.text('Privacy'));
    await tester.pumpAndSettle();

    expect(find.text('Zero Telemetry & Loopback-Only'), findsOneWidget);
    await tester.tap(find.text('Delete Local Data'));
    await tester.pumpAndSettle();
    expect(find.text('Delete local state?'), findsOneWidget);
    await tester.tap(find.text('Delete'));
    await tester.pumpAndSettle();
    expect(find.text('Local session data cleared.'), findsOneWidget);
  });
}
