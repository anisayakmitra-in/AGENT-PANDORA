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
    colorSchemeSeed: const Color(0xFF3B82F6),
    scaffoldBackgroundColor: const Color(0xFF0B0C10),
    textSelectionTheme: TextSelectionThemeData(
      cursorColor: const Color(0xFF3B82F6),
      selectionColor: const Color(0xFF3B82F6).withValues(alpha: 0.28),
      selectionHandleColor: const Color(0xFF3B82F6),
    ),
    cardTheme: CardThemeData(
      elevation: 0,
      color: const Color(0xFF13161D),
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(14),
        side: BorderSide(
          color: Colors.white.withValues(alpha: 0.08),
        ),
      ),
    ),
  );

  static final ThemeData _lightTheme = ThemeData(
    useMaterial3: true,
    brightness: Brightness.light,
    colorSchemeSeed: const Color(0xFF2563EB),
    scaffoldBackgroundColor: const Color(0xFFF5F5F4),
    textSelectionTheme: TextSelectionThemeData(
      cursorColor: const Color(0xFF2563EB),
      selectionColor: const Color(0xFF2563EB).withValues(alpha: 0.20),
      selectionHandleColor: const Color(0xFF2563EB),
    ),
    cardTheme: CardThemeData(
      elevation: 0,
      color: const Color(0xFFFFFFFF),
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(14),
        side: BorderSide(
          color: Colors.black.withValues(alpha: 0.09),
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
        return ValueListenableBuilder<ThemeMode>(
          valueListenable: widget.viewModel.themeModeNotifier,
          builder: (context, themeMode, _) {
            return MaterialApp.router(
              routerConfig: _router,
              locale: locale ?? widget.locale,
              onGenerateTitle: (context) =>
                  AppLocalizations.of(context)!.appTitle,
              localizationsDelegates: const [
                AppLocalizations.delegate,
                ...GlobalMaterialLocalizations.delegates,
              ],
              supportedLocales: const [
                Locale('en'),
                Locale('bn'),
              ],
              theme: _lightTheme,
              darkTheme: _darkTheme,
              themeMode: themeMode,
            );
          },
        );
      },
    );
  }
}
