import 'package:flutter/material.dart';

import 'data/repositories/cockpit_repository.dart';
import 'data/services/cockpit_http_service.dart';
import 'ui/features/mission_control/view_models/mission_control_vm.dart';
import 'ui/features/mission_control/views/mission_control_view.dart';

void main() {
  final service = CockpitHttpService();
  final repo = CockpitRepository(service: service);
  final vm = MissionControlViewModel(repository: repo);
  runApp(PandoraFlutterApp(viewModel: vm));
}

class PandoraFlutterApp extends StatelessWidget {
  const PandoraFlutterApp({super.key, required this.viewModel});

  final MissionControlViewModel viewModel;

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'AGENT-PANDORA Studio',
      themeMode: ThemeMode.dark,
      darkTheme: ThemeData(
        useMaterial3: true,
        colorSchemeSeed: const Color(0xFF3B82F6),
        brightness: Brightness.dark,
      ),
      home: MissionControlView(viewModel: viewModel),
    );
  }
}
