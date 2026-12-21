import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:material_ui/material_ui.dart' show GlobalMaterialLocalizations;
import 'package:intl/intl.dart' as intl;

import 'app_localizations_bn.dart';
import 'app_localizations_en.dart';

// ignore_for_file: type=lint

/// Callers can lookup localized strings with an instance of AppLocalizations
/// returned by `AppLocalizations.of(context)`.
///
/// Applications need to include `AppLocalizations.delegate()` in their app's
/// `localizationDelegates` list, and the locales they support in the app's
/// `supportedLocales` list. For example:
///
/// ```dart
/// import 'l10n/app_localizations.dart';
///
/// return MaterialApp(
///   localizationsDelegates: AppLocalizations.localizationsDelegates,
///   supportedLocales: AppLocalizations.supportedLocales,
///   home: MyApplicationHome(),
/// );
/// ```
///
/// ## Update pubspec.yaml
///
/// Please make sure to update your pubspec.yaml to include the following
/// packages:
///
/// ```yaml
/// dependencies:
///   # Internationalization support.
///   flutter_localizations:
///     sdk: flutter
///   intl: any # Use the pinned version from flutter_localizations
///
///   # Rest of dependencies
/// ```
///
/// ## iOS Applications
///
/// iOS applications define key application metadata, including supported
/// locales, in an Info.plist file that is built into the application bundle.
/// To configure the locales supported by your app, you’ll need to edit this
/// file.
///
/// First, open your project’s ios/Runner.xcworkspace Xcode workspace file.
/// Then, in the Project Navigator, open the Info.plist file under the Runner
/// project’s Runner folder.
///
/// Next, select the Information Property List item, select Add Item from the
/// Editor menu, then select Localizations from the pop-up menu.
///
/// Select and expand the newly-created Localizations item then, for each
/// locale your application supports, add a new item and select the locale
/// you wish to add from the pop-up menu in the Value field. This list should
/// be consistent with the languages listed in the AppLocalizations.supportedLocales
/// property.
abstract class AppLocalizations {
  AppLocalizations(String locale)
    : localeName = intl.Intl.canonicalizedLocale(locale.toString());

  final String localeName;

  static AppLocalizations? of(BuildContext context) {
    return Localizations.of<AppLocalizations>(context, AppLocalizations);
  }

  static const LocalizationsDelegate<AppLocalizations> delegate =
      _AppLocalizationsDelegate();

  /// A list of this localizations delegate along with the default localizations
  /// delegates.
  ///
  /// Returns a list of localizations delegates containing this delegate along with
  /// GlobalMaterialLocalizations.delegates.
  ///
  /// Additional delegates can be added by appending to this list in
  /// MaterialApp. This list does not have to be used at all if a custom list
  /// of delegates is preferred or required.
  static const List<LocalizationsDelegate<dynamic>> localizationsDelegates =
      <LocalizationsDelegate<dynamic>>[
        delegate,
        ...GlobalMaterialLocalizations.delegates,
      ];

  /// A list of this localizations delegate's supported locales.
  static const List<Locale> supportedLocales = <Locale>[
    Locale('bn'),
    Locale('en'),
  ];

  /// No description provided for @appTitle.
  ///
  /// In en, this message translates to:
  /// **'Pandora Cockpit'**
  String get appTitle;

  /// No description provided for @navChat.
  ///
  /// In en, this message translates to:
  /// **'Chat'**
  String get navChat;

  /// No description provided for @navWorkspace.
  ///
  /// In en, this message translates to:
  /// **'Workspace'**
  String get navWorkspace;

  /// No description provided for @navOverview.
  ///
  /// In en, this message translates to:
  /// **'Overview'**
  String get navOverview;

  /// No description provided for @navJepa.
  ///
  /// In en, this message translates to:
  /// **'JEPA'**
  String get navJepa;

  /// No description provided for @navFactory.
  ///
  /// In en, this message translates to:
  /// **'Factory'**
  String get navFactory;

  /// No description provided for @navPrivacy.
  ///
  /// In en, this message translates to:
  /// **'Models & Privacy'**
  String get navPrivacy;

  /// No description provided for @refreshTooltip.
  ///
  /// In en, this message translates to:
  /// **'Refresh local loopback snapshot'**
  String get refreshTooltip;

  /// No description provided for @kpiPanelsTitle.
  ///
  /// In en, this message translates to:
  /// **'Panels'**
  String get kpiPanelsTitle;

