// Copyright (c) 2026 AGENT-PANDORA Contributors
// Licensed under GPL-3.0-or-later

import 'dart:io';

import 'package:pandora_flutter/src/cli/cockpit_cli.dart';

Future<void> main(List<String> args) async {
  exitCode = await runCockpitCli(args);
}
