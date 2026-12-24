// Copyright (c) 2026 AGENT-PANDORA Contributors
// Licensed under GPL-3.0-or-later

import 'package:material_ui/material_ui.dart';

import 'data/repositories/cockpit_repository.dart';
import 'data/services/cockpit_http_service.dart';
import 'l10n/app_localizations.dart';
import 'routing/app_router.dart';
import 'ui/features/mission_control/view_models/mission_control_vm.dart';

void main() {
  final vm = MissionControlViewModel(
    repository: CockpitRepository(service: CockpitHttpService()),
  )..refresh();
  runApp(PandoraCockpitApp(viewModel: vm, ownsViewModel: true));
}

class PandoraCockpitApp extends StatefulWidget {
  const PandoraCockpitApp({
    super.key,
    required this.viewModel,
    this.locale,
    this.ownsViewModel = false,
  });

  final MissionControlViewModel viewModel;
  final Locale? locale;
  final bool ownsViewModel;

  @override
  State<PandoraCockpitApp> createState() => _PandoraCockpitAppState();
}

class _PandoraCockpitAppState extends State<PandoraCockpitApp> {
  static final ThemeData _darkTheme = ThemeData(
    useMaterial3: true,
    brightness: Brightness.dark,
    colorSchemeSeed: const Color(0xFF38BDF8),
    scaffoldBackgroundColor: const Color(0xFF0B0F17),
    textSelectionTheme: TextSelectionThemeData(
      cursorColor: const Color(0xFF38BDF8),
      selectionColor: const Color(0xFF38BDF8).withValues(alpha: 0.28),
      selectionHandleColor: const Color(0xFF38BDF8),
    ),
    cardTheme: CardThemeData(
      elevation: 2,
      shadowColor: Colors.black.withValues(alpha: 0.35),
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(16),
        side: BorderSide(
          color: Colors.white.withValues(alpha: 0.08),
        ),
      ),
    ),
  );

  late final _router = createAppRouter(widget.viewModel);

  @override
  void dispose() {
    _router.dispose();
    if (widget.ownsViewModel) {
      widget.viewModel.dispose();
    }
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return ValueListenableBuilder<Locale?>(
      valueListenable: widget.viewModel.localeNotifier,
      builder: (context, locale, _) {
        return MaterialApp.router(
          routerConfig: _router,
          locale: locale ?? widget.locale,
          onGenerateTitle: (context) => AppLocalizations.of(context)!.appTitle,
          localizationsDelegates: const [
            AppLocalizations.delegate,
            ...GlobalMaterialLocalizations.delegates,
          ],
          supportedLocales: const [
            Locale('en'),
            Locale('bn'),
          ],
          theme: _darkTheme,
        );
      },
    );
  }
}
