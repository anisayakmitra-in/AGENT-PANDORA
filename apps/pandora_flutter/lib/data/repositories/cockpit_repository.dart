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

  Future<StudioStateSnapshot> selectSession(String sessionId) async {
    final json = await service.selectSession(sessionId);
    return StudioStateSnapshot.fromJson(json);
  }

  Future<String> readWorkspaceFile(String relPath) {
    return service.readWorkspaceFile(relPath);
  }

  Future<String> writeWorkspaceFile(String relPath, String content) {
    return service.writeWorkspaceFile(relPath, content);
  }

  Future<GitReviewSnapshot> getGitReview() async {
    final json = await service.getGitReview();
    return GitReviewSnapshot.fromJson(json);
  }

  Future<String> commitGitChanges(String message) {
    return service.commitGitChanges(message);
  }

  Future<List<Map<String, dynamic>>> loadAcpHarnesses() =>
      service.fetchAcpHarnesses();

  Future<List<Map<String, dynamic>>> loadHandoffs() =>
      service.fetchHandoffs();

  Future<Map<String, dynamic>> createHandoff(String toHarness, String goal) =>
      service.createHandoff(toHarness, goal);

  Future<List<Map<String, dynamic>>> loadPatchTransactions() =>
      service.fetchPatchTransactions();

  Future<Map<String, dynamic>> rollbackPatchTransaction(String txId) =>
      service.rollbackPatchTransaction(txId);

  Future<Map<String, dynamic>> inspectPatchTransaction(String txId) =>
      service.inspectPatchTransaction(txId);

  Future<Map<String, dynamic>> loadPanoptikonScan() =>
      service.fetchPanoptikonScan();

  Future<Map<String, dynamic>> loadPanoptikonPins() =>
      service.fetchPanoptikonPins();

  Future<Map<String, dynamic>> pinPanoptikonFile(String relPath) =>
      service.pinPanoptikonFile(relPath);

  Future<Map<String, dynamic>> loadPanoptikonLedger() =>
      service.fetchPanoptikonLedger();

  Future<List<Map<String, dynamic>>> loadDots() => service.fetchDots();

  Future<Map<String, dynamic>> pauseDot(String dotId) =>
      service.pauseDot(dotId);

  Future<Map<String, dynamic>> redirectDot(String dotId, String instruction) =>
      service.redirectDot(dotId, instruction);

  Future<Map<String, dynamic>> approveDotTakeover(String dotId) =>
      service.approveDotTakeover(dotId);

  Future<Map<String, dynamic>> spawnDot(String name, String goal) =>
      service.spawnDot(name, goal);

  Future<Map<String, dynamic>> resumeDot(String dotId) =>
      service.resumeDot(dotId);

  Future<Map<String, dynamic>> verifyDotLog(String dotId) =>
      service.verifyDotLog(dotId);

  Future<Map<String, dynamic>> toggleVerticalPlugin(
    String packId,
    bool enabled,
  ) => service.toggleVerticalPlugin(packId, enabled);

  Future<Map<String, dynamic>> checkBrowserUrl(String url) =>
      service.checkBrowserUrl(url);

  Future<List<Map<String, dynamic>>> loadVerticalPlugins() =>
      service.fetchVerticalPlugins();

  Future<Map<String, dynamic>> loadBrowserStatus() =>
      service.fetchBrowserStatus();

  Future<Map<String, dynamic>> loadReliabilityStatus() =>
      service.fetchReliabilityStatus();

  Future<Map<String, dynamic>> loadSanjayStatus() =>
      service.fetchSanjayStatus();

  Future<Map<String, dynamic>> loadPanoptikonStatus() =>
      service.fetchPanoptikonStatus();

  Future<Map<String, dynamic>> loadGorgonTrend() => service.fetchGorgonTrend();

  Future<Map<String, dynamic>> checkTxReadiness(String txId) =>
      service.fetchTxReadiness(txId);

  Future<Map<String, dynamic>> checkMolochPreflight(
    String proposedAction, {
    bool operatorConfirmed = false,
    bool checkpointReady = false,
  }) => service.checkMolochPreflight(
    proposedAction,
    operatorConfirmed: operatorConfirmed,
    checkpointReady: checkpointReady,
  );

  Future<Map<String, dynamic>> loadSanjayBus() => service.fetchSanjayBus();

  Future<Map<String, dynamic>> loadSanjayGovernance() =>
      service.fetchSanjayGovernance();

  Future<Map<String, dynamic>> loadPanoptikonPinsStatus() =>
      service.fetchPanoptikonPinsStatus();

  Future<Map<String, dynamic>> loadSanjayCommand() =>
      service.fetchSanjayCommand();

  Future<Map<String, dynamic>> loadSanjayResilience() =>
      service.fetchSanjayResilience();

  Future<Map<String, dynamic>> loadPanoptikonSummary() =>
      service.fetchPanoptikonSummary();

  Future<Map<String, dynamic>> loadPanoptikonLayers() =>
      service.fetchPanoptikonLayers();

  Future<Map<String, dynamic>> loadPanoptikonModules() =>
      service.fetchPanoptikonModules();

  Future<Map<String, dynamic>> loadSanjaySentinel() =>
      service.fetchSanjaySentinel();

  Future<Map<String, dynamic>> loadReliabilityThresholds() =>
      service.fetchReliabilityThresholds();

  Future<Map<String, dynamic>> loadSanjayParagon() =>
      service.fetchSanjayParagon();

  Future<Map<String, dynamic>> loadSanjayPafm({int impaired = 0}) =>
      service.fetchSanjayPafm(impaired: impaired);

  Future<Map<String, dynamic>> normalizeBabel(String text) =>
      service.normalizeBabel(text);
}
