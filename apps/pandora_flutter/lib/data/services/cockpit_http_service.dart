// Copyright (c) 2026 AGENT-PANDORA Contributors
// Licensed under GPL-3.0-or-later

import 'dart:convert';

import 'package:http/http.dart' as http;

import 'bridge_token.dart';

class CockpitHttpService {
  CockpitHttpService({
    http.Client? client,
    this.baseUrl = 'http://127.0.0.1:47120',
    this.bearerToken,
  }) : _client = client ?? http.Client();

  final http.Client _client;
  final String baseUrl;
  final String? bearerToken;
  String? _cachedToken;

  Map<String, String> _postHeaders({bool refresh = false}) {
    if (bearerToken != null) {
      return {
        'Content-Type': 'application/json',
        if (bearerToken!.isNotEmpty) 'Authorization': 'Bearer $bearerToken',
      };
    }
    if (refresh || _cachedToken == null) {
      _cachedToken = readLocalBridgeToken();
    }
    final token = _cachedToken;
    return {
      'Content-Type': 'application/json',
      if (token != null && token.isNotEmpty) 'Authorization': 'Bearer $token',
    };
  }

  Future<http.Response> _postWithRetry(
    Uri uri, {
    required String body,
    required Duration timeout,
  }) async {
    var response = await _client
        .post(uri, headers: _postHeaders(), body: body)
        .timeout(timeout);
    if (response.statusCode == 401 && bearerToken == null) {
      response = await _client
          .post(uri, headers: _postHeaders(refresh: true), body: body)
          .timeout(timeout);
    }
    return response;
  }

  Uri _loopbackUri(String pathAndQuery) {
    final uri = Uri.parse('$baseUrl$pathAndQuery');
    if (uri.host != '127.0.0.1' && uri.host != 'localhost') {
      throw StateError('Only loopback endpoints are permitted');
    }
    return uri;
  }

