// Copyright (c) 2026 AGENT-PANDORA Contributors
// Licensed under GPL-3.0-or-later

import 'dart:io';

import 'package:path/path.dart' as p;

String? readLocalBridgeToken() {
  final env = Platform.environment;
  final fromEnv = env['PANDORA_BRIDGE_TOKEN']?.trim();
  if (fromEnv != null && fromEnv.isNotEmpty) return fromEnv;

  final baseDir = env['PANDORA_DATA_DIR']?.trim();
  String? tokenPath;
  if (baseDir != null && baseDir.isNotEmpty) {
    tokenPath = p.join(baseDir, 'bridge.token');
  } else if (Platform.isWindows) {
    final localAppData = env['LOCALAPPDATA']?.trim();
    if (localAppData != null && localAppData.isNotEmpty) {
      tokenPath = p.join(localAppData, 'Pandora', 'data', 'bridge.token');
    }
  } else {
    final home = env['HOME']?.trim();
    if (home != null && home.isNotEmpty) {
      tokenPath = p.join(home, '.local/share/pandora/bridge.token');
    }
  }
  if (tokenPath == null) return null;
  final file = File(tokenPath);
  if (!file.existsSync()) return null;
  final token = file.readAsStringSync().trim();
  return token.isEmpty ? null : token;
}
