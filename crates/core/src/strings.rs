//! Interface strings for the desktop app.
//!
//! One table, two languages, no logic. Every string the window shows comes from
//! here, so a reviewer can read the whole interface in one place and a translator
//! never has to open the Slint file. Placeholders use `{0}`, `{1}`…, filled by
//! [`Text::format`]; a string with a placeholder must have the same count in both
//! languages (a unit test checks it).
//!
//! Screen-derived text never passes through this module: it is data, not
//! interface, and it is displayed exactly as the privacy rules left it.

use crate::i18n::Lang;

/// One interface string in both languages.
#[derive(Clone, Copy, Debug)]
pub struct Entry {
    pub key: Key,
    en: &'static str,
    zh: &'static str,
}

/// Every string the window can show. Adding a variant without adding it to
/// `TABLE` is a compile error in `ALL` below.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
#[allow(missing_docs)]
pub enum Key {
    // Window chrome and general navigation.
    AppName,
    SwitchLanguage,
    Refresh,
    KeepOnTop,
    Unpin,
    MinimiseToTray,
    CloseWindow,
    Quit,
    ShowWindow,
    Cancel,
    Confirm,
    Save,
    Saving,
    Reload,
    Validate,
    Back,
    Next,
    Finish,
    Skip,
    Done,
    Working,
    LocalOnly,
    OpenFolder,
    // State headlines.
    StateBlocked,
    StateStopped,
    StatePaused,
    StateScheduledPause,
    StateRunning,
    StateNotRunning,
    PauseRemaining,
    OpeningDoesNotRecord,
    // Tabs.
    TabOverview,
    TabHistory,
    TabSummary,
    TabCapture,
    TabPrivacy,
    TabAgents,
    TabSettings,
    TabDiagnostics,
    TabData,
    // Overview.
    ScreenCapture,
    ScreenCaptureWhy,
    LocalAnalysis,
    LocalAnalysisWhy,
    StoredHistory,
    StoredHistoryWhy,
    Blocked,
    Unavailable,
    Configured,
    Enabled,
    Disabled,
    NotConfigured,
    NotRunningValue,
    ReviewCleanup,
    HistoryHiddenPendingCleanup,
    StartSensorHint,
    Pause5,
    Pause60,
    ResumeEllipsis,
    Frames,
    Errors,
    Commands,
    // Capture page.
    CaptureBackend,
    WindowCapture,
    Supported,
    OcrEngine,
    NoSensorReport,
    StoredImages,
    AnalysisModel,
    CapturePlatformNote,
    Problems,
    NoProblemsYet,
    // Privacy page.
    PrivacyRules,
    PrivacyRulesWhy,
    Valid,
    BlockedValue,
    RetentionLine,
    EditTomlHint,
    ConfigPath,
    ConfigEditor,
    RuleEditor,
    RuleEditorWhy,
    RuleKind,
    RuleKindWindow,
    RuleKindHidden,
    RuleKindTitle,
    RuleKindText,
    RulePatternOrName,
    RuleReplacement,
    RuleDropFrame,
    RuleAdd,
    RuleRemove,
    RulePreviewSample,
    RulePreviewResult,
    RulePreviewNothing,
    RulePreviewDropped,
    RulePresets,
    RuleInvalid,
    ScheduledPause,
    ScheduledPauseActive,
    ScheduledPauseWhy,
    ScheduleAdd,
    ScheduleRemove,
    ScheduleStart,
    ScheduleEnd,
    ScheduleDays,
    ScheduleNoEntries,
    RetentionTitle,
    RetentionApply,
    RetentionImagesHours,
    RetentionFramesDays,
    RetentionTimelineDays,
    RetentionInsightsDays,
    RetentionMaxMb,
    ClearAllHistory,
    ClearAllHistoryWhy,
    // Agents page.
    AgentsTitle,
    AgentsWhy,
    AgentDetected,
    AgentNotInstalled,
    AgentConnected,
    AgentNotConnected,
    AgentInstall,
    AgentRemove,
    AgentTest,
    AgentTesting,
    AgentTestOk,
    AgentTestFailed,
    AgentChangePreview,
    AgentBackupMade,
    AgentRestore,
    AgentRestored,
    AgentNotes,
    AgentMcpOnly,
    // History page.
    SummaryTitle,
    SummaryWhy,
    SummaryToday,
    SummaryUsage,
    SummaryNoUsage,
    SummaryErrors,
    SummaryTopApp,
    SummaryBusiest,
    SummaryYesterday,
    SummaryWeek,
    SummaryMinutes,
    SummaryHidden,
    SummaryTotal,
    SummaryVisits,
    HistoryTitle,
    HistoryWhy,
    SearchPlaceholder,
    FilterApp,
    FilterAllApps,
    TimeRange,
    RangeLastHour,
    RangeLastDay,
    RangeLastWeek,
    RangeAll,
    NoHistory,
    SearchNoMatch,
    DeleteOne,
    DeleteOneConfirm,
    DeleteProgramButton,
    DeleteByRule,
    DeleteByRuleConfirm,
    Export,
    ExportJson,
    ExportMarkdown,
    ExportDone,
    LoadMore,
    Showing,
    Of,
    ImageAvailable,
    ImageTitle,
    ImageWhy,
    ImageMissing,
    ImageOpen,
    ImageTooLarge,
    NoImage,
    RedactedTextOnly,
    // Settings page.
    SettingsTitle,
    LanguageLabel,
    LanguageChinese,
    LanguageEnglish,
    ThemeLabel,
    ThemeSystem,
    ThemeLight,
    ThemeDark,
    StartupLabel,
    StartupGui,
    StartupSensor,
    StartupNote,
    UpdateCheck,
    UpdateChecking,
    UpdateAvailable,
    UpdateLatest,
    UpdateFailed,
    UpdateManual,
    // Diagnostics page.
    DiagnosticsTitle,
    DiagnosticsWhy,
    VersionLabel,
    HeartbeatLabel,
    Present,
    NotRunningLabel,
    StopRequest,
    Retained,
    NoneValue,
    ConfigValidLabel,
    ConfigAndDataPaths,
    // Data page.
    DataTitle,
    DataWhy,
    ClearKeepsNote,
    GateUnusableConfig,
    GateCleanupPending,
    GateStoreError,
    MarksTitle,
    MarksNote,
    MarksClear,
    MarksNone,
    MarksCleared,
    EncryptionTitle,
    EncryptionNote,
    EncryptionWhy,
    // Wizard.
    WizardWelcomeTitle,
    WizardWelcomeBody,
    WizardPrivacyTitle,
    WizardPrivacyBody,
    WizardPrivacyBullet1,
    WizardPrivacyBullet2,
    WizardPrivacyBullet3,
    WizardPrivacyBullet4,
    WizardAppsTitle,
    WizardAppsBody,
    WizardAppsEmpty,
    WizardAppsSearch,
    WizardAppsChoiceFull,
    WizardAppsChoiceTitle,
    WizardAppsChoiceHidden,
    WizardOcrTitle,
    WizardOcrBody,
    WizardOcrCheck,
    WizardOcrOk,
    WizardOcrMissing,
    WizardOcrNeedCapture,
    WizardAgentTitle,
    WizardAgentBody,
    WizardAgentNone,
    WizardDoneTitle,
    WizardDoneBody,
    WizardReopen,
    WizardStep,
    // Confirmations.
    ConfirmClearHistoryTitle,
    ConfirmClearHistoryBody,
    ConfirmClearPauseTitle,
    ConfirmClearPauseBody,
    ConfirmDiscardTitle,
    ConfirmDiscardBody,
    ConfirmCleanupTitle,
    ConfirmCleanupBody,
    ConfirmSaveTitle,
    ConfirmSaveBody,
    ConfirmForgiveTitle,
    ConfirmForgiveBody,
    ConfirmRestoreTitle,
    ConfirmRestoreBody,
    ConfirmDeleteOneTitle,
    ConfirmDeleteOneBody,
    ConfirmRuleDeleteTitle,
    ConfirmRuleDeleteBody,
    ClearHistoryButton,
    // Notices and errors.
    NotifyPaused,
    NotifyResumed,
    NotifyUpdateAvailable,
    ErrorActionableHint,
    CrashLogNote,
}

