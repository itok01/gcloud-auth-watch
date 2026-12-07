import AppKit
import Combine
import Foundation
import ServiceManagement
import UserNotifications

@MainActor
final class ADCMonitor: ObservableObject {
    @Published private(set) var report: StatusReport?
    @Published private(set) var isChecking: Bool = false
    @Published private(set) var isAuthenticating: Bool = false
    @Published private(set) var lastError: String?

    /// Mirrors `session_hours` in the shared config.toml (`gcloud-auth-watch config`), so the
    /// menu bar, the shell prompt and the CLI always use the same session length.
    @Published var sessionHours: Int = 16 {
        didSet {
            guard !isApplyingSharedConfig, oldValue != sessionHours else { return }
            let value = sessionHours
            Task { await self.persistSessionHours(value) }
        }
    }
    private var isApplyingSharedConfig = false

    @Published var pollIntervalMinutes: Int {
        didSet {
            UserDefaults.standard.set(pollIntervalMinutes, forKey: "pollIntervalMinutes")
            restartPollingTimer()
        }
    }

    @Published var showRemainingInMenuBar: Bool {
        didSet {
            UserDefaults.standard.set(showRemainingInMenuBar, forKey: "showRemainingInMenuBar")
        }
    }

    @Published var notificationsEnabled: Bool {
        didSet {
            UserDefaults.standard.set(notificationsEnabled, forKey: "notificationsEnabled")
            if notificationsEnabled {
                requestNotificationPermissionIfPossible()
            }
        }
    }

    @Published private(set) var launchAtLogin: Bool = false

    private var pollTimer: Timer?
    private var directoryWatcher: DispatchSourceFileSystemObject?
    private var directoryFD: Int32 = -1
    private var debounceTask: Task<Void, Never>?
    private var wakeObserver: NSObjectProtocol?
    private var lastNotifiedState: HealthState?

    init() {
        let defaults = UserDefaults.standard
        defaults.register(defaults: [
            "pollIntervalMinutes": 5,
            "showRemainingInMenuBar": true,
            "notificationsEnabled": true
        ])

        let savedPoll = defaults.integer(forKey: "pollIntervalMinutes")
        self.pollIntervalMinutes = savedPoll > 0 ? savedPoll : 5
        self.showRemainingInMenuBar = defaults.bool(forKey: "showRemainingInMenuBar")
        self.notificationsEnabled = defaults.bool(forKey: "notificationsEnabled")
        self.launchAtLogin = (SMAppService.mainApp.status == .enabled)

        if notificationsEnabled {
            requestNotificationPermissionIfPossible()
        }

        setupWakeObserver()
        setupGcloudDirectoryWatcher()
        restartPollingTimer()

        Task {
            await loadSharedConfig()
            await checkNow()
        }
    }

    private struct SharedConfigDTO: Decodable {
        let fileExists: Bool
        let sessionHours: Int
    }

    /// Loads `session_hours` from config.toml. On first launch after upgrading from v0.1.0,
    /// migrates a value previously chosen in this app (UserDefaults) into config.toml.
    private func loadSharedConfig() async {
        guard let helperPath = Self.resolveHelperBinary() else { return }
        let result = await Self.runProcess(executable: helperPath, arguments: ["config", "show", "--json"])
        guard case .success(let out) = result, out.exitCode == 0,
              let data = out.stdout.data(using: .utf8) else { return }
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        guard let cfg = try? decoder.decode(SharedConfigDTO.self, from: data) else { return }

        let legacyKey = "sessionHours"
        if !cfg.fileExists, let legacy = UserDefaults.standard.object(forKey: legacyKey) as? Int,
           legacy != cfg.sessionHours {
            UserDefaults.standard.removeObject(forKey: legacyKey)
            sessionHours = legacy  // didSet persists it to config.toml
            return
        }
        UserDefaults.standard.removeObject(forKey: legacyKey)
        isApplyingSharedConfig = true
        sessionHours = cfg.sessionHours
        isApplyingSharedConfig = false
    }

