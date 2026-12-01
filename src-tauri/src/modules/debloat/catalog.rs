//! What the Debloat page can change, in plain words, and exactly how.
//!
//! Sources: Microsoft's Policy CSP pages (WindowsAI, Experience, Start),
//! Win11Debloat's registry files, and read-only checks on a Windows 11 Pro
//! 25H2 PC (2026-11-30). Rules this list follows:
//!   * Only settings with a known way back. Every value is backed up
//!     (value, type, or "not set") before it is written.
//!   * Policies that only Enterprise/Education honour are left out: they do
//!     nothing on Home or Pro (DisableWindowsConsumerFeatures, Spotlight
//!     policies, RemoveDefaultMicrosoftStorePackages and similar).
//!   * Nothing gamers rely on: Xbox services and apps, Game Bar, the Store,
//!     App Installer, Edge/WebView2 (FX itself draws through WebView2),
//!     XblGameSaveTask, the global background-apps policy.
//!   * Nothing that looks like tampering: hosts file, Defender, UCPD,
//!     Image File Execution Options, firewall blocks.
//!   * Per-user policies (HKCU\Software\Policies) need admin: only SYSTEM and
//!     Administrators can write there.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Hive {
    /// The signed-in user (HKCU; `HKEY_USERS\<SID>` from the admin helper).
    User,
    /// HKLM.
    Machine,
}

