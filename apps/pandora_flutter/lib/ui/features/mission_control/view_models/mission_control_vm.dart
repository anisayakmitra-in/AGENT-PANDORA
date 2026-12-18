import 'package:flutter/foundation.dart';

import '../../../../data/repositories/cockpit_repository.dart';
import '../../../../domain/models/cockpit_models.dart';

class MissionControlViewModel extends ChangeNotifier {
  MissionControlViewModel({required this.repository});

  final CockpitRepository repository;

  CockpitTelemetry? _telemetry;
  bool _loading = false;
  String? _error;
  bool _localDataPurged = false;

  CockpitTelemetry? get telemetry => _telemetry;
  bool get loading => _loading;
  String? get error => _error;
  bool get localDataPurged => _localDataPurged;

  Future<void> refresh() async {
    _loading = true;
    _error = null;
    notifyListeners();
    try {
      _telemetry = await repository.loadTelemetry();
    } catch (e) {
      _error = e.toString();
    } finally {
      _loading = false;
      notifyListeners();
    }
  }

  void markLocalDataPurged() {
    _telemetry = null;
    _localDataPurged = true;
    notifyListeners();
  }
}