  Future<Map<String, dynamic>> fetchStateJson() async {
    final uri = _loopbackUri('/api/state');
    final response = await _client.get(uri).timeout(const Duration(seconds: 4));
    if (response.statusCode != 200) {
      throw Exception('Studio HTTP ${response.statusCode}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> fetchSnapshotJson() async {
    final uri = _loopbackUri('/api/cockpit');
    final response = await _client.get(uri).timeout(const Duration(seconds: 4));
    if (response.statusCode != 200) {
      throw Exception('Cockpit HTTP ${response.statusCode}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<List<dynamic>> listWorkspace(String relPath) async {
    final encoded = Uri.encodeQueryComponent(relPath);
    final uri = _loopbackUri('/api/workspace/list?relPath=$encoded');
    final response = await _client.get(uri).timeout(const Duration(seconds: 4));
    if (response.statusCode != 200) {
      throw Exception('Workspace HTTP ${response.statusCode}');
    }
    return jsonDecode(response.body) as List<dynamic>;
  }

  Future<Map<String, dynamic>> sendChat(String prompt) async {
    final uri = _loopbackUri('/api/chat');
    final response = await _postWithRetry(
      uri,
      body: jsonEncode({'prompt': prompt}),
      timeout: const Duration(seconds: 45),
    );
    if (response.statusCode != 200) {
      throw Exception('Chat HTTP ${response.statusCode}: ${response.body}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> runFactoryTask(String taskKind) async {
    final uri = _loopbackUri('/api/factory/run');
    final response = await _postWithRetry(
      uri,
      body: jsonEncode({'task_kind': taskKind}),
      timeout: const Duration(seconds: 30),
    );
    if (response.statusCode != 200) {
      throw Exception('Factory HTTP ${response.statusCode}: ${response.body}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> configureProvider({
    required String protocol,
    required String modelId,
    required String baseUrlInput,
    required String apiKey,
  }) async {
    final uri = _loopbackUri('/api/provider');
    final response = await _postWithRetry(
      uri,
      body: jsonEncode({
        'protocol': protocol,
        'model_id': modelId,
        'base_url': baseUrlInput,
        'api_key': apiKey,
      }),
      timeout: const Duration(seconds: 6),
    );
    if (response.statusCode != 200) {
      throw Exception('Provider HTTP ${response.statusCode}: ${response.body}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> selectSession(String sessionId) async {
    final uri = _loopbackUri('/api/sessions');
    final response = await _postWithRetry(
      uri,
      body: jsonEncode({'session_id': sessionId}),
      timeout: const Duration(seconds: 6),
    );
    if (response.statusCode != 200) {
      throw Exception('Session HTTP ${response.statusCode}: ${response.body}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<String> readWorkspaceFile(String relPath) async {
    final encoded = Uri.encodeQueryComponent(relPath);
    final uri = _loopbackUri('/api/workspace/file?relPath=$encoded');
    final response = await _client.get(uri).timeout(const Duration(seconds: 4));
    if (response.statusCode != 200) {
      throw Exception('Read file HTTP ${response.statusCode}: ${response.body}');
    }
    final map = jsonDecode(response.body) as Map<String, dynamic>;
    return (map['content'] ?? '').toString();
  }

  Future<String> writeWorkspaceFile(String relPath, String content) async {
    final uri = _loopbackUri('/api/workspace/file');
    final response = await _postWithRetry(
      uri,
      body: jsonEncode({'rel_path': relPath, 'content': content}),
      timeout: const Duration(seconds: 6),
    );
    if (response.statusCode != 200) {
      throw Exception('Write file HTTP ${response.statusCode}: ${response.body}');
    }
    final map = jsonDecode(response.body) as Map<String, dynamic>;
    return (map['message'] ?? 'Saved').toString();
  }

  Future<Map<String, dynamic>> getGitReview() async {
    final uri = _loopbackUri('/api/git/review');
    final response = await _client.get(uri).timeout(const Duration(seconds: 6));
    if (response.statusCode != 200) {
      throw Exception('Git review HTTP ${response.statusCode}: ${response.body}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<String> commitGitChanges(String message) async {
    final uri = _loopbackUri('/api/git/commit');
    final response = await _postWithRetry(
      uri,
      body: jsonEncode({'message': message}),
      timeout: const Duration(seconds: 10),
    );
    if (response.statusCode != 200) {
      throw Exception('Git commit HTTP ${response.statusCode}: ${response.body}');
    }
    final map = jsonDecode(response.body) as Map<String, dynamic>;
    return (map['message'] ?? 'Committed').toString();
  }

  Future<List<Map<String, dynamic>>> fetchAcpHarnesses() async {
    final uri = _loopbackUri('/api/harnesses');
    final response = await _client.get(uri).timeout(const Duration(seconds: 6));
    if (response.statusCode != 200) {
      throw Exception('Harnesses HTTP ${response.statusCode}: ${response.body}');
    }
    final raw = jsonDecode(response.body) as List<dynamic>;
    return raw.whereType<Map<String, dynamic>>().toList(growable: false);
  }

  Future<List<Map<String, dynamic>>> fetchHandoffs() async {
    final uri = _loopbackUri('/api/handoffs');
    final response = await _client.get(uri).timeout(const Duration(seconds: 6));
    if (response.statusCode != 200) {
      throw Exception('Handoffs HTTP ${response.statusCode}: ${response.body}');
    }
    final raw = jsonDecode(response.body) as List<dynamic>;
    return raw.whereType<Map<String, dynamic>>().toList(growable: false);
  }

  Future<Map<String, dynamic>> createHandoff(
    String toHarness,
    String goal,
  ) async {
    final uri = _loopbackUri('/api/handoffs');
    final response = await _postWithRetry(
      uri,
      body: jsonEncode({'to_harness': toHarness, 'goal': goal}),
      timeout: const Duration(seconds: 8),
    );
    if (response.statusCode != 200) {
      throw Exception('Create handoff HTTP ${response.statusCode}: ${response.body}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<List<Map<String, dynamic>>> fetchPatchTransactions() async {
    final uri = _loopbackUri('/api/tx');
    final response = await _client.get(uri).timeout(const Duration(seconds: 6));
    if (response.statusCode != 200) {
      throw Exception('Patch tx HTTP ${response.statusCode}: ${response.body}');
    }
    final raw = jsonDecode(response.body) as List<dynamic>;
    return raw.whereType<Map<String, dynamic>>().toList(growable: false);
  }

  Future<Map<String, dynamic>> rollbackPatchTransaction(String txId) async {
    final uri = _loopbackUri('/api/tx/rollback');
    final response = await _postWithRetry(
      uri,
      body: jsonEncode({'tx_id': txId}),
      timeout: const Duration(seconds: 8),
    );
    if (response.statusCode != 200) {
      throw Exception('Rollback HTTP ${response.statusCode}: ${response.body}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> inspectPatchTransaction(String txId) async {
    final uri = _loopbackUri('/api/tx/inspect');
    final response = await _postWithRetry(
      uri,
      body: jsonEncode({'tx_id': txId}),
      timeout: const Duration(seconds: 6),
    );
    if (response.statusCode != 200) {
      throw Exception('Inspect tx HTTP ${response.statusCode}: ${response.body}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> fetchPanoptikonScan() async {
    final uri = _loopbackUri('/api/panoptikon/scan');
    final response = await _client.get(uri).timeout(const Duration(seconds: 10));
    if (response.statusCode != 200) {
      throw Exception('Panoptikon scan HTTP ${response.statusCode}: ${response.body}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> fetchPanoptikonPins() async {
    final uri = _loopbackUri('/api/panoptikon/pins');
    final response = await _client.get(uri).timeout(const Duration(seconds: 6));
    if (response.statusCode != 200) {
      throw Exception('Panoptikon pins HTTP ${response.statusCode}: ${response.body}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> pinPanoptikonFile(String relPath) async {
    final uri = _loopbackUri('/api/panoptikon/pins');
    final response = await _postWithRetry(
      uri,
      body: jsonEncode({'rel_path': relPath}),
      timeout: const Duration(seconds: 6),
    );
    if (response.statusCode != 200) {
      throw Exception('Pin file HTTP ${response.statusCode}: ${response.body}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> fetchPanoptikonLedger() async {
    final uri = _loopbackUri('/api/panoptikon/ledger');
    final response = await _client.get(uri).timeout(const Duration(seconds: 6));
    if (response.statusCode != 200) {
      throw Exception('Panoptikon ledger HTTP ${response.statusCode}: ${response.body}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<List<Map<String, dynamic>>> fetchDots() async {
    final uri = _loopbackUri('/api/dots');
    final response = await _client.get(uri).timeout(const Duration(seconds: 4));
    if (response.statusCode != 200) {
      throw Exception('Dots HTTP ${response.statusCode}');
    }
    final map = jsonDecode(response.body) as Map<String, dynamic>;
    final raw = map['dots'] as List<dynamic>? ?? const [];
    return raw.whereType<Map<String, dynamic>>().toList(growable: false);
  }

  Future<Map<String, dynamic>> pauseDot(
    String dotId, {
    String reason = 'flutter-cockpit pause',
  }) async {
    final uri = _loopbackUri('/api/dots/pause');
    final response = await _postWithRetry(
      uri,
      body: jsonEncode({'dot_id': dotId, 'reason': reason}),
      timeout: const Duration(seconds: 6),
    );
    if (response.statusCode != 200) {
      throw Exception('Dot pause HTTP ${response.statusCode}: ${response.body}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> redirectDot(
    String dotId,
    String instruction,
  ) async {
    final uri = _loopbackUri('/api/dots/redirect');
    final response = await _postWithRetry(
      uri,
      body: jsonEncode({'dot_id': dotId, 'instruction': instruction}),
      timeout: const Duration(seconds: 6),
    );
    if (response.statusCode != 200) {
      throw Exception(
        'Dot redirect HTTP ${response.statusCode}: ${response.body}',
      );
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> approveDotTakeover(String dotId) async {
    final uri = _loopbackUri('/api/dots/approve');
    final response = await _postWithRetry(
      uri,
      body: jsonEncode({'dot_id': dotId}),
      timeout: const Duration(seconds: 6),
    );
    if (response.statusCode != 200) {
      throw Exception(
        'Dot approve HTTP ${response.statusCode}: ${response.body}',
      );
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<List<Map<String, dynamic>>> fetchVerticalPlugins() async {
    final uri = _loopbackUri('/api/plugins/verticals');
    final response = await _client.get(uri).timeout(const Duration(seconds: 4));
    if (response.statusCode != 200) {
      throw Exception('Verticals HTTP ${response.statusCode}');
    }
    final map = jsonDecode(response.body) as Map<String, dynamic>;
    final raw = map['packs'] as List<dynamic>? ?? const [];
    return raw.whereType<Map<String, dynamic>>().toList(growable: false);
  }

  Future<Map<String, dynamic>> fetchBrowserStatus() async {
    final uri = _loopbackUri('/api/browser/status');
    final response = await _client.get(uri).timeout(const Duration(seconds: 4));
    if (response.statusCode != 200) {
      throw Exception('Browser HTTP ${response.statusCode}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> spawnDot(String name, String goal) async {
    final uri = _loopbackUri('/api/dots/spawn');
    final response = await _postWithRetry(
      uri,
      body: jsonEncode({'name': name.trim(), 'goal': goal.trim()}),
      timeout: const Duration(seconds: 6),
    );
    if (response.statusCode != 200) {
      throw Exception('Dot spawn HTTP ${response.statusCode}: ${response.body}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> resumeDot(String dotId) async {
    final uri = _loopbackUri('/api/dots/resume');
    final response = await _postWithRetry(
      uri,
      body: jsonEncode({'dot_id': dotId}),
      timeout: const Duration(seconds: 6),
    );
    if (response.statusCode != 200) {
      throw Exception(
        'Dot resume HTTP ${response.statusCode}: ${response.body}',
      );
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> verifyDotLog(String dotId) async {
    final uri = _loopbackUri('/api/dots/verify');
    final response = await _postWithRetry(
      uri,
      body: jsonEncode({'dot_id': dotId}),
      timeout: const Duration(seconds: 6),
    );
    if (response.statusCode != 200) {
      throw Exception(
        'Dot verify HTTP ${response.statusCode}: ${response.body}',
      );
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> toggleVerticalPlugin(
    String packId,
    bool enabled,
  ) async {
    final uri = _loopbackUri('/api/plugins/verticals/toggle');
    final response = await _postWithRetry(
      uri,
      body: jsonEncode({'pack_id': packId, 'enabled': enabled}),
      timeout: const Duration(seconds: 6),
    );
    if (response.statusCode != 200) {
      throw Exception(
        'Vertical toggle HTTP ${response.statusCode}: ${response.body}',
      );
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> checkBrowserUrl(String url) async {
    final uri = _loopbackUri('/api/browser/check-url');
    final response = await _postWithRetry(
      uri,
      body: jsonEncode({'url': url.trim()}),
      timeout: const Duration(seconds: 6),
    );
    if (response.statusCode != 200) {
      throw Exception(
        'Browser check HTTP ${response.statusCode}: ${response.body}',
      );
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> fetchReliabilityStatus() async {
    final uri = _loopbackUri('/api/reliability');
    final response = await _client.get(uri).timeout(const Duration(seconds: 4));
    if (response.statusCode != 200) {
      throw Exception('Reliability HTTP ${response.statusCode}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> fetchSanjayStatus() async {
    final uri = _loopbackUri('/api/sanjay/status');
    final response = await _client.get(uri).timeout(const Duration(seconds: 4));
    if (response.statusCode != 200) {
      throw Exception('Sanjay HTTP ${response.statusCode}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> fetchPanoptikonStatus() async {
    final uri = _loopbackUri('/api/panoptikon/status');
    final response = await _client.get(uri).timeout(const Duration(seconds: 4));
    if (response.statusCode != 200) {
      throw Exception('Panoptikon HTTP ${response.statusCode}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> fetchGorgonTrend() async {
    final uri = _loopbackUri('/api/panoptikon/gorgon');
    final response = await _client.get(uri).timeout(const Duration(seconds: 4));
    if (response.statusCode != 200) {
      throw Exception('Gorgon HTTP ${response.statusCode}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> fetchTxReadiness(String txId) async {
    final encoded = Uri.encodeQueryComponent(txId.trim());
    final uri = _loopbackUri('/api/tx/readiness?tx_id=$encoded');
    final response = await _client.get(uri).timeout(const Duration(seconds: 4));
    if (response.statusCode != 200 && response.statusCode != 404) {
      throw Exception('Tx readiness HTTP ${response.statusCode}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> checkMolochPreflight(
    String proposedAction, {
    bool operatorConfirmed = false,
    bool checkpointReady = false,
  }) async {
    final uri = _loopbackUri('/api/panoptikon/moloch-check');
    final response = await _postWithRetry(
      uri,
      body: jsonEncode({
        'proposed_action': proposedAction.trim(),
        'operator_confirmed': operatorConfirmed,
        'checkpoint_ready': checkpointReady,
      }),
      timeout: const Duration(seconds: 6),
    );
    if (response.statusCode != 200) {
      throw Exception('MOLOCH HTTP ${response.statusCode}: ${response.body}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> fetchSanjayBus() async {
    final uri = _loopbackUri('/api/sanjay/bus');
    final response = await _client.get(uri).timeout(const Duration(seconds: 4));
    if (response.statusCode != 200) {
      throw Exception('SANJAY Bus HTTP ${response.statusCode}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> fetchSanjayGovernance() async {
    final uri = _loopbackUri('/api/sanjay/governance');
    final response = await _client.get(uri).timeout(const Duration(seconds: 4));
    if (response.statusCode != 200) {
      throw Exception('SANJAY Governance HTTP ${response.statusCode}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> fetchPanoptikonPinsStatus() async {
    final uri = _loopbackUri('/api/panoptikon/pins');
    final response = await _client.get(uri).timeout(const Duration(seconds: 4));
    if (response.statusCode != 200) {
      throw Exception('Panoptikon Pins HTTP ${response.statusCode}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> fetchSanjayCommand() async {
    final uri = _loopbackUri('/api/sanjay/command');
    final response = await _client.get(uri).timeout(const Duration(seconds: 4));
    if (response.statusCode != 200) {
      throw Exception('SANJAY Command HTTP ${response.statusCode}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> fetchSanjayResilience() async {
    final uri = _loopbackUri('/api/sanjay/resilience');
    final response = await _client.get(uri).timeout(const Duration(seconds: 4));
    if (response.statusCode != 200) {
      throw Exception('SANJAY Resilience HTTP ${response.statusCode}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> fetchPanoptikonSummary() async {
    final uri = _loopbackUri('/api/panoptikon/summary');
    final response = await _client.get(uri).timeout(const Duration(seconds: 4));
    if (response.statusCode != 200) {
      throw Exception('Panoptikon Summary HTTP ${response.statusCode}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> fetchPanoptikonLayers() async {
    final uri = _loopbackUri('/api/panoptikon/layers');
    final response = await _client.get(uri).timeout(const Duration(seconds: 4));
    if (response.statusCode != 200) {
      throw Exception('Panoptikon Layers HTTP ${response.statusCode}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> fetchPanoptikonModules() async {
    final uri = _loopbackUri('/api/panoptikon/modules');
    final response = await _client.get(uri).timeout(const Duration(seconds: 4));
    if (response.statusCode != 200) {
      throw Exception('Panoptikon Modules HTTP ${response.statusCode}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> fetchSanjaySentinel() async {
    final uri = _loopbackUri('/api/sanjay/sentinel');
    final response = await _client.get(uri).timeout(const Duration(seconds: 4));
    if (response.statusCode != 200) {
      throw Exception('SANJAY Sentinel HTTP ${response.statusCode}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> fetchReliabilityThresholds() async {
    final uri = _loopbackUri('/api/reliability/thresholds');
    final response = await _client.get(uri).timeout(const Duration(seconds: 4));
    if (response.statusCode != 200) {
      throw Exception('Reliability Thresholds HTTP ${response.statusCode}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> fetchSanjayParagon() async {
    final uri = _loopbackUri('/api/sanjay/paragon');
    final response = await _client.get(uri).timeout(const Duration(seconds: 4));
    if (response.statusCode != 200) {
      throw Exception('SANJAY Paragon HTTP ${response.statusCode}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> fetchSanjayPafm({int impaired = 0}) async {
    final uri = _loopbackUri('/api/sanjay/pafm?impaired=$impaired');
    final response = await _client.get(uri).timeout(const Duration(seconds: 4));
    if (response.statusCode != 200) {
      throw Exception('PAFM HTTP ${response.statusCode}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> normalizeBabel(String text) async {
    final uri = _loopbackUri('/api/sanjay/babel');
    final response = await _postWithRetry(
      uri,
      body: jsonEncode({'text': text.trim()}),
      timeout: const Duration(seconds: 6),
    );
    if (response.statusCode != 200) {
      throw Exception('Babel HTTP ${response.statusCode}: ${response.body}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  void dispose() => _client.close();
}
