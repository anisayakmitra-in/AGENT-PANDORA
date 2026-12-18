// Copyright (c) 2026 AGENT-PANDORA Contributors
// Licensed under GPL-3.0-or-later

import 'dart:io';

import 'package:args/command_runner.dart';
import 'package:io/io.dart' show ExitCode;
import 'package:path/path.dart' as p;

/// Checks whether [candidate] resolves strictly inside [root] using
/// canonicalized `package:path` semantics.
bool isContainedInRoot(String root, String candidate) {
  final canonicalRoot = p.canonicalize(root);
  final canonicalCandidate = p.canonicalize(candidate);
  return canonicalRoot == canonicalCandidate ||
      p.isWithin(canonicalRoot, canonicalCandidate);
}

final class _VerifyPathCommand extends Command<int> {
  _VerifyPathCommand({required this.out, required this.err}) {
    argParser
      ..addOption('root', abbr: 'r', help: 'Workspace root.', mandatory: true)
      ..addOption(
        'target',
        abbr: 't',
        help: 'Candidate path to verify.',
        mandatory: true,
      );
  }

  final IOSink out;
  final IOSink err;

  @override
  String get name => 'verify-path';

  @override
  String get description =>
      'Verify that a candidate path stays contained inside workspace root.';

  @override
  Future<int> run() async {
    final results = argResults!;
    final root = results.option('root')!;
    final target = results.option('target')!;
    if (isContainedInRoot(root, target)) {
      out.writeln('OK: ${p.normalize(target)}');
      return ExitCode.success.code;
    }
    err.writeln('DENIED: ${p.normalize(target)} escapes ${p.normalize(root)}');
    return ExitCode.data.code;
  }
}

final class _StatusCommand extends Command<int> {
  _StatusCommand({required this.out});

  final IOSink out;

  @override
  String get name => 'status';

  @override
  String get description => 'Print local loopback cockpit configuration.';

  @override
  Future<int> run() async {
    out.writeln('Pandora Flutter Companion: loopback=127.0.0.1:47120 telemetry=0');
    return ExitCode.success.code;
  }
}

/// Runs the Pandora Flutter CLI and returns a POSIX exit code without calling
/// `exit()`.
Future<int> runCockpitCli(
  List<String> args, {
  IOSink? out,
  IOSink? err,
}) async {
  final stdoutSink = out ?? stdout;
  final stderrSink = err ?? stderr;
  final runner = CommandRunner<int>(
    'pandora_flutter_cli',
    'Local diagnostics CLI for Pandora Flutter Companion.',
  )
    ..addCommand(_StatusCommand(out: stdoutSink))
    ..addCommand(_VerifyPathCommand(out: stdoutSink, err: stderrSink));

  try {
    return (await runner.run(args)) ?? ExitCode.success.code;
  } on UsageException catch (e) {
    stderrSink
      ..writeln(e.message)
      ..writeln(e.usage);
    return ExitCode.usage.code;
  } on ArgumentError catch (e) {
    stderrSink.writeln(e.message);
    return ExitCode.usage.code;
  }
}
