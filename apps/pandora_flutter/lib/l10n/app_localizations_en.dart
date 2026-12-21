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
  String get navChat => 'Chat';

  @override
  String get navWorkspace => 'Workspace';

  @override
  String get navOverview => 'Overview';

  @override
  String get navJepa => 'JEPA';

  @override
  String get navFactory => 'Factory';

  @override
  String get navPrivacy => 'Models & Privacy';

  @override
  String get refreshTooltip => 'Refresh local loopback snapshot';

  @override
  String get kpiPanelsTitle => 'Panels';

  @override
  String get kpiJepaSurpriseTitle => 'JEPA Surprise';

  @override
  String get kpiVicregLossTitle => 'VICReg Loss';

  @override
  String get kpiContainmentTitle => 'Health Score';

  @override
  String get offlineBanner =>
      'Localhost loopback unreachable — verify Pandora Desktop is running.';

  @override
  String get retryAction => 'Retry';

  @override
  String get searchPanelsHint => 'Search panels...';

  @override
  String get filterAll => 'All';

  @override
  String get filterHealthy => 'Healthy';

  @override
  String get chatHeroTitle => 'Ask Pandora AgentLoop';

  @override
  String get chatHeroSubtitle =>
      'Connected over localhost 127.0.0.1:47120 with zero external telemetry.';

  @override
  String get chatInputHint => 'Ask Pandora about this workspace...';

  @override
  String get chatSend => 'Send';

  @override
  String get workspaceUp => 'Up';

  @override
  String get workspaceEmpty => 'No entries in this directory.';

  @override
  String get jepaSectionTitle => 'JEPA Latent World Model';

  @override
  String get jepaSectionSubtitle =>
      'Real-time prediction surprise and VICReg regularization telemetry from local loopback.';

  @override
  String get factorySectionTitle => 'Software Factory Pipeline';

  @override
  String get factorySectionSubtitle =>
      'Trigger deterministic local checks, cold diff reviews, and chaos probes.';

  @override
  String get factoryRunExplore => 'Explore';

  @override
  String get factoryRunReview => 'Cold Review';

  @override
  String get factoryRunRatchet => 'Ratchet';

  @override
  String get factoryRunIcmScaffold => 'ICM Scaffold';

  @override
  String get factoryRunIcmValidate => 'ICM Walk Test';

  @override
  String get factoryRunChaos => 'Chaos Probe';

  @override
  String get chatNewSession => '+ Session';

  @override
  String get fileSave => 'Save';

  @override
  String get gitReviewTitle => 'Git Review & Commit';

  @override
  String get gitRefreshDiff => 'Refresh Diff';

  @override
  String get gitCommitHint => 'Commit message after review...';

  @override
  String get gitCommitButton => 'Approve & Commit';

  @override
  String get providerTitle => 'Model & Provider';

  @override
  String get providerModelLabel => 'Model ID';

  @override
  String get providerBaseUrlLabel => 'Base URL';

  @override
  String get providerSaveButton => 'Save Provider';

  @override
  String get providerSavedNotice => 'Provider updated on local runtime.';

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
  String get legalSectionTitle => 'License & Data Guarantees';

  @override
  String get legalSectionBody =>
      'Licensed under GPL-3.0-or-later. Zero third-party analytics SDKs, zero cookies, and strict loopback-only IPC.';

  @override
  String get panelDetailTitle => 'Panel Details';

  @override
  String get noPanelsMatch => 'No panels match the current filter.';
}
