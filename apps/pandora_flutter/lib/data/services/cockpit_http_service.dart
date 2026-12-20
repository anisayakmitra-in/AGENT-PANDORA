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

  Map<String, String> _postHeaders() {
    final token = bearerToken ?? readLocalBridgeToken();
    return {
      'Content-Type': 'application/json',
      if (token != null && token.isNotEmpty) 'Authorization': 'Bearer $token',
    };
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
    final response = await _client
        .post(
          uri,
          headers: _postHeaders(),
          body: jsonEncode({'prompt': prompt}),
        )
        .timeout(const Duration(seconds: 45));
    if (response.statusCode != 200) {
      throw Exception('Chat HTTP ${response.statusCode}: ${response.body}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  Future<Map<String, dynamic>> runFactoryTask(String taskKind) async {
    final uri = _loopbackUri('/api/factory/run');
    final response = await _client
        .post(
          uri,
          headers: _postHeaders(),
          body: jsonEncode({'task_kind': taskKind}),
        )
        .timeout(const Duration(seconds: 30));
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
    final response = await _client
        .post(
          uri,
          headers: _postHeaders(),
          body: jsonEncode({
            'protocol': protocol,
            'model_id': modelId,
            'base_url': baseUrlInput,
            'api_key': apiKey,
          }),
        )
        .timeout(const Duration(seconds: 6));
    if (response.statusCode != 200) {
      throw Exception('Provider HTTP ${response.statusCode}: ${response.body}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  void dispose() => _client.close();
}
