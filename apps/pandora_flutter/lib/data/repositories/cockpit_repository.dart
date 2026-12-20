// Copyright (c) 2026 AGENT-PANDORA Contributors
// Licensed under GPL-3.0-or-later

import '../../domain/models/cockpit_models.dart';
import '../services/cockpit_http_service.dart';

class CockpitRepository {
  CockpitRepository({required this.service});

  final CockpitHttpService service;

  Future<CockpitTelemetry> loadTelemetry() async {
    final json = await service.fetchSnapshotJson();
    return CockpitTelemetry.fromJson(json);
  }

  Future<StudioStateSnapshot> loadStudioState() async {
    final json = await service.fetchStateJson();
    return StudioStateSnapshot.fromJson(json);
  }

  Future<List<WorkspaceEntry>> listWorkspace(String relPath) async {
    final raw = await service.listWorkspace(relPath);
    return raw
        .whereType<Map<String, dynamic>>()
        .map(WorkspaceEntry.fromJson)
        .toList(growable: false);
  }

  Future<StudioStateSnapshot> sendChat(String prompt) async {
    final json = await service.sendChat(prompt);
    return StudioStateSnapshot.fromJson(json);
  }

  Future<FactoryRunRecord> runFactoryTask(String taskKind) async {
    final json = await service.runFactoryTask(taskKind);
    return FactoryRunRecord.fromJson(json);
  }

  Future<ProviderPublicInfo> configureProvider({
    required String protocol,
    required String modelId,
    required String baseUrl,
    required String apiKey,
  }) async {
    final json = await service.configureProvider(
      protocol: protocol,
      modelId: modelId,
      baseUrlInput: baseUrl,
      apiKey: apiKey,
    );
    return ProviderPublicInfo.fromJson(json);
  }
}