  /// No description provided for @kpiJepaSurpriseTitle.
  ///
  /// In en, this message translates to:
  /// **'JEPA Surprise'**
  String get kpiJepaSurpriseTitle;

  /// No description provided for @kpiVicregLossTitle.
  ///
  /// In en, this message translates to:
  /// **'VICReg Loss'**
  String get kpiVicregLossTitle;

  /// No description provided for @kpiContainmentTitle.
  ///
  /// In en, this message translates to:
  /// **'Health Score'**
  String get kpiContainmentTitle;

  /// No description provided for @offlineBanner.
  ///
  /// In en, this message translates to:
  /// **'Localhost loopback unreachable — verify Pandora Desktop is running.'**
  String get offlineBanner;

  /// No description provided for @retryAction.
  ///
  /// In en, this message translates to:
  /// **'Retry'**
  String get retryAction;

  /// No description provided for @searchPanelsHint.
  ///
  /// In en, this message translates to:
  /// **'Search panels...'**
  String get searchPanelsHint;

  /// No description provided for @filterAll.
  ///
  /// In en, this message translates to:
  /// **'All'**
  String get filterAll;

  /// No description provided for @filterHealthy.
  ///
  /// In en, this message translates to:
  /// **'Healthy'**
  String get filterHealthy;

  /// No description provided for @chatHeroTitle.
  ///
  /// In en, this message translates to:
  /// **'Ask Pandora AgentLoop'**
  String get chatHeroTitle;

  /// No description provided for @chatHeroSubtitle.
  ///
  /// In en, this message translates to:
  /// **'Connected over localhost 127.0.0.1:47120 with zero external telemetry.'**
  String get chatHeroSubtitle;

  /// No description provided for @chatInputHint.
  ///
  /// In en, this message translates to:
  /// **'Ask Pandora about this workspace...'**
  String get chatInputHint;

  /// No description provided for @chatSend.
  ///
  /// In en, this message translates to:
  /// **'Send'**
  String get chatSend;

  /// No description provided for @workspaceUp.
  ///
  /// In en, this message translates to:
  /// **'Up'**
  String get workspaceUp;

  /// No description provided for @workspaceEmpty.
  ///
  /// In en, this message translates to:
  /// **'No entries in this directory.'**
  String get workspaceEmpty;

  /// No description provided for @jepaSectionTitle.
  ///
  /// In en, this message translates to:
  /// **'JEPA Latent World Model'**
  String get jepaSectionTitle;

  /// No description provided for @jepaSectionSubtitle.
  ///
  /// In en, this message translates to:
  /// **'Real-time prediction surprise and VICReg regularization telemetry from local loopback.'**
  String get jepaSectionSubtitle;

  /// No description provided for @factorySectionTitle.
  ///
  /// In en, this message translates to:
  /// **'Software Factory Pipeline'**
  String get factorySectionTitle;

  /// No description provided for @factorySectionSubtitle.
  ///
  /// In en, this message translates to:
  /// **'Trigger deterministic local checks, cold diff reviews, and chaos probes.'**
  String get factorySectionSubtitle;

  /// No description provided for @factoryRunExplore.
  ///
  /// In en, this message translates to:
  /// **'Explore'**
  String get factoryRunExplore;

  /// No description provided for @factoryRunReview.
  ///
  /// In en, this message translates to:
  /// **'Cold Review'**
  String get factoryRunReview;

  /// No description provided for @factoryRunRatchet.
  ///
  /// In en, this message translates to:
  /// **'Ratchet'**
  String get factoryRunRatchet;

  /// No description provided for @factoryRunIcmScaffold.
  ///
  /// In en, this message translates to:
  /// **'ICM Scaffold'**
  String get factoryRunIcmScaffold;

  /// No description provided for @factoryRunIcmValidate.
  ///
  /// In en, this message translates to:
  /// **'ICM Walk Test'**
  String get factoryRunIcmValidate;

  /// No description provided for @factoryRunChaos.
  ///
  /// In en, this message translates to:
  /// **'Chaos Probe'**
  String get factoryRunChaos;

  /// No description provided for @chatNewSession.
  ///
  /// In en, this message translates to:
  /// **'+ Session'**
  String get chatNewSession;

  /// No description provided for @fileSave.
  ///
  /// In en, this message translates to:
  /// **'Save'**
  String get fileSave;

  /// No description provided for @gitReviewTitle.
  ///
  /// In en, this message translates to:
  /// **'Git Review & Commit'**
  String get gitReviewTitle;

