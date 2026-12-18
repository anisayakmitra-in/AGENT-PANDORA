import 'dart:convert';

import 'package:http/http.dart' as http;

class CockpitHttpService {
  CockpitHttpService({
    http.Client? client,
    this.baseUrl = 'http://127.0.0.1:8787',
  }) : _client = client ?? http.Client();

  final http.Client _client;
  final String baseUrl;

  Future<Map<String, dynamic>> fetchSnapshotJson() async {
    final uri = Uri.parse('$baseUrl/api/snapshot');
    if (uri.host != '127.0.0.1' && uri.host != 'localhost') {
      throw StateError('Only loopback endpoints are permitted');
    }
    final response = await _client
        .get(uri)
        .timeout(const Duration(seconds: 4));
    if (response.statusCode != 200) {
      throw Exception('Cockpit HTTP ${response.statusCode}');
    }
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  void dispose() => _client.close();
}