    private func persistSessionHours(_ hours: Int) async {
        guard let helperPath = Self.resolveHelperBinary() else { return }
        let result = await Self.runProcess(
            executable: helperPath,
            arguments: ["config", "set", "session-hours", String(hours)]
        )
        if case .success(let out) = result, out.exitCode != 0 {
            let msg = out.stderr.trimmingCharacters(in: .whitespacesAndNewlines)
            lastError = msg.isEmpty ? "設定の保存に失敗しました" : msg
        }
        await checkNow()
    }

    var menuBarSymbolName: String {
        if isAuthenticating {
            return "arrow.triangle.2.circlepath.icloud.fill"
        }
        guard let report else {
            return isChecking ? "arrow.triangle.2.circlepath.icloud.fill" : "icloud.fill"
        }
        switch report.status {
        case .valid:
            return "checkmark.icloud.fill"
        case .expiringSoon:
            return "exclamationmark.icloud.fill"
        case .expired:
            return "xmark.icloud.fill"
        case .missing:
            return "icloud.slash.fill"
        case .error:
            return "exclamationmark.icloud.fill"
        }
    }

    var menuBarLabelText: String {
        if isAuthenticating {
            return "認証中…"
        }
        guard let report else { return "" }
        switch report.status {
        case .expired:
            return "期限切れ"
        case .missing:
            return "未認証"
        case .expiringSoon, .valid:
            guard showRemainingInMenuBar,
                  let rem = report.estimatedRemainingSeconds,
                  rem > 0 else {
                return ""
            }
            return Self.formatCompactDuration(seconds: rem)
        case .error:
            return ""
        }
    }

    func toggleLaunchAtLogin() {
        guard isBundledApp else {
            lastError = "ログイン時起動は .app バンドル (make install-macos) 実行時に有効化できます"
            return
        }
        do {
            if SMAppService.mainApp.status == .enabled {
                try SMAppService.mainApp.unregister()
            } else {
                try SMAppService.mainApp.register()
            }
            launchAtLogin = (SMAppService.mainApp.status == .enabled)
            lastError = nil
        } catch {
            lastError = "ログイン時起動の設定に失敗しました: \(error.localizedDescription)"
        }
    }

    func checkNow() async {
        guard !isChecking else { return }
        isChecking = true
        defer { isChecking = false }

        guard let helperPath = Self.resolveHelperBinary() else {
            lastError = "gcloud-auth-watch バイナリが見つかりません (`make macos-app` でビルドしてください)"
            return
        }

        // `--write-cache` keeps ~/.cache/gcloud-auth-watch/status.json up to date for Zsh/Bash prompts!
        // Session length / warning threshold come from the shared config.toml.
        let result = await Self.runProcess(
            executable: helperPath,
            arguments: ["status", "--json", "--write-cache"]
        )

        switch result {
        case .success(let output):
            let decoder = JSONDecoder()
            decoder.keyDecodingStrategy = .convertFromSnakeCase
            if let data = output.stdout.data(using: .utf8),
               let decoded = try? decoder.decode(StatusReport.self, from: data) {
                self.report = decoded
                self.lastError = nil
                handleStateTransitionNotification(newReport: decoded)
            } else {
                let errText = output.stderr.trimmingCharacters(in: .whitespacesAndNewlines)
                self.lastError = errText.isEmpty ? "ステータスのJSON解析に失敗しました" : errText
            }
        case .failure(let error):
            self.lastError = error.localizedDescription
        }
    }

