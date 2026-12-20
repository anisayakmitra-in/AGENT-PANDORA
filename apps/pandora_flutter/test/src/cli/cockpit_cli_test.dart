// Copyright (c) 2026 AGENT-PANDORA Contributors
// Licensed under GPL-3.0-or-later

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:io/io.dart' show ExitCode;
import 'package:pandora_flutter/data/services/cockpit_http_service.dart';
import 'package:pandora_flutter/domain/models/cockpit_models.dart';
import 'package:pandora_flutter/src/cli/cockpit_cli.dart';
import 'package:pandora_flutter/src/native/pandora_native.dart';
import 'package:path/path.dart' as p;

void main() {
  group('isContainedInRoot', () {
    test('accepts nested paths and rejects parent traversal', () {
      final root = p.join(Directory.systemTemp.path, 'pandora_root');
      final inside = p.join(root, 'crates', 'pandora-core');
      final escaped = p.join(root, '..', 'outside');

      expect(isContainedInRoot(root, inside), isTrue);
      expect(isContainedInRoot(root, escaped), isFalse);
    });
  });

  group('runCockpitCli', () {
    test('status returns ExitCode.success', () async {
      final code = await runCockpitCli(['status']);
      expect(code, equals(ExitCode.success.code));
    });

    test('verify-path returns data error on traversal', () async {
      final root = p.join(Directory.systemTemp.path, 'pandora_root');
      final escaped = p.join(root, '..', 'escape');
      final code = await runCockpitCli([
        'verify-path',
        '--root',
        root,
        '--target',
        escaped,
      ]);
      expect(code, equals(ExitCode.data.code));
    });

    test('unknown command returns ExitCode.usage', () async {
      final code = await runCockpitCli(['unknown-cmd']);
      expect(code, equals(ExitCode.usage.code));
    });
  });

  group('CockpitTelemetry JSON serialization', () {
    test('parses valid snapshot JSON', () {
      final telemetry = CockpitTelemetry.fromJson({
        'panel_count': 12,
        'healthy_panels': 11,
        'jepa_surprise': 0.314,
        'jepa_vicreg_loss': 0.019,
        'panels': [
          {
            'kind': 'JepaWorldModel',
            'title': 'JEPA World Model',
            'health': 'Healthy',
          },
        ],
      });

      expect(telemetry.panelCount, equals(12));
      expect(telemetry.healthyPanels, equals(11));
      expect(telemetry.jepaSurprise, closeTo(0.314, 1e-6));
      expect(telemetry.panels.single.kind, equals('JepaWorldModel'));
    });
  });

  group('Native FFI math', () {
    test('computes JEPA surprise z and cockpit health score', () {
      expect(pandoraJepaSurpriseZ(0.85, 0.25), closeTo(3.4, 1e-6));
      expect(pandoraCockpitHealthScore(12, 12), closeTo(100.0, 1e-6));
      expect(pandoraCockpitHealthScore(6, 12), closeTo(50.0, 1e-6));
    });
  });

  group('CockpitHttpService loopback & auth', () {
    test('attaches Bearer token on POST and blocks non-loopback hosts', () async {
      String? capturedAuth;
      final client = MockClient((req) async {
        capturedAuth = req.headers['Authorization'];
        return http.Response(
          '{"run_id":1,"task_kind":"chaos_probe","status":"passed","checks_passed":true,"summary":"ok"}',
          200,
        );
      });

      final service = CockpitHttpService(
        client: client,
        bearerToken: 'test-token-123',
      );
      final res = await service.runFactoryTask('chaos_probe');
      expect(capturedAuth, equals('Bearer test-token-123'));
      expect(res['status'], equals('passed'));

      final remote = CockpitHttpService(
        client: client,
        baseUrl: 'https://example.com',
      );
      expect(remote.fetchSnapshotJson(), throwsStateError);
    });
  });
}