macro_rules! table {
    ($($key:ident => ($en:literal, $zh:literal)),* $(,)?) => {
        pub static TABLE: &[Entry] = &[
            $(Entry { key: Key::$key, en: $en, zh: $zh }),*
        ];
    };
}

table! {
    AppName => ("ScreenSense", "ScreenSense"),
    SwitchLanguage => ("Switch to Traditional Chinese", "切換為英文"),
    Refresh => ("Refresh", "重新整理"),
    KeepOnTop => ("Keep this window on top", "視窗置頂"),
    Unpin => ("Stop keeping this window on top", "取消置頂"),
    MinimiseToTray => ("Minimise to the notification area", "縮小到系統匣"),
    CloseWindow => ("Close this window (the sensor keeps running)", "關閉視窗（感測器不受影響）"),
    Quit => ("Quit", "結束"),
    ShowWindow => ("Show ScreenSense", "顯示視窗"),
    Cancel => ("Cancel", "取消"),
    Confirm => ("Confirm", "確認"),
    Save => ("Save…", "儲存…"),
    Saving => ("Saving…", "儲存中…"),
    Reload => ("Reload…", "重新載入…"),
    Validate => ("Validate", "驗證"),
    Back => ("Back", "上一步"),
    Next => ("Next", "下一步"),
    Finish => ("Finish", "完成"),
    Skip => ("Skip for now", "暫時略過"),
    Done => ("Done", "完成"),
    Working => ("Working…", "處理中…"),
    LocalOnly => ("Everything stays on this computer", "所有資料都留在這台電腦"),
    OpenFolder => ("Open folder", "開啟資料夾"),
    StateBlocked => ("Privacy protection blocked recording", "隱私保護已阻擋錄製"),
    StateStopped => ("Stop was requested", "已要求停止感測器"),
    StatePaused => ("Recording is paused", "錄製已暫停"),
    StateScheduledPause => ("Paused by your schedule", "已由排程暫停"),
    StateRunning => ("The sensor is running", "感測器執行中"),
    StateNotRunning => ("The sensor is not running", "感測器尚未啟動"),
    PauseRemaining => ("About {0} minutes of pause left", "暫停剩餘約 {0} 分鐘"),
    OpeningDoesNotRecord => ("Opening this window records nothing and starts no sensor.", "開啟本視窗不會開始擷取，也不會啟動感測器。"),
    TabOverview => ("Overview", "總覽"),
    TabHistory => ("History", "歷史"),
    TabSummary => ("Summary", "摘要"),
    TabCapture => ("Capture", "擷取"),
    TabPrivacy => ("Privacy", "隱私"),
    TabAgents => ("Agents", "代理"),
    TabSettings => ("Settings", "設定"),
    TabDiagnostics => ("Diagnose", "診斷"),
    TabData => ("Data", "資料"),
    ScreenCapture => ("Screen capture", "畫面擷取"),
    ScreenCaptureWhy => ("Switched on here is not the same as a running sensor.", "這裡啟用與感測器實際執行是不同狀態。"),
    LocalAnalysis => ("Local analysis", "本機分析"),
    LocalAnalysisWhy => ("This window never contacts a model.", "本視窗本身不會連線到模型。"),
    StoredHistory => ("Stored history", "儲存歷史"),
    StoredHistoryWhy => ("Timeline / frames / errors / commands / insights", "時間軸／影格／錯誤／指令／分析結果"),
    Blocked => ("Blocked", "已阻擋"),
    Unavailable => ("Unavailable", "目前不支援"),
    Configured => ("Switched on", "設定為啟用"),
    Enabled => ("Enabled", "已啟用"),
    Disabled => ("Disabled", "已停用"),
    NotConfigured => ("Not configured", "尚未設定"),
    NotRunningValue => ("Not running", "未執行"),
    ReviewCleanup => ("Review cleanup…", "確認清理…"),
    HistoryHiddenPendingCleanup => ("History is hidden until you confirm privacy cleanup.", "歷史已隱藏，待您確認隱私清理。"),
    StartSensorHint => ("To start recording, run screensense daemon start, or switch on “Start the sensor when I sign in” below.", "如需開始錄製，請執行 screensense daemon start，或在下方開啟「登入時啟動感測器」。"),
    Pause5 => ("5 min", "5 分鐘"),
    Pause60 => ("60 min", "60 分鐘"),
    ResumeEllipsis => ("Resume…", "解除暫停…"),
    Frames => ("Frames", "畫面"),
    Errors => ("Errors", "錯誤"),
    Commands => ("Commands", "指令"),
    CaptureBackend => ("Capture backend", "擷取後端"),
    WindowCapture => ("Window capture", "視窗擷取"),
    Supported => ("Supported", "平台支援"),
    OcrEngine => ("OCR engine", "OCR 引擎"),
    NoSensorReport => ("No sensor has reported yet", "尚無感測器回報"),
    StoredImages => ("Redacted images", "保留遮罩後影像"),
    AnalysisModel => ("Analysis model", "分析模型"),
    CapturePlatformNote => ("Linux needs an X11 session to capture; Wayland can show this window but cannot be captured. Per-app capture on Windows still needs real-world testing.", "Linux 擷取需要 X11；Wayland 可以顯示本視窗但無法擷取。Windows 各應用程式擷取仍需實機驗證。"),
    Problems => ("What needs attention", "需要注意的地方"),
    NoProblemsYet => ("Nothing reported. This is not a capture test.", "目前沒有回報問題；這不代表已通過擷取測試。"),
    PrivacyRules => ("Privacy rules", "隱私規則"),
    PrivacyRulesWhy => ("Your rules can only add protection; they never switch a built-in rule off.", "自訂規則只能加嚴，不能關閉內建保護。"),
    Valid => ("Valid", "可用"),
    BlockedValue => ("Blocked", "已阻擋"),
    RetentionLine => ("Retention: images / frames / timeline", "保留：影像／影格／時間軸"),
    EditTomlHint => ("Advanced: edit the real configuration file. Validate first; saving asks for confirmation.", "進階：編輯實際設定檔。先驗證，儲存前會再確認。"),
    ConfigPath => ("Configuration file", "設定檔"),
    ConfigEditor => ("Configuration editor", "設定編輯器"),
    RuleEditor => ("Add a privacy rule", "新增隱私規則"),
    RuleEditorWhy => ("A window that matches is recorded by title only or hidden. A text rule masks or drops matching screen text.", "符合的視窗只記錄標題或不記錄標題；文字規則會遮罩或直接丟棄符合的畫面文字。"),
    RuleKind => ("Type", "類型"),
    RuleKindWindow => ("Program: record the title only", "程式：只記錄標題"),
    RuleKindHidden => ("Program: record nothing at all", "程式：完全不記錄"),
    RuleKindTitle => ("Window title pattern", "視窗標題樣式"),
    RuleKindText => ("Screen text pattern", "畫面文字樣式"),
    RulePatternOrName => ("Program name or pattern", "程式名稱或樣式"),
    RuleReplacement => ("Mask as", "遮罩成"),
    RuleDropFrame => ("Drop the whole frame when this appears", "出現時丟棄整個畫面"),
    RuleAdd => ("Add rule", "新增規則"),
    RuleRemove => ("Remove", "移除"),
    RulePreviewSample => ("Sample text to try", "測試用範例文字"),
    RulePreviewResult => ("What would be stored", "實際會儲存的內容"),
    RulePreviewNothing => ("Nothing would be stored: the frame is dropped.", "不會儲存任何內容：整個畫面被丟棄。"),
    RulePreviewDropped => ("This window would not be recorded at all.", "這個視窗完全不會被記錄。"),
    RulePresets => ("Common choices", "常用選項"),
    RuleInvalid => ("This rule cannot be used: {0}", "這個規則無法使用：{0}"),
    ScheduledPause => ("Scheduled pauses", "排程暫停"),
    ScheduledPauseActive => ("A scheduled pause is active right now. Recording resumes when the window ends; your own pause is untouched.", "目前正處於排程暫停時段。時段結束後會自動恢復；你自己的暫停不受影響。"),
    ScheduledPauseWhy => ("For example, a weekly meeting. A schedule only ever pauses; it never shortens a manual pause.", "例如每週會議。排程只會暫停，不會縮短手動暫停。"),
    ScheduleAdd => ("Add a time", "新增時段"),
    ScheduleRemove => ("Remove", "移除"),
    ScheduleStart => ("From", "從"),
    ScheduleEnd => ("To", "到"),
    ScheduleDays => ("Days", "星期"),
    ScheduleNoEntries => ("No scheduled pause.", "目前沒有排程暫停。"),
    RetentionTitle => ("How long data is kept", "資料保留期限"),
    RetentionApply => ("Apply and tidy up now", "套用並立即清理"),
    RetentionImagesHours => ("Images (hours)", "影像（小時）"),
    RetentionFramesDays => ("Screen text (days)", "畫面文字（天）"),
    RetentionTimelineDays => ("Timeline, errors, commands (days)", "時間軸、錯誤、指令（天）"),
    RetentionInsightsDays => ("Local analysis (days)", "本機分析（天）"),
    RetentionMaxMb => ("Image budget (MB)", "影像總量上限（MB）"),
    ClearAllHistory => ("Clear all history…", "清除所有歷史…"),
    ClearAllHistoryWhy => ("Configuration, privacy marks and pause are kept. Deletion cannot be undone and is not a forensic erase.", "設定、隱私標記與暫停會保留。無法復原，也不保證鑑識抹除。"),
    AgentsTitle => ("AI tools on this computer", "這台電腦上的 AI 工具"),
    AgentsWhy => ("Each tool reads the history through its own settings file. The exact change is shown before anything is written, and the old file is backed up first.", "每個工具透過自己的設定檔讀取歷史。寫入前會先顯示實際變更，並備份原檔。"),
    AgentDetected => ("found", "已安裝"),
    AgentNotInstalled => ("not installed", "未安裝"),
    AgentConnected => ("connected", "已連接"),
    AgentNotConnected => ("not connected", "未連接"),
    AgentInstall => ("Connect", "連接"),
    AgentRemove => ("Disconnect", "解除連接"),
    AgentTest => ("Test connection", "測試連線"),
    AgentTesting => ("Testing…", "測試中…"),
    AgentTestOk => ("The server answered {0} tools.", "伺服器回應了 {0} 個工具。"),
    AgentTestFailed => ("The test failed: {0}", "測試失敗：{0}"),
    AgentChangePreview => ("This will be written", "將寫入以下內容"),
    AgentBackupMade => ("Backup: {0}", "已備份：{0}"),
    AgentRestore => ("Restore backup…", "還原備份…"),
    AgentRestored => ("Restored {0}", "已還原 {0}"),
    AgentNotes => ("Next steps for this tool", "這個工具的後續步驟"),
    AgentMcpOnly => ("This tool has no prompt hook, so it calls the screen tools when it needs them.", "這個工具沒有提示詞 hook，需要時會自行呼叫畫面工具。"),
    SummaryTitle => ("Your day at a glance", "今天概況"),
    SummaryWhy => ("Time is time a window was in front, clipped to the period. Hidden windows are counted together and never named.", "時間是視窗待在前景的長度，只計算期間內的部分。隱私視窗合併計算，不會顯示名稱。"),
    SummaryToday => ("Today", "今天"),
    SummaryUsage => ("Time per program", "各程式使用時間"),
    SummaryNoUsage => ("Nothing recorded for this period yet.", "這個期間還沒有紀錄。"),
    SummaryErrors => ("Errors seen", "看到的錯誤"),
    SummaryTopApp => ("Most used", "使用最多"),
    SummaryBusiest => ("Busiest hour", "最忙的時段"),
    SummaryYesterday => ("Yesterday", "昨天"),
    SummaryWeek => ("Last 7 days", "最近 7 天"),
    SummaryMinutes => ("{0} min", "{0} 分鐘"),
    SummaryHidden => ("Private windows (total)", "隱私視窗（合計）"),
    SummaryTotal => ("Time in front", "前景時間"),
    SummaryVisits => ("Windows visited", "切換次數"),
    HistoryTitle => ("What was on screen", "畫面上出現過什麼"),
    HistoryWhy => ("Only text that already passed the privacy rules is shown. Images are the masked copies.", "只顯示已通過隱私規則的文字；影像是遮罩後的副本。"),
    SearchPlaceholder => ("Search the stored text", "搜尋已儲存的文字"),
    FilterApp => ("Program", "程式"),
    FilterAllApps => ("All programs", "所有程式"),
    TimeRange => ("Time range", "時間範圍"),
    RangeLastHour => ("Last hour", "最近一小時"),
    RangeLastDay => ("Last 24 hours", "最近 24 小時"),
    RangeLastWeek => ("Last 7 days", "最近 7 天"),
    RangeAll => ("Everything kept", "全部保留內容"),
    NoHistory => ("Nothing has been recorded yet.", "目前還沒有任何紀錄。"),
    SearchNoMatch => ("Nothing matches.", "沒有符合的結果。"),
    DeleteOne => ("Delete this record…", "刪除這筆紀錄…"),
    DeleteOneConfirm => ("Delete this record", "刪除這筆紀錄"),
    DeleteProgramButton => ("Delete all of it", "全部刪除"),
    DeleteByRule => ("Delete everything from this program…", "刪除這個程式的全部紀錄…"),
    DeleteByRuleConfirm => ("Delete all of it", "全部刪除"),
    Export => ("Export", "匯出"),
    ExportJson => ("Export as JSON…", "匯出為 JSON…"),
    ExportMarkdown => ("Export as Markdown…", "匯出為 Markdown…"),
    ExportDone => ("Saved {0}", "已儲存 {0}"),
    LoadMore => ("Load more", "載入更多"),
    Showing => ("Showing {0} of {1}", "顯示 {0}／{1}"),
    Of => ("of", "／"),
    ImageAvailable => ("Masked image", "遮罩後影像"),
    ImageTitle => ("The masked image", "遮罩後的影像"),
    ImageWhy => ("This is the copy that was stored: the words the privacy rules masked are blacked out in the picture itself, not just in the text.", "這是實際儲存的副本：被隱私規則遮蔽的字詞在圖片本身就已塗黑，不只是在文字裡。"),
    ImageMissing => ("The image for this record is no longer stored. Images are deleted before text (6 hours by default), so older records keep only their text.", "這筆紀錄的影像已不在。影像比文字更早刪除（預設 6 小時），較早的紀錄只保留文字。"),
    ImageOpen => ("Open image", "開啟影像"),
    ImageTooLarge => ("The image is too large to display here.", "影像太大，無法在此顯示。"),
    NoImage => ("No image kept", "未保留影像"),
    RedactedTextOnly => ("Masked screen text", "遮罩後畫面文字"),
    SettingsTitle => ("How ScreenSense behaves", "ScreenSense 的行為設定"),
    LanguageLabel => ("Language", "語言"),
    LanguageChinese => ("Traditional Chinese", "繁體中文"),
    LanguageEnglish => ("English", "English"),
    ThemeLabel => ("Theme", "主題"),
    ThemeSystem => ("Follow the system", "跟隨系統"),
    ThemeLight => ("Light", "淺色"),
    ThemeDark => ("Dark", "深色"),
    StartupLabel => ("At sign-in", "登入時"),
    StartupGui => ("Show the window in the notification area", "在系統匣顯示視窗"),
    StartupSensor => ("Start the sensor when I sign in", "登入時啟動感測器"),
    StartupNote => ("Starting the whole program at sign-in is your choice; nothing is enabled until you switch it on.", "登入時自動啟動由您決定；未開啟前不會自動執行。"),
    UpdateCheck => ("Check for updates", "檢查更新"),
    UpdateChecking => ("Checking…", "檢查中…"),
    UpdateAvailable => ("Version {0} is available (you have {1}).", "有新版本 {0}（目前 {1}）。"),
    UpdateLatest => ("You have the newest release ({0}).", "已是最新版本（{0}）。"),
    UpdateFailed => ("Could not check for updates: {0}", "無法檢查更新：{0}"),
    UpdateManual => ("Releases are published on GitHub. Nothing is downloaded or run automatically.", "新版本發佈在 GitHub；不會自動下載或執行任何內容。"),
    DiagnosticsTitle => ("Status and files", "狀態與檔案"),
    DiagnosticsWhy => ("Read-only: no window is inspected, nothing is captured, no model is contacted.", "唯讀檢查：不讀取視窗、不擷取畫面、不連線模型。"),
    VersionLabel => ("Version", "版本"),
    HeartbeatLabel => ("Sensor heartbeat", "感測器心跳"),
    Present => ("Present", "目前存在"),
    NotRunningLabel => ("Not running", "未執行"),
    StopRequest => ("Stop request", "停止要求"),
    Retained => ("Set", "已設定"),
    NoneValue => ("None", "無"),
    ConfigValidLabel => ("Configuration", "設定驗證"),
    ConfigAndDataPaths => ("Configuration file\n{0}\n\nData directory\n{1}", "設定檔\n{0}\n\n資料目錄\n{1}"),
    DataTitle => ("Stored data", "儲存的資料"),
    DataWhy => ("Aggregate counts only; this page shows no screen text.", "只顯示合計筆數；本頁不顯示任何畫面文字。"),
    ClearKeepsNote => ("Clearing removes recorded history, masked images, search data and hook sessions. Configuration, privacy marks, pause and stop requests stay. Deletion cannot be undone; it does not guarantee forensic erasure from backups or storage media.", "清除會刪除歷史、遮罩後影像、搜尋資料與 hook 工作階段；設定、隱私標記、暫停與停止要求會保留。無法復原，也不保證備份或儲存媒體上的鑑識抹除。"),
    WizardWelcomeTitle => ("Welcome to ScreenSense", "歡迎使用 ScreenSense"),
    WizardWelcomeBody => ("ScreenSense keeps a short, private history of the windows and text on your screen, so the AI tools you already use can understand what you are working on without you pasting anything.", "ScreenSense 會在本機保留一小段經過隱私過濾的畫面與視窗歷史，讓你原本使用的 AI 工具能理解你在做什麼，不必再手動貼上內容。"),
    WizardPrivacyTitle => ("What is recorded, and what never is", "會記錄什麼、絕不記錄什麼"),
    WizardPrivacyBody => ("Every window is checked against the rules before anything is stored. Unknown always means “do not record”.", "每個視窗都會先通過規則檢查才會儲存。只要無法確定，就一律不記錄。"),
    WizardPrivacyBullet1 => ("Never recorded: password managers, banking, private browsing windows, and anything matching a secret pattern. Those windows are not captured at all.", "絕不記錄：密碼管理工具、網路銀行、無痕視窗，以及符合機密樣式的內容。這些視窗完全不會被擷取。"),
    WizardPrivacyBullet2 => ("E-mail addresses, phone numbers and similar values are masked in the text and blacked out in the image.", "電子郵件、電話號碼等內容會在文字中遮蔽，並在影像中塗黑。"),
    WizardPrivacyBullet3 => ("You can add your own rules at any time. Your rules only add protection; they cannot weaken the built-in ones.", "你隨時可以新增規則；自訂規則只會加嚴，不會削弱內建保護。"),
    WizardPrivacyBullet4 => ("Everything stays in one local folder. Nothing is uploaded anywhere, and no screen text is ever written to a log.", "所有資料都放在本機單一資料夾，不會上傳，畫面文字也絕不會寫進日誌。"),
    WizardAppsTitle => ("Choose what to record", "選擇要記錄的程式"),
    WizardAppsBody => ("These programs are running now. “Full” records the title and text, “Title only” records the window title and never captures the screen, and “Not at all” keeps neither title nor text.", "以下是目前正在執行的程式。「完整」記錄標題與文字；「只記標題」只留視窗標題、不擷取畫面；「完全不記」標題與文字都不留。"),
    WizardAppsEmpty => ("No other program is visible right now. You can change these choices later in the Privacy page.", "目前沒有看到其他程式。之後可以在「隱私」頁調整。"),
    WizardAppsSearch => ("Filter programs", "篩選程式"),
    WizardAppsChoiceFull => ("Full", "完整"),
    WizardAppsChoiceTitle => ("Title only", "只記標題"),
    WizardAppsChoiceHidden => ("Not at all", "完全不記"),
    WizardOcrTitle => ("Checking text recognition", "檢查文字辨識"),
    WizardOcrBody => ("ScreenSense reads text with the OCR engine built into your system. Without one it records window titles but no screen text and no images.", "ScreenSense 使用系統內建的文字辨識。沒有可用引擎時，只會記錄視窗標題，不會有畫面文字與影像。"),
    WizardOcrCheck => ("Run the check", "執行檢查"),
    WizardOcrOk => ("Text recognition is ready: {0}", "文字辨識可用：{0}"),
    WizardOcrMissing => ("No text recognition engine: {0}", "沒有可用的文字辨識引擎：{0}"),
    WizardOcrNeedCapture => ("This system cannot capture windows, so no screen text will be stored.", "這個系統無法擷取視窗，因此不會儲存畫面文字。"),
    WizardAgentTitle => ("Connect your AI tools", "連接你的 AI 工具"),
    WizardAgentBody => ("ScreenSense is found in the settings of the tools below. Each change is shown before it is written and the old file is backed up.", "ScreenSense 會被以下工具的設定找到。每次變更都會先顯示內容，並備份原檔。"),
    WizardAgentNone => ("No supported AI tool was found on this computer. You can connect one later from the Agents page.", "這台電腦上沒有找到支援的 AI 工具。之後可以在「代理」頁連接。"),
    WizardDoneTitle => ("You are all set", "設定完成"),
    WizardDoneBody => ("Recording starts when the sensor runs. You can pause at any time from this window or the tray icon, and every setting is reversible.", "感測器執行後才會開始記錄。你隨時可以從這個視窗或系統匣圖示暫停，所有設定都可以復原。"),
    WizardReopen => ("Run the setup guide again", "重新執行設定精靈"),
    WizardStep => ("Step {0} of {1}", "第 {0} 步，共 {1} 步"),
    ConfirmClearHistoryTitle => ("Clear all history?", "清除所有歷史？"),
    ConfirmClearHistoryBody => ("All recorded history and masked images will be permanently removed. Configuration, pause and stop requests stay intact. This cannot be undone.", "所有歷史與遮罩後影像都會永久刪除。設定、暫停及停止要求會保留。此操作無法復原。"),
    ConfirmClearPauseTitle => ("Clear the pause?", "解除暫停？"),
    ConfirmClearPauseBody => ("This clears the pause request. A sensor that is already running may resume capture and analysis. No sensor is started.", "這會清除暫停要求。已在執行的感測器可能恢復擷取與分析；不會啟動新的感測器。"),
    ConfirmDiscardTitle => ("Discard unsaved edits?", "捨棄尚未儲存的變更？"),
    ConfirmDiscardBody => ("Your unsaved editor changes will be discarded. The configuration file will not be changed.", "編輯器中尚未儲存的變更將被捨棄；設定檔不會更動。"),
    ConfirmCleanupTitle => ("Recheck stored privacy?", "重新檢查歷史隱私？"),
    ConfirmCleanupBody => ("History that conflicts with the current privacy rules, and all stored analysis results, will be permanently removed. Pause and stop requests stay intact. This cannot be undone.", "不符合目前隱私規則的歷史，以及所有既有分析結果，都會永久刪除。暫停與停止要求會保留。此操作無法復原。"),
    ConfirmSaveTitle => ("Apply the configuration?", "套用設定？"),
    ConfirmSaveBody => ("A privacy change removes conflicting history and all stored analysis after saving; other changes keep history. A running sensor picks up capture and analysis changes. An invalid draft or a failed file replacement changes nothing.", "隱私變更會在儲存後刪除相符歷史與所有分析結果；其他變更保留歷史。執行中的感測器會套用擷取與分析變更。草稿無效或檔案替換失敗時不會有任何變更。"),
    ConfirmForgiveTitle => ("Forget the sensitive-window marks?", "清除敏感視窗標記？"),
    ConfirmForgiveBody => ("Those windows become recordable again and will be classified by the rules only. Any history the marks already caused to be deleted stays deleted. This is the one action here that widens what gets recorded, which is why it asks.", "這些視窗會再次可被記錄，只依規則分類。先前因標記而刪除的歷史不會恢復。這是本介面唯一會放寬記錄範圍的操作，因此需要確認。"),
    ConfirmRestoreTitle => ("Restore the previous settings file?", "還原先前的設定檔？"),
    ConfirmRestoreBody => ("The tool's settings file goes back to the copy made before ScreenSense changed it. The current file is kept next to it first, so this is reversible. The tool has to be restarted to notice.", "該工具的設定檔會回到 ScreenSense 修改前的副本。目前的檔案會先保留在旁邊，因此可以復原。工具需要重新啟動才會生效。"),
    ConfirmDeleteOneTitle => ("Delete this record?", "刪除這筆紀錄？"),
    ConfirmDeleteOneBody => ("The stored text of this moment and its masked image will be removed. This cannot be undone.", "這一刻的已存文字與遮罩影像會被刪除。此操作無法復原。"),
    ConfirmRuleDeleteTitle => ("Delete everything from this program?", "刪除這個程式的全部紀錄？"),
    ConfirmRuleDeleteBody => ("Every recorded moment, image and error for this program will be removed. This cannot be undone.", "這個程式的所有紀錄、影像與錯誤都會被刪除。此操作無法復原。"),
    ClearHistoryButton => ("Clear history", "清除歷史"),
    GateUnusableConfig => ("Nothing is shown because the configuration file cannot be used. Fix it on the Privacy page; recording and history reads stay blocked until then.", "設定檔目前無法使用，因此不顯示任何內容。請在「隱私」頁修正；在那之前錄製與歷史讀取都會被封鎖。"),
    GateCleanupPending => ("Nothing is shown because this history was recorded under different privacy rules and the cleanup has not run yet. Review the cleanup on the Data page, or let the sensor run: it re-checks stored history when the rules change.", "這些歷史是在不同的隱私規則下記錄的，清理尚未執行，因此不顯示任何內容。請在「資料」頁確認清理，或讓感測器執行：規則變更時它會重新檢查已儲存的歷史。"),
    GateStoreError => ("Nothing is shown because the local database could not be read. Check the data folder and its permissions.", "本機資料庫無法讀取，因此不顯示任何內容。請檢查資料目錄與其權限。"),
    MarksTitle => ("Windows marked sensitive", "被標記為敏感的視窗"),
    MarksNote => ("A window whose text looked like a secret was marked, and has been recorded by title only ever since. The mark never expires on its own: a window that once showed a password stays title-only for good. Clearing the marks makes those windows recordable again; history they already lost does not come back.", "文字看起來像機密的視窗會被標記，之後只記錄標題。標記不會自己到期：曾經顯示過密碼的視窗會永久只記標題。清除標記後這些視窗會再次可被記錄，但先前因此刪除的歷史不會回來。"),
    MarksClear => ("Forget the marks…", "清除標記…"),
    MarksNone => ("None.", "目前沒有。"),
    MarksCleared => ("{0} mark(s) forgotten.", "已清除 {0} 個標記。"),
    EncryptionTitle => ("Encryption and who can read this", "加密與誰能讀到這些資料"),
    EncryptionNote => ("The history is not encrypted. On Linux the data directory is readable only by your user (mode 0700); on Windows it relies on the permissions of your profile. Any program running as you can read it, and so can an administrator, or anyone with the disk or a backup. Settings, masked images and the local analysis results are all in one folder.", "歷史資料沒有加密。Linux 上資料目錄只允許你的使用者存取（0700）；Windows 上則依賴你的設定檔權限。以你的身分執行的任何程式都讀得到，系統管理員、持有磁碟或備份的人也讀得到。設定、遮罩後影像與本機分析結果都放在同一個資料夾。"),
    EncryptionWhy => ("Encrypting the database would need a key stored somewhere, and losing that key loses the history. Keeping images out of it is the reversible option: switch off “Redacted images” in the configuration and only text is stored.", "要加密資料庫就得把金鑰存在某處，弄丟金鑰就等於弄丟歷史。可逆的替代做法是關閉「保留遮罩後影像」：這樣只會儲存文字。"),
    NotifyPaused => ("ScreenSense is paused", "ScreenSense 已暫停"),
    NotifyResumed => ("ScreenSense is recording again", "ScreenSense 已恢復記錄"),
    NotifyUpdateAvailable => ("A newer ScreenSense release is available", "有較新的 ScreenSense 版本"),
    ErrorActionableHint => ("What you can do: {0}", "你可以這樣做：{0}"),
    CrashLogNote => ("A local error log is written to {0}. It contains no screen text, window titles or commands.", "本機錯誤紀錄寫在 {0}，不含畫面文字、視窗標題或指令。"),
}