  /// No description provided for @gitRefreshDiff.
  ///
  /// In en, this message translates to:
  /// **'Refresh Diff'**
  String get gitRefreshDiff;

  /// No description provided for @gitCommitHint.
  ///
  /// In en, this message translates to:
  /// **'Commit message after review...'**
  String get gitCommitHint;

  /// No description provided for @gitCommitButton.
  ///
  /// In en, this message translates to:
  /// **'Approve & Commit'**
  String get gitCommitButton;

  /// No description provided for @providerTitle.
  ///
  /// In en, this message translates to:
  /// **'Model & Provider'**
  String get providerTitle;

  /// No description provided for @providerModelLabel.
  ///
  /// In en, this message translates to:
  /// **'Model ID'**
  String get providerModelLabel;

  /// No description provided for @providerBaseUrlLabel.
  ///
  /// In en, this message translates to:
  /// **'Base URL'**
  String get providerBaseUrlLabel;

  /// No description provided for @providerSaveButton.
  ///
  /// In en, this message translates to:
  /// **'Save Provider'**
  String get providerSaveButton;

  /// No description provided for @providerSavedNotice.
  ///
  /// In en, this message translates to:
  /// **'Provider updated on local runtime.'**
  String get providerSavedNotice;

  /// No description provided for @purgeTitle.
  ///
  /// In en, this message translates to:
  /// **'Zero-Telemetry & Local Purge'**
  String get purgeTitle;

  /// No description provided for @purgeDescription.
  ///
  /// In en, this message translates to:
  /// **'Pandora collects zero telemetry and only reads loopback 127.0.0.1. Purging clears in-memory telemetry snapshots immediately.'**
  String get purgeDescription;

  /// No description provided for @purgeButton.
  ///
  /// In en, this message translates to:
  /// **'Purge Local Data'**
  String get purgeButton;

  /// No description provided for @purgeConfirmTitle.
  ///
  /// In en, this message translates to:
  /// **'Confirm Local Data Purge'**
  String get purgeConfirmTitle;

  /// No description provided for @purgeConfirmBody.
  ///
  /// In en, this message translates to:
  /// **'This clears the in-memory telemetry snapshot from this session. No remote data exists.'**
  String get purgeConfirmBody;

  /// No description provided for @purgeCancel.
  ///
  /// In en, this message translates to:
  /// **'Cancel'**
  String get purgeCancel;

  /// No description provided for @purgeConfirmAction.
  ///
  /// In en, this message translates to:
  /// **'Purge Now'**
  String get purgeConfirmAction;

  /// No description provided for @purgedNotice.
  ///
  /// In en, this message translates to:
  /// **'Local in-memory telemetry cleared.'**
  String get purgedNotice;

  /// No description provided for @legalSectionTitle.
  ///
  /// In en, this message translates to:
  /// **'License & Data Guarantees'**
  String get legalSectionTitle;

  /// No description provided for @legalSectionBody.
  ///
  /// In en, this message translates to:
  /// **'Licensed under GPL-3.0-or-later. Zero third-party analytics SDKs, zero cookies, and strict loopback-only IPC.'**
  String get legalSectionBody;

  /// No description provided for @panelDetailTitle.
  ///
  /// In en, this message translates to:
  /// **'Panel Details'**
  String get panelDetailTitle;

  /// No description provided for @noPanelsMatch.
  ///
  /// In en, this message translates to:
  /// **'No panels match the current filter.'**
  String get noPanelsMatch;
}

class _AppLocalizationsDelegate
    extends LocalizationsDelegate<AppLocalizations> {
  const _AppLocalizationsDelegate();

  @override
  Future<AppLocalizations> load(Locale locale) {
    return SynchronousFuture<AppLocalizations>(lookupAppLocalizations(locale));
  }

  @override
  bool isSupported(Locale locale) =>
      <String>['bn', 'en'].contains(locale.languageCode);

  @override
  bool shouldReload(_AppLocalizationsDelegate old) => false;
}

AppLocalizations lookupAppLocalizations(Locale locale) {
  // Lookup logic when only language code is specified.
  switch (locale.languageCode) {
    case 'bn':
      return AppLocalizationsBn();
    case 'en':
      return AppLocalizationsEn();
  }

  throw FlutterError(
    'AppLocalizations.delegate failed to load unsupported locale "$locale". This is likely '
    'an issue with the localizations generation tool. Please file an issue '
    'on GitHub with a reproducible sample app and the gen-l10n configuration '
    'that was used.',
  );
}