#[derive(Debug, Clone, Copy)]
pub enum Target {
    Dword(u32),
    Sz(&'static str),
    /// The value is deleted (undo puts it back).
    Delete,
}

#[derive(Debug, Clone, Copy)]
pub enum Act {
    Reg { hive: Hive, path: &'static str, name: &'static str, to: Target },
    /// Start type set to Disabled and the service stopped.
    Service(&'static str),
    /// Scheduled task disabled. Skipped when this Windows doesn't have it
    /// (feature updates rename tasks).
    Task(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Group {
    Ads,
    Privacy,
    Ai,
    Background,
}

pub struct Item {
    pub id: &'static str,
    pub group: Group,
    pub title: &'static str,
    /// What FX turns off.
    pub what: &'static str,
    /// What the user will notice afterwards.
    pub notice: &'static str,
    /// What might stop working, if anything.
    pub breaks: Option<&'static str>,
    /// Hidden below this Windows build (22000 = Windows 11).
    pub min_build: u32,
    /// Undo gives back exactly what was there.
    pub lossless: bool,
    pub note: Option<&'static str>,
    pub acts: &'static [Act],
}

impl Item {
    /// Needs a Windows permission prompt: anything outside the user's own
    /// writable settings.
    pub fn admin(&self) -> bool {
        self.acts.iter().any(|a| match a {
            Act::Reg { hive: Hive::Machine, .. } => true,
            Act::Reg { hive: Hive::User, path, .. } => is_policy_path(path),
            Act::Service(_) | Act::Task(_) => true,
        })
    }

    /// Writes a policy, which Windows Home may ignore.
    pub fn policy(&self) -> bool {
        self.acts.iter().any(|a| matches!(a, Act::Reg { path, .. } if is_policy_path(path)))
    }
}

/// User policy keys are read-only for the user.
pub fn is_policy_path(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    p.starts_with(r"software\policies\") || p.contains(r"\currentversion\policies\")
}

const CDM: &str = r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager";
const ADV: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const SUGGESTED_TOAST: &str = r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings\Windows.SystemToast.Suggested";
const BACKUP_TOAST: &str = r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings\Windows.SystemToast.BackupReminder";

const fn u(path: &'static str, name: &'static str, v: u32) -> Act {
    Act::Reg { hive: Hive::User, path, name, to: Target::Dword(v) }
}
const fn m(path: &'static str, name: &'static str, v: u32) -> Act {
    Act::Reg { hive: Hive::Machine, path, name, to: Target::Dword(v) }
}

pub const WIN11: u32 = 22000;
/// Windows 11 22H2, first build with Start account notifications.
const WIN11_22H2: u32 = 22621;
/// Windows 11 24H2, first build with the Recall policies.
const WIN11_24H2: u32 = 26100;

pub const ITEMS: &[Item] = &[
    // ---------- ads and suggestions ----------
    Item {
        id: "ads.autoinstall",
        group: Group::Ads,
        title: "Apps Windows installs by itself",
        what: "Stops Windows quietly installing sponsored apps and games, such as Candy Crush or TikTok.",
        notice: "Nothing right away. New sponsored apps stop appearing after updates.",
        breaks: None,
        min_build: 0,
        lossless: true,
        note: Some("Apps already installed stay. Remove them on the Apps tab."),
        acts: &[
            u(CDM, "SilentInstalledAppsEnabled", 0),
            u(CDM, "PreInstalledAppsEnabled", 0),
            u(CDM, "OemPreInstalledAppsEnabled", 0),
        ],
    },
    Item {
        id: "ads.tips",
        group: Group::Ads,
        title: "Tips and suggested apps",
        what: "Turns off Windows tips, suggested apps in Start and Settings, and the welcome pages after updates.",
        notice: "Fewer tips and suggestions popping up.",
        breaks: None,
        min_build: 0,
        lossless: true,
        note: None,
        acts: &[
            u(CDM, "SoftLandingEnabled", 0),
            u(CDM, "SystemPaneSuggestionsEnabled", 0),
            u(CDM, "SubscribedContent-338388Enabled", 0),
            u(CDM, "SubscribedContent-338389Enabled", 0),
            u(CDM, "SubscribedContent-338393Enabled", 0),
            u(CDM, "SubscribedContent-353694Enabled", 0),
            u(CDM, "SubscribedContent-353696Enabled", 0),
            u(CDM, "SubscribedContent-353698Enabled", 0),
            u(CDM, "SubscribedContent-310093Enabled", 0),
        ],
    },
    Item {
        id: "ads.lockscreen",
        group: Group::Ads,
        title: "Fun facts and ads on the lock screen",
        what: "Removes the tips, fun facts and promotions shown over the lock screen picture.",
        notice: "The lock screen shows just the picture. Windows Spotlight pictures keep working.",
        breaks: None,
        min_build: 0,
        lossless: true,
        note: None,
        acts: &[u(CDM, "RotatingLockScreenOverlayEnabled", 0), u(CDM, "SubscribedContent-338387Enabled", 0)],
    },
    Item {
        id: "ads.start",
        group: Group::Ads,
        title: "Recommendations in Start",
        what: "Stops Start recommending tips, shortcuts and new apps.",
        notice: "The Recommended area in Start shows only your own files and apps.",
        breaks: None,
        min_build: WIN11,
        lossless: true,
        note: None,
        acts: &[u(ADV, "Start_IrisRecommendations", 0)],
    },
    Item {
        id: "ads.account",
        group: Group::Ads,
        title: "Account and backup reminders",
        what: "Hides Microsoft account, OneDrive backup and Microsoft 365 prompts in Start, Settings and notifications.",
        notice: "No more \"back up your PC\" or \"finish your account\" reminders.",
        breaks: None,
        min_build: WIN11_22H2,
        lossless: true,
        note: None,
        acts: &[
            u(ADV, "Start_AccountNotifications", 0),
            u(r"Software\Microsoft\Windows\CurrentVersion\SystemSettings\AccountNotifications", "EnableAccountNotifications", 0),
            u(BACKUP_TOAST, "Enabled", 0),
        ],
    },
    Item {
        id: "ads.explorer",
        group: Group::Ads,
        title: "Ads in File Explorer",
        what: "Stops OneDrive and Microsoft 365 banners at the top of File Explorer.",
        notice: "File Explorer shows only your files.",
        breaks: None,
        min_build: 0,
        lossless: true,
        note: None,
        acts: &[u(ADV, "ShowSyncProviderNotifications", 0)],
    },
    Item {
        id: "ads.setup",
        group: Group::Ads,
        title: "\"Finish setting up your device\" screens",
        what: "Stops the full-screen setup reminders that appear after sign-in or updates.",
        notice: "Windows goes straight to the desktop after updates.",
        breaks: None,
        min_build: 0,
        lossless: true,
        note: None,
        acts: &[u(r"Software\Microsoft\Windows\CurrentVersion\UserProfileEngagement", "ScoobeSystemSettingEnabled", 0)],
    },
    Item {
        id: "ads.toasts",
        group: Group::Ads,
        title: "Suggestion notifications",
        what: "Turns off notifications where Windows suggests things to try.",
        notice: "Fewer notifications from Windows itself. Notifications from your apps are unchanged.",
        breaks: None,
        min_build: 0,
        lossless: true,
        note: None,
        acts: &[u(SUGGESTED_TOAST, "Enabled", 0)],
    },
    Item {
        id: "ads.phone",
        group: Group::Ads,
        title: "Phone Link suggestions",
        what: "Stops Start and Settings suggesting you link your phone.",
        notice: "No phone panel in Start and no link-your-phone prompts.",
        breaks: Some("Phone Link still works if you open it yourself."),
        min_build: WIN11,
        lossless: true,
        note: None,
        acts: &[
            u(r"Software\Microsoft\Windows\CurrentVersion\Start\Companions\Microsoft.YourPhone_8wekyb3d8bbwe", "IsEnabled", 0),
            u(r"Software\Microsoft\Windows\CurrentVersion\Mobility", "OptedIn", 0),
        ],
    },
    Item {
        id: "ads.searchbox",
        group: Group::Ads,
        title: "Big search box on the taskbar",
        what: "Shrinks the taskbar search box to an icon. The box is where Bing's \"search highlights\" appear.",
        notice: "Search is a magnifier icon. Clicking it, or pressing the Windows key and typing, works as before.",
        breaks: None,
        min_build: 0,
        lossless: true,
        note: None,
        acts: &[u(r"Software\Microsoft\Windows\CurrentVersion\Search", "SearchboxTaskbarMode", 1)],
    },
    Item {
        id: "ads.taskbarbuttons",
        group: Group::Ads,
        title: "Copilot and Chat buttons on the taskbar",
        what: "Hides the Copilot and Chat buttons, where your Windows version still has them.",
        notice: "A tidier taskbar. Copilot can still be opened from Start.",
        breaks: None,
        min_build: WIN11,
        lossless: true,
        note: None,
        acts: &[u(ADV, "ShowCopilotButton", 0), u(ADV, "TaskbarMn", 0)],
    },
    Item {
        id: "ads.web",
        group: Group::Ads,
        title: "Web results in Start search",
        what: "Asks Windows to search only your PC from Start, without Bing.",
        notice: "Start search shows your apps, files and settings, not web results.",
        breaks: None,
        min_build: 0,
        lossless: true,
        note: Some("Reliable on Windows 10. Windows 11 often ignores it; the admin version below is the one that holds there."),
        acts: &[u(r"Software\Microsoft\Windows\CurrentVersion\Search", "BingSearchEnabled", 0)],
    },
    Item {
        id: "ads.webpolicy",
        group: Group::Ads,
        title: "Web results in Start search (policy)",
        what: "Turns off web suggestions in Start search with the policy Windows 11 honours.",
        notice: "Start search shows your apps, files and settings, not web results.",
        breaks: None,
        min_build: 0,
        lossless: true,
        note: None,
        acts: &[u(r"Software\Policies\Microsoft\Windows\Explorer", "DisableSearchBoxSuggestions", 1)],
    },
    Item {
        id: "ads.thirdparty",
        group: Group::Ads,
        title: "Suggestions for other companies' apps",
        what: "Stops Windows suggesting apps and content from other companies.",
        notice: "Fewer app suggestions in Windows.",
        breaks: None,
        min_build: 0,
        lossless: true,
        note: None,
        acts: &[u(r"Software\Policies\Microsoft\Windows\CloudContent", "DisableThirdPartySuggestions", 1)],
    },
    Item {
        id: "ads.recommended",
        group: Group::Ads,
        title: "Recommended section in Start",
        what: "Hides the whole Recommended section in Start.",
        notice: "Start shows only your pinned apps.",
        breaks: None,
        min_build: WIN11,
        lossless: true,
        note: Some("Microsoft documents this policy for Windows 11 Education and SE. It may do nothing on Home or Pro; check Start afterwards."),
        acts: &[
            u(r"Software\Policies\Microsoft\Windows\Explorer", "HideRecommendedSection", 1),
            u(r"Software\Policies\Microsoft\Windows\Explorer", "HideRecommendedPersonalizedSites", 1),
        ],
    },
    // ---------- privacy ----------
    Item {
        id: "privacy.adid",
        group: Group::Privacy,
        title: "Advertising ID",
        what: "Stops apps using your advertising ID to personalise ads.",
        notice: "Ads in apps are less targeted. You don't get fewer ads.",
        breaks: None,
        min_build: 0,
        lossless: true,
        note: None,
        acts: &[u(r"Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo", "Enabled", 0)],
    },
    Item {
        id: "privacy.tailored",
        group: Group::Privacy,
        title: "Tailored experiences",
        what: "Stops Microsoft using your diagnostic data for personalised tips, ads and recommendations.",
        notice: "Nothing visible.",
        breaks: None,
        min_build: 0,
        lossless: true,
        note: None,
        acts: &[u(r"Software\Microsoft\Windows\CurrentVersion\Privacy", "TailoredExperiencesWithDiagnosticDataEnabled", 0)],
    },
    Item {
        id: "privacy.inking",
        group: Group::Privacy,
        title: "Inking and typing personalisation",
        what: "Stops Windows building a personal dictionary from your handwriting and typing.",
        notice: "Nothing for most people.",
        breaks: Some("Handwriting recognition and word suggestions stop learning from you."),
        min_build: 0,
        lossless: true,
        note: None,
        acts: &[
            u(r"Software\Microsoft\InputPersonalization", "RestrictImplicitInkCollection", 1),
            u(r"Software\Microsoft\InputPersonalization", "RestrictImplicitTextCollection", 1),
            u(r"Software\Microsoft\InputPersonalization\TrainedDataStore", "HarvestContacts", 0),
            u(r"Software\Microsoft\Personalization\Settings", "AcceptedPrivacyPolicy", 0),
        ],
    },
    Item {
        id: "privacy.typing",
        group: Group::Privacy,
        title: "Typing insights",
        what: "Stops Windows collecting statistics about your typing.",
        notice: "Nothing visible.",
        breaks: None,
        min_build: 0,
        lossless: true,
        note: None,
        acts: &[u(r"Software\Microsoft\Input\TIPC", "Enabled", 0)],
    },
    Item {
        id: "privacy.speech",
        group: Group::Privacy,
        title: "Online speech recognition",
        what: "Stops sending your voice to Microsoft's cloud for recognition.",
        notice: "Nothing, unless you talk to your PC.",
        breaks: Some("Voice typing (Windows key + H) and the Xbox speech-to-text overlay for party chat stop working. Leave this on if you use either."),
        min_build: 0,
        lossless: true,
        note: None,
        acts: &[u(r"Software\Microsoft\Speech_OneCore\Settings\OnlineSpeechPrivacy", "HasAccepted", 0)],
    },
    Item {
        id: "privacy.feedback",
        group: Group::Privacy,
        title: "Feedback requests",
        what: "Stops Windows asking how you like it.",
        notice: "No \"rate your experience\" pop-ups.",
        breaks: None,
        min_build: 0,
        lossless: true,
        note: None,
        acts: &[
            u(r"Software\Microsoft\Siuf\Rules", "NumberOfSIUFInPeriod", 0),
            Act::Reg { hive: Hive::User, path: r"Software\Microsoft\Siuf\Rules", name: "PeriodInNanoSeconds", to: Target::Delete },
        ],
    },
    Item {
        id: "privacy.location",
        group: Group::Privacy,
        title: "Location for your apps",
        what: "Stops apps on your account from asking where you are.",
        notice: "Apps that use your location will ask you to turn it on.",
        breaks: Some("Weather, Maps, automatic time zone and Find My Device can't use your location."),
        min_build: 0,
        lossless: true,
        note: None,
        acts: &[Act::Reg {
            hive: Hive::User,
            path: r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\location",
            name: "Value",
            to: Target::Sz("Deny"),
        }],
    },
    Item {
        id: "privacy.activity",
        group: Group::Privacy,
        title: "Activity history",
        what: "Stops Windows recording and uploading which apps, files and websites you used.",
        notice: "Nothing visible on Windows 11.",
        breaks: None,
        min_build: 0,
        lossless: true,
        note: None,
        acts: &[
            m(r"SOFTWARE\Policies\Microsoft\Windows\System", "PublishUserActivities", 0),
            m(r"SOFTWARE\Policies\Microsoft\Windows\System", "UploadUserActivities", 0),
            m(r"SOFTWARE\Policies\Microsoft\Windows\System", "EnableActivityFeed", 0),
        ],
    },
    Item {
        id: "privacy.feedbacknotes",
        group: Group::Privacy,
        title: "Feedback notifications",
        what: "Turns off feedback notifications for every account on this PC.",
        notice: "No feedback notifications.",
        breaks: None,
        min_build: 0,
        lossless: true,
        note: None,
        acts: &[m(r"SOFTWARE\Policies\Microsoft\Windows\DataCollection", "DoNotShowFeedbackNotifications", 1)],
    },
    Item {
        id: "privacy.telemetry",
        group: Group::Privacy,
        title: "Telemetry service",
        what: "Stops \"Connected User Experiences and Telemetry\", the Windows service that sends usage data to Microsoft.",
        notice: "Nothing visible. Windows still sends the minimum it needs for updates.",
        breaks: Some("Some Windows Insider and Store problem reports may not send."),
        min_build: 0,
        lossless: true,
        note: Some("Windows updates sometimes turn this service back on. FX tells you when that happens."),
        acts: &[Act::Service("DiagTrack")],
    },
    Item {
        id: "privacy.tasks",
        group: Group::Privacy,
        title: "Data-collection tasks",
        what: "Turns off the scheduled tasks that gather usage and compatibility data in the background.",
        notice: "Nothing visible.",
        breaks: Some("The compatibility checker that prepares big Windows upgrades runs less, so a feature update may be offered later."),
        min_build: 0,
        lossless: true,
        note: Some("Big Windows updates rename some of these tasks. FX only changes the ones this PC has."),
        acts: &[
            Act::Task(r"\Microsoft\Windows\Application Experience\Microsoft Compatibility Appraiser Exp"),
            Act::Task(r"\Microsoft\Windows\Application Experience\Microsoft Compatibility Appraiser"),
            Act::Task(r"\Microsoft\Windows\Application Experience\ProgramDataUpdater"),
            Act::Task(r"\Microsoft\Windows\Application Experience\StartupAppTask"),
            Act::Task(r"\Microsoft\Windows\Customer Experience Improvement Program\Consolidator"),
            Act::Task(r"\Microsoft\Windows\Customer Experience Improvement Program\UsbCeip"),
            Act::Task(r"\Microsoft\Windows\DiskDiagnostic\Microsoft-Windows-DiskDiagnosticDataCollector"),
            Act::Task(r"\Microsoft\Windows\Autochk\Proxy"),
            Act::Task(r"\Microsoft\Windows\Feedback\Siuf\DmClient"),
            Act::Task(r"\Microsoft\Windows\Feedback\Siuf\DmClientOnScenarioDownload"),
        ],
    },
    // ---------- AI ----------
    Item {
        id: "ai.snapshots",
        group: Group::Ai,
        title: "Recall snapshots and Click to Do",
        what: "Stops Recall saving pictures of your screen and turns off Click to Do.",
        notice: "Only Copilot+ PCs have these. On other PCs nothing changes.",
        breaks: None,
        min_build: WIN11_24H2,
        lossless: true,
        note: None,
        acts: &[
            m(r"SOFTWARE\Policies\Microsoft\Windows\WindowsAI", "DisableAIDataAnalysis", 1),
            u(r"Software\Policies\Microsoft\Windows\WindowsAI", "DisableAIDataAnalysis", 1),
            m(r"SOFTWARE\Policies\Microsoft\Windows\WindowsAI", "DisableClickToDo", 1),
            u(r"Software\Policies\Microsoft\Windows\WindowsAI", "DisableClickToDo", 1),
        ],
    },
    Item {
        id: "ai.recall",
        group: Group::Ai,
        title: "Remove Recall",
        what: "Removes Recall from Windows after a restart.",
        notice: "Only Copilot+ PCs have Recall. On other PCs nothing changes.",
        breaks: Some("Saved Recall snapshots are deleted. Undo lifts the block, but you turn Recall back on yourself in Windows Features."),
        min_build: WIN11_24H2,
        lossless: false,
        note: None,
        acts: &[m(r"SOFTWARE\Policies\Microsoft\Windows\WindowsAI", "AllowRecallEnablement", 0)],
    },
    Item {
        id: "ai.paint",
        group: Group::Ai,
        title: "AI features in Paint",
        what: "Turns off Cocreator, Generative Fill and Image Creator in Paint.",
        notice: "Paint's AI buttons go away. Everything else in Paint stays.",
        breaks: None,
        min_build: WIN11,
        lossless: true,
        note: None,
        acts: &[
            m(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\Paint", "DisableCocreator", 1),
            m(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\Paint", "DisableGenerativeFill", 1),
            m(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\Paint", "DisableImageCreator", 1),
        ],
    },
    // ---------- background ----------
    Item {
        id: "bg.delivery",
        group: Group::Background,
        title: "Sharing updates with other PCs",
        what: "Stops Windows uploading updates to other PCs on the internet and your network. Downloads come straight from Microsoft.",
        notice: "Your upload isn't used for other people's updates.",
        breaks: Some("Updates and Store or Xbox game downloads still work. PCs on your network stop sharing them with each other."),
        min_build: 0,
        lossless: true,
        note: None,
        acts: &[m(r"SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization", "DODownloadMode", 0)],
    },
];

/// Every `SubscribedContent-<id>Enabled` value above, so a scan can count
/// the new suggestion types Windows adds with updates.
pub fn known_suggestion_ids() -> Vec<&'static str> {
    ITEMS
        .iter()
        .flat_map(|i| i.acts.iter())
        .filter_map(|a| match a {
            Act::Reg { path, name, .. } if *path == CDM && name.starts_with("SubscribedContent-") => Some(*name),
            _ => None,
        })
        .collect()
}

pub const CDM_PATH: &str = CDM;

pub fn item(id: &str) -> Option<&'static Item> {
    ITEMS.iter().find(|i| i.id == id)
}

// ---------- apps ----------

pub struct App {
    /// Appx package name (the part before the version), matched exactly.
    pub name: &'static str,
    pub label: &'static str,
    pub note: Option<&'static str>,
    /// Shown with a warning: people may use it.
    pub caution: bool,
}

const fn app(name: &'static str, label: &'static str) -> App {
    App { name, label, note: None, caution: false }
}

/// The only apps FX will remove. Anything not listed here is refused.
pub const APPS: &[App] = &[
    app("Clipchamp.Clipchamp", "Clipchamp video editor"),
    app("Microsoft.BingNews", "News"),
    app("Microsoft.BingWeather", "Weather"),
    app("Microsoft.BingFinance", "Money"),
    app("Microsoft.BingSports", "Sports"),
    app("Microsoft.BingSearch", "Bing search"),
    app("Microsoft.MicrosoftOfficeHub", "Microsoft 365 Copilot (Office hub)"),
    App { name: "Microsoft.MicrosoftSolitaireCollection", label: "Solitaire Collection", note: Some("This one is a game."), caution: false },
    app("Microsoft.Todos", "Microsoft To Do"),
    App { name: "Microsoft.Windows.DevHome", label: "Dev Home", note: Some("Microsoft has retired it."), caution: false },
    app("Microsoft.WindowsFeedbackHub", "Feedback Hub"),
    app("Microsoft.WindowsMaps", "Maps"),
    App {
        name: "MicrosoftCorporationII.MicrosoftFamily",
        label: "Microsoft Family",
        note: Some("Keep it on a child's account that uses parental controls."),
        caution: false,
    },
    App {
        name: "MicrosoftCorporationII.QuickAssist",
        label: "Quick Assist",
        note: Some("Remote help. Scammers often ask people to open it."),
        caution: false,
    },
    app("MSTeams", "Microsoft Teams"),
    app("MicrosoftTeams", "Microsoft Teams (personal)"),
    App { name: "Microsoft.Copilot", label: "Copilot", note: Some("Windows may reinstall it with updates. FX shows it again if it comes back."), caution: false },
    app("Microsoft.Windows.AIHub", "AI Hub"),
    app("Microsoft.PowerAutomateDesktop", "Power Automate"),
    app("Microsoft.549981C3F5F10", "Cortana"),
    App { name: "microsoft.windowscommunicationsapps", label: "Mail and Calendar", note: Some("Microsoft has retired it."), caution: false },
    app("SpotifyAB.SpotifyMusic", "Spotify (preinstalled)"),
    app("BytedancePte.Ltd.TikTok", "TikTok (preinstalled)"),
    app("king.com.CandyCrushSaga", "Candy Crush Saga"),
    app("king.com.CandyCrushSodaSaga", "Candy Crush Soda Saga"),
    app("Microsoft.GetHelp", "Get Help"),
    app("Microsoft.ZuneMusic", "Media Player"),
    App { name: "Microsoft.YourPhone", label: "Phone Link", note: Some("You lose phone notifications and texts on the PC."), caution: true },
    App { name: "Microsoft.OutlookForWindows", label: "Outlook (new)", note: Some("Only if you use another mail app."), caution: true },
    App {
        name: "Microsoft.MicrosoftStickyNotes",
        label: "Sticky Notes",
        note: Some("Notes that aren't synced to your Microsoft account are deleted."),
        caution: true,
    },
    App { name: "MicrosoftWindows.Client.WebExperience", label: "Widgets", note: Some("The Widgets board and its taskbar button go away."), caution: true },
];

/// Never removed, whatever is asked: games and FX depend on these.
pub const NEVER_REMOVE: &[&str] = &[
    "Microsoft.GamingApp",
    "Microsoft.XboxIdentityProvider",
    "Microsoft.GamingServices",
    "Microsoft.XboxGamingOverlay",
    "Microsoft.Xbox.TCUI",
    "Microsoft.XboxSpeechToTextOverlay",
    "Microsoft.XboxGameCallableUI",
    "Microsoft.XboxApp",
    "Microsoft.WindowsStore",
    "Microsoft.StorePurchaseApp",
    "Microsoft.DesktopAppInstaller",
    "Microsoft.Winget.Source",
    "Microsoft.MicrosoftEdge.Stable",
    "Microsoft.MicrosoftEdge",
    "Microsoft.WebView2Runtime",
    "MicrosoftWindows.Client.CoreAI",
    "Microsoft.WidgetsPlatformRuntime",
];

pub fn app_entry(name: &str) -> Option<&'static App> {
    if NEVER_REMOVE.iter().any(|n| n.eq_ignore_ascii_case(name)) {
        return None;
    }
    APPS.iter().find(|a| a.name.eq_ignore_ascii_case(name))
}

// ---------- tweaks FX deliberately doesn't offer ----------

#[derive(Debug, Serialize)]
pub struct Myth {
    pub title: &'static str,
    pub why: &'static str,
}

pub const MYTHS: &[Myth] = &[
    Myth {
        title: "Turn off Nagle's algorithm (TcpAckFrequency, TCPNoDelay)",
        why: "Most online games use UDP, which Nagle doesn't touch, and TCP games already switch it off for themselves. No measured gain was found.",
    },
    Myth {
        title: "NetworkThrottlingIndex and SystemResponsiveness",
        why: "No measured gain was found for games. It changes a system-wide multimedia setting for nothing.",
    },
    Myth {
        title: "Turn off hardware-accelerated GPU scheduling",
        why: "DLSS Frame Generation needs it on, and turning it off needs a restart to test.",
    },
    Myth {
        title: "Turn off Game Mode",
        why: "Game Mode on is the Windows default and gives the game priority. Check my PC, on the Performance page, offers to turn it back on if it's off.",
    },
    Myth {
        title: "Turn off fullscreen optimizations for every game",
        why: "They give fast Alt+Tab and let overlays work. Some older games do better with them off, which is a per-game choice, not a global one.",
    },
    Myth {
        title: "Turn off power throttling",
        why: "Windows throttles background work, not your game. On a laptop it costs battery.",
    },
    Myth {
        title: "Disable SysMain (Superfetch) or Windows Search",
        why: "No evidence it helps games. Apps start slower, and without Search, Start and Settings search stop working.",
    },
    Myth {
        title: "Turn off Memory Integrity or virtualization",
        why: "It's a security trade, not a speed fix. Some anti-cheat systems need these features on, and WSL, Hyper-V and Android apps need virtualization.",
    },
    Myth {
        title: "Disable Xbox services or remove Game Bar",
        why: "They handle Xbox sign-in, cloud saves, Xbox controllers and Game Pass. On AMD X3D processors, forum reports say the chipset driver uses Game Bar to spot games.",
    },
    Myth {
        title: "Block Microsoft in the hosts file or firewall",
        why: "Microsoft Defender treats a changed hosts file as a hijack and undoes it, and blocking Microsoft addresses breaks the Store, Xbox sign-in and activation.",
    },
    Myth {
        title: "Stop all apps running in the background (policy)",
        why: "It also stops the Xbox app and Game Bar receiving invites and notifications. FX turns background off per app instead.",
    },
    Myth {
        title: "Remove Microsoft Edge or WebView2",
        why: "FX and many game launchers draw their windows with WebView2. Removing it breaks them.",
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_text_is_filled() {
        let mut ids = std::collections::HashSet::new();
        for i in ITEMS {
            assert!(ids.insert(i.id), "duplicate id {}", i.id);
            assert!(!i.title.is_empty() && !i.what.is_empty() && !i.notice.is_empty(), "{}", i.id);
            assert!(!i.acts.is_empty(), "{}", i.id);
            assert!(!i.id.contains(':'), "{}: ':' marks the per-entry ids", i.id);
        }
    }

    #[test]
    fn admin_follows_the_keys() {
        assert!(!item("ads.tips").unwrap().admin());
        assert!(item("ads.webpolicy").unwrap().admin(), "HKCU policies are read-only for the user");
        assert!(item("privacy.activity").unwrap().admin());
        assert!(item("privacy.telemetry").unwrap().admin());
        assert!(item("ai.paint").unwrap().admin());
        assert!(item("ai.paint").unwrap().policy());
        assert!(!item("privacy.location").unwrap().policy());
    }

    #[test]
    fn nothing_health_already_changes() {
        let health = crate::modules::health::fixed_writes();
        for i in ITEMS {
            for a in i.acts {
                if let Act::Reg { hive: Hive::User, path, name, .. } = a {
                    for (hp, hn) in &health {
                        let same_path = path.eq_ignore_ascii_case(hp);
                        assert!(!(same_path && (*hn == "*" || name.eq_ignore_ascii_case(hn))), "{}: {path}\\{name} is a Health fix", i.id);
                    }
                }
            }
        }
    }

    #[test]
    fn never_touches_gaming_or_security() {
        for i in ITEMS {
            for a in i.acts {
                let text = match a {
                    Act::Reg { path, name, .. } => format!("{path}\\{name}").to_ascii_lowercase(),
                    Act::Service(s) => s.to_ascii_lowercase(),
                    Act::Task(t) => t.to_ascii_lowercase(),
                };
                for bad in ["xbl", "xbox", "gaming", "defender", "ucpd", "image file execution", "hwschmode", "edge", "letappsruninbackground", "taskbarda"] {
                    assert!(!text.contains(bad), "{}: {text}", i.id);
                }
            }
        }
    }

    #[test]
    fn removable_apps_never_include_protected_ones() {
        for a in APPS {
            assert!(!NEVER_REMOVE.iter().any(|n| n.eq_ignore_ascii_case(a.name)), "{}", a.name);
        }
        for n in NEVER_REMOVE {
            assert!(app_entry(n).is_none(), "{n}");
        }
        assert!(app_entry("Microsoft.BingNews").is_some());
        assert!(app_entry("Something.Else").is_none());
    }
}