    func reauthenticateInBrowser() {
        guard !isAuthenticating else { return }
        guard let helperPath = Self.resolveHelperBinary() else {
            lastError = "gcloud-auth-watch バイナリが見つかりません"
            return
        }

        isAuthenticating = true
        lastError = nil
        let account = report?.account

        Task {
            var args = ["login"]
            if let account, !account.isEmpty {
                args.append(contentsOf: ["--account", account])
            }
            let result = await Self.runProcess(executable: helperPath, arguments: args)
            self.isAuthenticating = false

            switch result {
            case .success(let out) where out.exitCode == 0:
                await self.checkNow()
            case .success(let out):
                let msg = out.stderr.trimmingCharacters(in: .whitespacesAndNewlines)
                self.lastError = msg.isEmpty
                    ? "再認証が中断されたか失敗しました (終了コード \(out.exitCode))"
                    : msg
                await self.checkNow()
            case .failure(let err):
                self.lastError = err.localizedDescription
            }
        }
    }

    func reauthenticateInTerminal() {
        let cmd = "gcloud auth login --update-adc --force"
        let script = """
        tell application "Terminal"
            activate
            do script "\(cmd)"
        end tell
        """
        Task.detached(priority: .userInitiated) {
            let proc = Process()
            proc.executableURL = URL(fileURLWithPath: "/usr/bin/osascript")
            proc.arguments = ["-e", script]
            try? proc.run()
            proc.waitUntilExit()
        }
    }

    func copyLoginCommand() {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString("gcloud auth login --update-adc --force", forType: .string)
    }

    private func restartPollingTimer() {
        pollTimer?.invalidate()
        let interval = TimeInterval(max(1, pollIntervalMinutes) * 60)
        pollTimer = Timer.scheduledTimer(withTimeInterval: interval, repeats: true) { [weak self] _ in
            Task { @MainActor [weak self] in
                await self?.checkNow()
            }
        }
    }

