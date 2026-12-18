// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'app_localizations.dart';

// ignore_for_file: type=lint

/// The translations for English (`en`).
class AppLocalizationsEn extends AppLocalizations {
  AppLocalizationsEn([String locale = 'en']) : super(locale);

  @override
  String get appTitle => 'Pandora Cockpit';

  @override
  String get navOverview => 'Overview';

  @override
  String get navJepa => 'JEPA';

  @override
  String get navFactory => 'Factory';

  @override
  String get navPrivacy => 'Privacy';

  @override
  String get refreshTooltip => 'Refresh local loopback snapshot';

  @override
  String get kpiPanelsTitle => 'Panels';

  @override
  String get kpiJepaSurpriseTitle => 'JEPA Surprise';

  @override
  String get kpiVicregLossTitle => 'VICReg Loss';

  @override
  String get offlineBanner =>
      'Localhost loopback unreachable — verify Pandora Desktop is running.';

  @override
  String get retryAction => 'Retry';

  @override
  String get purgeTitle => 'Zero-Telemetry & Local Purge';

  @override
  String get purgeDescription =>
      'Pandora collects zero telemetry and only reads loopback 127.0.0.1. Purging clears in-memory telemetry snapshots immediately.';

  @override
  String get purgeButton => 'Purge Local Data';

  @override
  String get purgeConfirmTitle => 'Confirm Local Data Purge';

  @override
  String get purgeConfirmBody =>
      'This clears the in-memory telemetry snapshot from this session. No remote data exists.';

  @override
  String get purgeCancel => 'Cancel';

  @override
  String get purgeConfirmAction => 'Purge Now';

  @override
  String get purgedNotice => 'Local in-memory telemetry cleared.';

  @override
  String get panelDetailTitle => 'Panel Details';
}
