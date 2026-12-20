// Copyright (c) 2026 AGENT-PANDORA Contributors
// Licensed under GPL-3.0-or-later

import 'dart:io';

import 'package:hooks/hooks.dart';
import 'package:native_toolchain_c/native_toolchain_c.dart';

void main(List<String> args) async {
  await build(args, (input, output) async {
    try {
      final builder = CBuilder.library(
        name: 'pandora_ffi',
        assetName: 'package:pandora_flutter/src/native/pandora_native_io.dart',
        sources: ['third_party/pandora_ffi.c'],
      );
      await builder.run(input: input, output: output);
    } catch (e) {
      stderr.writeln(
        'pandora_flutter hook/build.dart: native C compiler unavailable ($e); '
        'using pure-Dart fallback.',
      );
    }
  });
}