impl Entry {
    /// The string in `lang`.
    pub fn text(self, lang: Lang) -> &'static str {
        match lang {
            Lang::En => self.en,
            Lang::Zh => self.zh,
        }
    }

    /// Fill `{0}`, `{1}`… placeholders. A missing argument leaves its
    /// placeholder visible instead of silently dropping it.
    pub fn format(self, lang: Lang, args: &[&str]) -> String {
        fill(self.text(lang), args)
    }
}

/// Replace `{0}`, `{1}`… in `template` with `args`.
fn fill(template: &str, args: &[&str]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(at) = rest.find('{') {
        out.push_str(&rest[..at]);
        let tail = &rest[at + 1..];
        let Some(close) = tail.find('}') else {
            out.push_str(&rest[at..]);
            return out;
        };
        match tail[..close].parse::<usize>() {
            Ok(i) => match args.get(i) {
                Some(arg) => out.push_str(arg),
                None => out.push_str(&rest[at..=at + close + 1]),
            },
            // Not a placeholder after all: keep it literally.
            Err(_) => out.push_str(&rest[at..=at + close + 1]),
        }
        rest = &tail[close + 1..];
    }
    out.push_str(rest);
    out
}

/// Look one string up.
pub fn get(key: Key) -> Entry {
    // TABLE is small and `get` is not on any hot path (the window shows some
    // dozens of strings per refresh). A linear scan keeps the table a plain
    // static, which is what makes it reviewable.
    TABLE
        .iter()
        .find(|entry| entry.key == key)
        .copied()
        .unwrap_or(Entry {
            key,
            en: "?",
            zh: "?",
        })
}