    private func setupWakeObserver() {
        wakeObserver = NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.didWakeNotification,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                try? await Task.sleep(nanoseconds: 2_000_000_000)
                await self?.checkNow()
            }
        }
    }

    private func setupGcloudDirectoryWatcher() {
        let configDir: String
        if let custom = ProcessInfo.processInfo.environment["CLOUDSDK_CONFIG"], !custom.isEmpty {
            configDir = custom
        } else {
            configDir = (NSHomeDirectory() as NSString).appendingPathComponent(".config/gcloud")
        }

        try? FileManager.default.createDirectory(
            atPath: configDir,
            withIntermediateDirectories: true
        )

        let fd = open(configDir, O_EVTONLY)
        guard fd >= 0 else { return }
        self.directoryFD = fd

        let source = DispatchSource.makeFileSystemObjectSource(
            fileDescriptor: fd,
            eventMask: [.write, .rename, .delete, .attrib],
            queue: .main
        )

        source.setEventHandler { [weak self] in
            guard let self else { return }
            self.debounceTask?.cancel()
            self.debounceTask = Task { @MainActor [weak self] in
                try? await Task.sleep(nanoseconds: 1_500_000_000)
                guard !Task.isCancelled else { return }
                await self?.checkNow()
            }
        }

        source.setCancelHandler {
            close(fd)
        }

        source.resume()
        self.directoryWatcher = source
    }

    private var isBundledApp: Bool {
        Bundle.main.bundleIdentifier != nil && Bundle.main.bundleURL.pathExtension == "app"
    }

    private func requestNotificationPermissionIfPossible() {
        guard isBundledApp else { return }
        UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound]) { _, _ in }
    }

    private func handleStateTransitionNotification(newReport: StatusReport) {
        let newState = newReport.status
        if newState == .valid {
            lastNotifiedState = .valid
            return
        }

        guard notificationsEnabled else { return }
        guard newState != lastNotifiedState else { return }

        let accountText = newReport.account ?? "Google Cloud"
        switch newState {
        case .expired:
            lastNotifiedState = .expired
            sendNotification(
                title: "gcloud / ADC の認証期限が切れました",
                body: "\(accountText) のセッションが失効しました。メニューバーから再認証 (`--update-adc`) を実行できます。"
            )
        case .expiringSoon:
            lastNotifiedState = .expiringSoon
            let remText = newReport.estimatedRemainingSeconds.map(Self.formatCompactDuration) ?? "残りわずか"
            sendNotification(
                title: "gcloud / ADC の期限が近づいています (\(remText))",
                body: "\(accountText) のセッション有効期限が近づいています。"
            )
        default:
            break
        }
    }

    private func sendNotification(title: String, body: String) {
        if isBundledApp {
            let content = UNMutableNotificationContent()
            content.title = title
            content.body = body
            content.sound = .default

            let req = UNNotificationRequest(
                identifier: "gcloud-auth-watch-\(UUID().uuidString)",
                content: content,
                trigger: nil
            )
            UNUserNotificationCenter.current().add(req)
        } else {
            let safeTitle = title.replacingOccurrences(of: "\"", with: "\\\"")
            let safeBody = body.replacingOccurrences(of: "\"", with: "\\\"")
            Task.detached(priority: .utility) {
                let proc = Process()
                proc.executableURL = URL(fileURLWithPath: "/usr/bin/osascript")
                proc.arguments = ["-e", "display notification \"\(safeBody)\" with title \"\(safeTitle)\""]
                try? proc.run()
                proc.waitUntilExit()
            }
        }
    }

    struct ProcessOutput: Sendable {
        let exitCode: Int32
        let stdout: String
        let stderr: String
    }

    private static func resolveHelperBinary() -> String? {
        if let envBin = ProcessInfo.processInfo.environment["GCLOUD_AUTH_WATCH_BIN"],
           FileManager.default.isExecutableFile(atPath: envBin) {
            return envBin
        }

        if let bundled = Bundle.main.url(forResource: "gcloud-auth-watch", withExtension: nil)?.path,
           FileManager.default.isExecutableFile(atPath: bundled) {
            return bundled
        }

        let cwd = FileManager.default.currentDirectoryPath
        let home = NSHomeDirectory()
        let devCandidates = [
            "\(cwd)/../../target/release/gcloud-auth-watch",
            "\(cwd)/../../target/debug/gcloud-auth-watch",
            "\(cwd)/target/release/gcloud-auth-watch",
            "\(cwd)/target/debug/gcloud-auth-watch",
            "\(home)/.cargo/bin/gcloud-auth-watch",
            "/opt/homebrew/bin/gcloud-auth-watch",
            "/usr/local/bin/gcloud-auth-watch"
        ]
        for path in devCandidates where FileManager.default.isExecutableFile(atPath: path) {
            return path
        }
        return nil
    }

    private static func runProcess(
        executable: String,
        arguments: [String]
    ) async -> Result<ProcessOutput, Error> {
        await Task.detached(priority: .utility) {
            do {
                let proc = Process()
                proc.executableURL = URL(fileURLWithPath: executable)
                proc.arguments = arguments

                let outPipe = Pipe()
                let errPipe = Pipe()
                proc.standardOutput = outPipe
                proc.standardError = errPipe

                try proc.run()

                let outData = outPipe.fileHandleForReading.readDataToEndOfFile()
                let errData = errPipe.fileHandleForReading.readDataToEndOfFile()
                proc.waitUntilExit()

                return .success(
                    ProcessOutput(
                        exitCode: proc.terminationStatus,
                        stdout: String(data: outData, encoding: .utf8) ?? "",
                        stderr: String(data: errData, encoding: .utf8) ?? ""
                    )
                )
            } catch {
                return .failure(error)
            }
        }.value
    }

    static func formatCompactDuration(seconds: Int) -> String {
        if seconds <= 0 { return "0m" }
        let totalMins = (seconds + 59) / 60
        let hours = totalMins / 60
        let mins = totalMins % 60
        if hours > 0 {
            return String(format: "%dh%02dm", hours, mins)
        }
        return "\(mins)m"
    }
}
