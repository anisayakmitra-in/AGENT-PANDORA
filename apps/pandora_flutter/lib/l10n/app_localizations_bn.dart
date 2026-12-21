// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'app_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Bengali Bangla (`bn`).
class AppLocalizationsBn extends AppLocalizations {
  AppLocalizationsBn([String locale = 'bn']) : super(locale);

  @override
  String get appTitle => 'প্যান্ডোরা ককপিট';

  @override
  String get navChat => 'চ্যাট';

  @override
  String get navWorkspace => 'ওয়ার্কস্পেস';

  @override
  String get navOverview => 'ওভারভিউ';

  @override
  String get navJepa => 'জেপা';

  @override
  String get navFactory => 'ফ্যাক্টরি';

  @override
  String get navPrivacy => 'মডেল ও গোপনীয়তা';

  @override
  String get refreshTooltip => 'লোকাল লুপব্যাক স্ন্যাপশট রিফ্রেশ করুন';

  @override
  String get kpiPanelsTitle => 'প্যানেল';

  @override
  String get kpiJepaSurpriseTitle => 'জেপা সারপ্রাইজ';

  @override
  String get kpiVicregLossTitle => 'VICReg লস';

  @override
  String get kpiContainmentTitle => 'হেলথ স্কোর';

  @override
  String get offlineBanner =>
      'লোকালহোস্ট লুপব্যাক পাওয়া যায়নি — প্যান্ডোরা ডেস্কটপ চালু আছে কিনা দেখুন।';

  @override
  String get retryAction => 'আবার চেষ্টা করুন';

  @override
  String get searchPanelsHint => 'প্যানেল খুঁজুন...';

  @override
  String get filterAll => 'সব';

  @override
  String get filterHealthy => 'সুস্থ';

  @override
  String get chatHeroTitle => 'প্যান্ডোরা AgentLoop-কে জিজ্ঞাসা করুন';

  @override
  String get chatHeroSubtitle =>
      'জিরো টেলিমেট্রিসহ লোকালহোস্ট 127.0.0.1:47120-এ যুক্ত।';

  @override
  String get chatInputHint => 'এই ওয়ার্কস্পেস সম্পর্কে প্রশ্ন লিখুন...';

  @override
  String get chatSend => 'পাঠান';

  @override
  String get workspaceUp => 'উপরে';

  @override
  String get workspaceEmpty => 'এই ডিরেক্টরিতে কোনো ফাইল নেই।';

  @override
  String get jepaSectionTitle => 'জেপা ল্যাটেন্ট ওয়ার্ল্ড মডেল';

  @override
  String get jepaSectionSubtitle =>
      'লোকাল লুপব্যাক থেকে রিয়েল-টাইম প্রেডিকশন সারপ্রাইজ এবং VICReg টেলিমেট্রি।';

  @override
  String get factorySectionTitle => 'সফটওয়্যার ফ্যাক্টরি পাইপলাইন';

  @override
  String get factorySectionSubtitle =>
      'লোকাল চেক, কোল্ড ডিফ রিভিউ এবং কেওস প্রোব চালান।';

  @override
  String get factoryRunExplore => 'এক্সপ্লোর';

  @override
  String get factoryRunReview => 'কোল্ড রিভিউ';

  @override
  String get factoryRunRatchet => 'র‍্যাচেট';

  @override
  String get factoryRunIcmScaffold => 'ICM স্ক্যাফোল্ড';

  @override
  String get factoryRunIcmValidate => 'ICM ওয়াক টেস্ট';

  @override
  String get factoryRunChaos => 'কেওস প্রোব';

  @override
  String get chatNewSession => '+ সেশন';

  @override
  String get fileSave => 'সেভ';

  @override
  String get gitReviewTitle => 'গিট রিভিউ ও কমিট';

  @override
  String get gitRefreshDiff => 'ডিফ রিফ্রেশ';

  @override
  String get gitCommitHint => 'রিভিউয়ের পর কমিট বার্তা...';

  @override
  String get gitCommitButton => 'অনুমোদন ও কমিট';

  @override
  String get providerTitle => 'মডেল ও প্রোভাইডার';

  @override
  String get providerModelLabel => 'মডেল আইডি';

  @override
  String get providerBaseUrlLabel => 'বেস URL';

  @override
  String get providerSaveButton => 'প্রোভাইডার সেভ করুন';

  @override
  String get providerSavedNotice => 'লোকাল রানটাইমে প্রোভাইডার আপডেট হয়েছে।';

  @override
  String get purgeTitle => 'জিরো-টেলিমেট্রি ও লোকাল ডেটা মুছুন';

  @override
  String get purgeDescription =>
      'প্যান্ডোরা কোনো টেলিমেট্রি সংগ্রহ করে না এবং কেবল 127.0.0.1 লুপব্যাক পড়ে। মুছে ফেললে সেশনের ইন-মেমরি ডেটা পরিষ্কার হবে।';

  @override
  String get purgeButton => 'লোকাল ডেটা মুছুন';

  @override
  String get purgeConfirmTitle => 'লোকাল ডেটা মুছে ফেলা নিশ্চিত করুন';

  @override
  String get purgeConfirmBody =>
      'এটি এই সেশনের ইন-মেমরি টেলিমেট্রি স্ন্যাপশট পরিষ্কার করবে। কোনো রিমোট ডেটা নেই।';

  @override
  String get purgeCancel => 'বাতিল';

  @override
  String get purgeConfirmAction => 'এখনই মুছুন';

  @override
  String get purgedNotice => 'লোকাল ইন-মেমরি টেলিমেট্রি পরিষ্কার করা হয়েছে।';

  @override
  String get legalSectionTitle => 'লাইসেন্স ও ডেটা সুরক্ষা';

  @override
  String get legalSectionBody =>
      'GPL-3.0-or-later লাইসেন্সে প্রকাশিত। কোনো থার্ড-পার্টি অ্যানালিটিক্স বা কুকি নেই, কেবল লুপব্যাক IPC।';

  @override
  String get panelDetailTitle => 'প্যানেল বিস্তারিত';

  @override
  String get noPanelsMatch => 'বর্তমান ফিল্টারে কোনো প্যানেল পাওয়া যায়নি।';
}
