import SwiftUI

struct MenuContentView: View {
    @ObservedObject var monitor: ADCMonitor
    @State private var showSettings: Bool = false

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            headerSection

            Divider()

            if let report = monitor.report {
                detailsSection(report: report)
            } else if monitor.isChecking {
                HStack(spacing: 8) {
                    ProgressView()
                        .controlSize(.small)
                    Text("認証状態を確認しています…")
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                }
                .padding(.vertical, 6)
            }

            if let error = monitor.lastError {
                Text(error)
                    .font(.caption)
                    .foregroundStyle(.red)
                    .fixedSize(horizontal: false, vertical: true)
            }

            Divider()

            actionsSection

            if showSettings {
                Divider()
                settingsSection
            }

            Divider()

            footerSection
        }
        .padding(14)
        .frame(width: 330)
    }

    private var headerSection: some View {
        HStack(spacing: 10) {
            Circle()
                .fill(statusColor)
                .frame(width: 10, height: 10)

            VStack(alignment: .leading, spacing: 2) {
                Text("Google Cloud Auth / ADC")
                    .font(.headline)
                Text(monitor.report?.status.labelJa ?? "未確認")
                    .font(.subheadline)
                    .foregroundStyle(statusColor)
            }

            Spacer()

            Button {
                Task { await monitor.checkNow() }
            } label: {
                if monitor.isChecking {
                    ProgressView()
                        .controlSize(.small)
                } else {
                    Image(systemName: "arrow.clockwise")
                }
            }
            .buttonStyle(.borderless)
            .help("今すぐ状態を再確認")
            .disabled(monitor.isChecking)
        }
    }

    @ViewBuilder
    private func detailsSection(report: StatusReport) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            infoRow(label: "Account", value: report.account ?? "(未設定)")
            infoRow(label: "Project", value: "\(report.project ?? "(未設定)") (\(report.activeConfig))")
            if let qp = report.quotaProject {
                infoRow(label: "Quota Proj", value: qp)
            }

            HStack {
                Text("ADC")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .frame(width: 78, alignment: .leading)
                statusBadge(for: report.adc.state)
                if let code = report.adc.errorCode {
                    Text(code)
                        .font(.caption2.monospaced())
                        .foregroundStyle(.secondary)
                }
            }

            if let cli = report.cli {
                HStack {
                    Text("gcloud CLI")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .frame(width: 78, alignment: .leading)
                    statusBadge(for: cli.state)
                    if let code = cli.errorCode {
                        Text(code)
                            .font(.caption2.monospaced())
                            .foregroundStyle(.secondary)
                    }
                }
            }

            if let rem = report.estimatedRemainingSeconds, report.sessionHours > 0 {
                let total = Double(report.sessionHours * 3600)
                let clamped = max(0.0, min(total, Double(rem)))
                VStack(alignment: .leading, spacing: 4) {
                    HStack {
                        Text("セッション推定残り")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                        Spacer()
                        Text(rem > 0 ? ADCMonitor.formatCompactDuration(seconds: rem) : "\(report.sessionHours)h 経過")
                            .font(.caption.monospacedDigit())
                            .foregroundStyle(rem > 1800 ? Color.primary : Color.orange)
                    }
                    ProgressView(value: clamped, total: total)
                        .tint(statusColor)
                }
                .padding(.top, 4)
            }
        }
    }

    private var actionsSection: some View {
        VStack(spacing: 8) {
            Button {
                monitor.reauthenticateInBrowser()
            } label: {
                HStack {
                    if monitor.isAuthenticating {
                        ProgressView()
                            .controlSize(.small)
                        Text("ブラウザで認証待機中…")
                    } else {
                        Image(systemName: "key.fill")
                        Text("ブラウザで再認証")
                    }
                }
                .lineLimit(1)
                .frame(maxWidth: .infinity)
            }
            .buttonStyle(.borderedProminent)
            .controlSize(.large)
            .disabled(monitor.isAuthenticating)
            .help("gcloud auth login --update-adc --force を実行して、セッションを新しく開始します")

            HStack(spacing: 8) {
                Button {
                    monitor.reauthenticateInTerminal()
                } label: {
                    Label("Terminalで実行", systemImage: "terminal")
                        .font(.caption)
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(.bordered)

                Button {
                    monitor.copyLoginCommand()
                } label: {
                    Label("コマンドをコピー", systemImage: "doc.on.doc")
                        .font(.caption)
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(.bordered)
            }

            Text("gcloud auth login --update-adc --force")
                .font(.caption2.monospaced())
                .foregroundStyle(.secondary)
                .lineLimit(1)
                .minimumScaleFactor(0.8)
                .textSelection(.enabled)
        }
    }

    private var settingsSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            Picker("セッション長", selection: $monitor.sessionHours) {
                Text("8時間").tag(8)
                Text("12時間").tag(12)
                Text("16時間 (GCP標準)").tag(16)
                Text("24時間").tag(24)
                Text("無期限 (カウント非表示)").tag(0)
            }
            .font(.caption)

            Picker("確認間隔", selection: $monitor.pollIntervalMinutes) {
                Text("1分").tag(1)
                Text("5分").tag(5)
                Text("10分").tag(10)
                Text("15分").tag(15)
            }
            .font(.caption)

            Toggle("メニューバーに残り時間を表示", isOn: $monitor.showRemainingInMenuBar)
                .font(.caption)

            Toggle("期限切れ時にmacOS通知を送る", isOn: $monitor.notificationsEnabled)
                .font(.caption)

            Toggle(
                "ログイン時に自動起動",
                isOn: Binding(
                    get: { monitor.launchAtLogin },
                    set: { _ in monitor.toggleLaunchAtLogin() }
                )
            )
            .font(.caption)
        }
    }

    private var footerSection: some View {
        HStack {
            Button {
                showSettings.toggle()
            } label: {
                Label("設定", systemImage: "gearshape")
                    .font(.caption)
            }
            .buttonStyle(.borderless)

            Spacer()

            Button("終了") {
                NSApplication.shared.terminate(nil)
            }
            .font(.caption)
            .buttonStyle(.borderless)
        }
    }

    private func infoRow(label: String, value: String) -> some View {
        HStack(alignment: .firstTextBaseline) {
            Text(label)
                .font(.caption)
                .foregroundStyle(.secondary)
                .frame(width: 78, alignment: .leading)
            Text(value)
                .font(.caption.monospaced())
                .lineLimit(1)
                .truncationMode(.middle)
        }
    }

    private func statusBadge(for state: HealthState) -> some View {
        Text(state.labelJa)
            .font(.caption2.weight(.semibold))
            .padding(.horizontal, 6)
            .padding(.vertical, 2)
            .background(color(for: state).opacity(0.16))
            .foregroundStyle(color(for: state))
            .clipShape(Capsule())
    }

    private var statusColor: Color {
        guard let state = monitor.report?.status else { return .secondary }
        return color(for: state)
    }

    private func color(for state: HealthState) -> Color {
        switch state {
        case .valid:
            return .green
        case .expiringSoon:
            return .orange
        case .expired:
            return .red
        case .missing, .error:
            return .secondary
        }
    }
}
