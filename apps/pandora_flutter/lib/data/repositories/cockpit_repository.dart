import '../../domain/models/cockpit_models.dart';
import '../services/cockpit_http_service.dart';

class CockpitRepository {
  CockpitRepository({required this.service});

  final CockpitHttpService service;

  Future<CockpitTelemetry> loadTelemetry() async {
    final json = await service.fetchSnapshotJson();
    return CockpitTelemetry.fromJson(json);
  }
}