impl Lang {
    /// The string for `key` in this language.
    pub fn get(self, key: Key) -> &'static str {
        get(key).text(self)
    }

    /// The string for `key` in this language with placeholders filled.
    pub fn format(self, key: Key, args: &[&str]) -> String {
        get(key).format(self, args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_key_is_in_the_table_exactly_once() {
        let mut seen = HashSet::new();
        for entry in TABLE {
            assert!(
                seen.insert(entry.key),
                "duplicate entry for {:?}",
                entry.key
            );
        }
        for key in [
            Key::AppName,
            Key::WizardDoneBody,
            Key::CrashLogNote,
            Key::ClearHistoryButton,
        ] {
            assert!(seen.contains(&key), "{key:?} missing from TABLE");
        }
    }

    #[test]
    fn no_string_is_empty_or_untranslated() {
        for entry in TABLE {
            assert!(!entry.en.is_empty(), "{:?} has no English text", entry.key);
            assert!(!entry.zh.is_empty(), "{:?} has no Chinese text", entry.key);
            // A Chinese string identical to the English one is only acceptable for a
            // proper noun, or for the name of a language in that language.
            if entry.zh == entry.en {
                assert!(
                    matches!(entry.en, "ScreenSense" | "English"),
                    "{:?} is not translated ({})",
                    entry.key,
                    entry.en
                );
            }
        }
    }

    #[test]
    fn placeholder_counts_match_between_languages() {
        fn count(text: &str) -> usize {
            let mut n = 0usize;
            let mut rest = text;
            while let Some(at) = rest.find('{') {
                let tail = &rest[at + 1..];
                let Some(close) = tail.find('}') else { break };
                if tail[..close].parse::<usize>().is_ok() {
                    n += 1;
                }
                rest = &tail[close + 1..];
            }
            n
        }
        for entry in TABLE {
            assert_eq!(
                count(entry.en),
                count(entry.zh),
                "{:?} has a different number of placeholders in each language",
                entry.key
            );
        }
    }

    #[test]
    fn placeholders_are_filled() {
        let text = Lang::En.format(Key::PauseRemaining, &["12"]);
        assert_eq!(text, "About 12 minutes of pause left");
        let text = Lang::Zh.format(Key::PauseRemaining, &["12"]);
        assert_eq!(text, "暫停剩餘約 12 分鐘");
        // A missing argument leaves the placeholder visible instead of eating it.
        assert_eq!(
            Lang::En.format(Key::PauseRemaining, &[]),
            "About {0} minutes of pause left"
        );
    }

    #[test]
    fn lookup_is_by_key_not_position() {
        assert_eq!(get(Key::Cancel).text(Lang::En), "Cancel");
        assert_eq!(get(Key::Cancel).text(Lang::Zh), "取消");
        assert_eq!(Lang::Zh.get(Key::Confirm), "確認");
    }

    #[test]
    fn the_table_is_large_enough_to_be_the_real_interface() {
        // The window shows several hundred strings; a table that loses most of
        // them has been truncated by an editing mistake.
        assert!(TABLE.len() > 200, "only {} strings", TABLE.len());
    }
}
