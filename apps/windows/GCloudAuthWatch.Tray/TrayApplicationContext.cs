using System.Diagnostics;
using System.Text;
using System.Text.Json;
using Microsoft.Win32;

namespace GCloudAuthWatch.Tray;

internal sealed class TrayApplicationContext : ApplicationContext
{
    private readonly SynchronizationContext _uiContext;
    private readonly NotifyIcon _notifyIcon;
    private readonly ContextMenuStrip _contextMenu;
    private readonly StatusFlyoutForm _flyout;
    private readonly System.Windows.Forms.Timer _pollTimer;
    private FileSystemWatcher? _gcloudWatcher;
    private CancellationTokenSource? _watcherDebounceCts;

    private UserSettings _settings;
    private StatusReport? _report;
    private HealthState? _lastNotifiedState;
    private bool _isChecking;
    private bool _isAuthenticating;
    private string? _lastError;

    public TrayApplicationContext()
    {
        _uiContext = SynchronizationContext.Current ?? new WindowsFormsSynchronizationContext();
        _settings = UserSettings.Load();

        _contextMenu = BuildContextMenu();
        _notifyIcon = new NotifyIcon
        {
            Icon = IconFactory.CreateStatusIcon(null, isBusy: true),
            Text = "GCloud Auth Watch: 確認中…",
            ContextMenuStrip = _contextMenu,
            Visible = true,
        };
        _notifyIcon.MouseUp += OnNotifyIconMouseUp;
        _notifyIcon.BalloonTipClicked += async (_, _) => await ReauthenticateInBrowserAsync();

        _flyout = new StatusFlyoutForm(this);

        _pollTimer = new System.Windows.Forms.Timer
        {
            Interval = Math.Max(1, _settings.PollIntervalMinutes) * 60_000,
        };
        _pollTimer.Tick += async (_, _) => await CheckNowAsync();
        _pollTimer.Start();

        SetupGcloudDirectoryWatcher();
        SystemEvents.PowerModeChanged += OnPowerModeChanged;

        _ = InitializeAsync();
    }

    private async Task InitializeAsync()
    {
        await LoadSharedConfigAsync();
        await CheckNowAsync();
    }

    /// <summary>
    /// Session length lives in the shared config.toml (`gcloud-auth-watch config`) so the tray,
    /// the shell prompt and the CLI always agree. On first launch after upgrading from v0.1.0,
    /// a value previously chosen in this tray is migrated into config.toml.
    /// </summary>
    private async Task LoadSharedConfigAsync()
    {
        string? helperExe = ResolveHelperBinary();
        if (helperExe is null)
        {
            return;
        }
        try
        {
            var result = await RunHelperProcessAsync(helperExe, ["config", "show", "--json"]);
            if (result.ExitCode != 0)
            {
                return;
            }
            using var doc = JsonDocument.Parse(result.Stdout);
            bool fileExists = doc.RootElement.GetProperty("file_exists").GetBoolean();
            int sharedHours = doc.RootElement.GetProperty("session_hours").GetInt32();
            if (!fileExists && _settings.SessionHours != sharedHours)
            {
                await RunHelperProcessAsync(
                    helperExe,
                    ["config", "set", "session-hours", _settings.SessionHours.ToString()]);
            }
            else
            {
                _settings.SessionHours = sharedHours;
                _settings.Save();
            }
        }
        catch
        {
            // Fall back to the locally stored value
        }
    }

    private async Task PersistSessionHoursAsync(int sessionHours)
    {
        string? helperExe = ResolveHelperBinary();
        if (helperExe is not null)
        {
            try
            {
                var result = await RunHelperProcessAsync(
                    helperExe,
                    ["config", "set", "session-hours", sessionHours.ToString()]);
                if (result.ExitCode != 0)
                {
                    _lastError = string.IsNullOrWhiteSpace(result.Stderr) ? "設定の保存に失敗しました" : result.Stderr.Trim();
                }
            }
            catch (Exception ex)
            {
                _lastError = ex.Message;
            }
        }
        await CheckNowAsync();
    }

    public async Task CheckNowAsync()
    {
        if (_isChecking)
        {
            return;
        }

        _isChecking = true;
        UpdateUiState();

        try
        {
            string? helperExe = ResolveHelperBinary();
            if (helperExe is null)
            {
                _lastError = "gcloud-auth-watch.exe が見つかりません (scripts/package-windows.ps1 でビルドしてください)";
                return;
            }

            var result = await RunHelperProcessAsync(
                helperExe,
                // Session length / warning threshold come from the shared config.toml.
                ["status", "--json", "--write-cache"]);

            var parsed = JsonSerializer.Deserialize<StatusReport>(result.Stdout);
            if (parsed is not null)
            {
                _report = parsed;
                _lastError = null;
                HandleStateNotification(parsed);
            }
            else
            {
                string err = result.Stderr.Trim();
                _lastError = string.IsNullOrEmpty(err) ? "ステータス JSON の解析に失敗しました" : err;
            }
        }
        catch (Exception ex)
        {
            _lastError = ex.Message;
        }
        finally
        {
            _isChecking = false;
            UpdateUiState();
        }
    }

    public async Task ReauthenticateInBrowserAsync()
    {
        if (_isAuthenticating)
        {
            return;
        }

        string? helperExe = ResolveHelperBinary();
        if (helperExe is null)
        {
            _lastError = "gcloud-auth-watch.exe が見つかりません";
            UpdateUiState();
            return;
        }

        _isAuthenticating = true;
        _lastError = null;
        UpdateUiState();

        try
        {
            var args = new List<string> { "login" };
            if (!string.IsNullOrWhiteSpace(_report?.Account))
            {
                args.Add("--account");
                args.Add(_report.Account);
            }

            var result = await RunHelperProcessAsync(helperExe, args);
            if (result.ExitCode != 0)
            {
                string err = result.Stderr.Trim();
                _lastError = string.IsNullOrEmpty(err)
                    ? $"再認証が中断されたか失敗しました (コード {result.ExitCode})"
                    : err;
            }
        }
        catch (Exception ex)
        {
            _lastError = ex.Message;
        }
        finally
        {
            _isAuthenticating = false;
            await CheckNowAsync();
        }
    }

    public void ReauthenticateInTerminal()
    {
        try
        {
            // Prefer Windows Terminal (wt.exe) if installed, falling back to PowerShell
            string wtPath = Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                @"Microsoft\WindowsApps\wt.exe");

            if (File.Exists(wtPath))
            {
                Process.Start(new ProcessStartInfo
                {
                    FileName = wtPath,
                    Arguments = "powershell -NoExit -Command \"gcloud auth login --update-adc --force\"",
                    UseShellExecute = true,
                });
            }
            else
            {
                Process.Start(new ProcessStartInfo
                {
                    FileName = "powershell.exe",
                    Arguments = "-NoExit -Command \"gcloud auth login --update-adc --force\"",
                    UseShellExecute = true,
                });
            }
        }
        catch (Exception ex)
        {
            _lastError = $"ターミナルの起動に失敗しました: {ex.Message}";
            UpdateUiState();
        }
    }

    public void CopyLoginCommand()
    {
        try
        {
            Clipboard.SetText("gcloud auth login --update-adc --force");
        }
        catch
        {
            // Ignore transient clipboard lock
        }
    }

    public void UpdateSettings(int sessionHours, int pollMinutes, bool notificationsEnabled)
    {
        bool sessionChanged = _settings.SessionHours != sessionHours;
        _settings.SessionHours = sessionHours;
        _settings.PollIntervalMinutes = Math.Max(1, pollMinutes);
        _settings.NotificationsEnabled = notificationsEnabled;
        _settings.Save();

        _pollTimer.Interval = _settings.PollIntervalMinutes * 60_000;

        if (sessionChanged)
        {
            _ = PersistSessionHoursAsync(sessionHours);
        }
    }

    public void ExitApp()
    {
        _notifyIcon.Visible = false;
        ExitThread();
    }

    protected override void Dispose(bool disposing)
    {
        if (disposing)
        {
            SystemEvents.PowerModeChanged -= OnPowerModeChanged;
            _watcherDebounceCts?.Cancel();
            _watcherDebounceCts?.Dispose();
            _gcloudWatcher?.Dispose();
            _pollTimer.Dispose();
            _flyout.Dispose();
            _contextMenu.Dispose();

            Icon? oldIcon = _notifyIcon.Icon;
            _notifyIcon.Visible = false;
            _notifyIcon.Dispose();
            oldIcon?.Dispose();
        }
        base.Dispose(disposing);
    }

    private ContextMenuStrip BuildContextMenu()
    {
        var menu = new ContextMenuStrip();
        menu.Items.Add("状態パネルを表示", null, (_, _) => _flyout.ShowNearTray());
        menu.Items.Add("今すぐ再確認", null, async (_, _) => await CheckNowAsync());
        menu.Items.Add(new ToolStripSeparator());
        menu.Items.Add("再認証 (gcloud auth login --update-adc --force)", null, async (_, _) => await ReauthenticateInBrowserAsync());
        menu.Items.Add("Terminalで再認証を開く", null, (_, _) => ReauthenticateInTerminal());
        menu.Items.Add("コマンドをコピー", null, (_, _) => CopyLoginCommand());
        menu.Items.Add(new ToolStripSeparator());
        menu.Items.Add("終了", null, (_, _) => ExitApp());
        return menu;
    }

    private void OnNotifyIconMouseUp(object? sender, MouseEventArgs e)
    {
        if (e.Button == MouseButtons.Left)
        {
            if (_flyout.Visible)
            {
                _flyout.Hide();
            }
            else
            {
                _flyout.RefreshView(_report, _isChecking, _isAuthenticating, _lastError, _settings);
                _flyout.ShowNearTray();
            }
        }
    }

    private void OnPowerModeChanged(object sender, PowerModeChangedEventArgs e)
    {
        if (e.Mode == PowerModes.Resume)
        {
            _uiContext.Post(async _ =>
            {
                await Task.Delay(2500);
                await CheckNowAsync();
            }, null);
        }
    }

    private void SetupGcloudDirectoryWatcher()
    {
        string configDir = Environment.GetEnvironmentVariable("CLOUDSDK_CONFIG") is { Length: > 0 } custom
            ? custom
            : Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "gcloud");

        try
        {
            Directory.CreateDirectory(configDir);
            _gcloudWatcher = new FileSystemWatcher(configDir)
            {
                NotifyFilter = NotifyFilters.LastWrite | NotifyFilters.FileName | NotifyFilters.CreationTime,
                IncludeSubdirectories = true,
                EnableRaisingEvents = true,
            };

            FileSystemEventHandler handler = (_, _) => ScheduleDebouncedCheck();
            RenamedEventHandler renamedHandler = (_, _) => ScheduleDebouncedCheck();

            _gcloudWatcher.Changed += handler;
            _gcloudWatcher.Created += handler;
            _gcloudWatcher.Deleted += handler;
            _gcloudWatcher.Renamed += renamedHandler;
        }
        catch
        {
            // Non-fatal if directory cannot be watched yet
        }
    }

    private void ScheduleDebouncedCheck()
    {
        _uiContext.Post(async _ =>
        {
            _watcherDebounceCts?.Cancel();
            _watcherDebounceCts?.Dispose();
            var cts = new CancellationTokenSource();
            _watcherDebounceCts = cts;

            try
            {
                await Task.Delay(1500, cts.Token);
                await CheckNowAsync();
            }
            catch (TaskCanceledException)
            {
                // Superseded by newer file event
            }
        }, null);
    }

    private void HandleStateNotification(StatusReport report)
    {
        var current = report.ParsedStatus;
        if (current == HealthState.Valid)
        {
            _lastNotifiedState = HealthState.Valid;
            return;
        }

        if (!_settings.NotificationsEnabled || current == _lastNotifiedState)
        {
            return;
        }

        string account = report.Account ?? "Google Cloud";
        if (current == HealthState.Expired)
        {
            _lastNotifiedState = HealthState.Expired;
            _notifyIcon.ShowBalloonTip(
                6000,
                "gcloud / ADC の認証期限が切れました",
                $"{account} のセッションが失効しました。クリックして再認証 (--update-adc) できます。",
                ToolTipIcon.Error);
        }
        else if (current == HealthState.ExpiringSoon)
        {
            _lastNotifiedState = HealthState.ExpiringSoon;
            string rem = report.EstimatedRemainingSeconds is int s
                ? StatusReport.FormatCompactDuration(s)
                : "残りわずか";
            _notifyIcon.ShowBalloonTip(
                5000,
                $"gcloud / ADC の期限が近づいています ({rem})",
                $"{account} のセッション有効期限が近づいています。",
                ToolTipIcon.Warning);
        }
    }

    private void UpdateUiState()
    {
        Icon? previous = _notifyIcon.Icon;
        _notifyIcon.Icon = IconFactory.CreateStatusIcon(
            _report?.ParsedStatus,
            isBusy: _isChecking || _isAuthenticating);
        previous?.Dispose();

        string tooltip = BuildTooltipText();
        // NotifyIcon.Text must stay safely under the Win32 szTip length limit
        _notifyIcon.Text = tooltip.Length > 60 ? tooltip[..59] + "…" : tooltip;

        if (_flyout.Visible)
        {
            _flyout.RefreshView(_report, _isChecking, _isAuthenticating, _lastError, _settings);
        }
    }

    private string BuildTooltipText()
    {
        if (_isAuthenticating)
        {
            return "GCloud Auth: 認証待機中…";
        }
        if (_report is null)
        {
            return _isChecking ? "GCloud Auth: 確認中…" : "GCloud Auth: 未確認";
        }

        string proj = _report.Project ?? "gcloud";
        var state = _report.ParsedStatus;
        if (state is HealthState.Valid or HealthState.ExpiringSoon &&
            _report.EstimatedRemainingSeconds is int rem && rem > 0)
        {
            return $"GCloud ({proj}): {state.ToJapaneseLabel()} {StatusReport.FormatCompactDuration(rem)}";
        }
        return $"GCloud ({proj}): {state.ToJapaneseLabel()}";
    }

    private static string? ResolveHelperBinary()
    {
        if (Environment.GetEnvironmentVariable("GCLOUD_AUTH_WATCH_BIN") is { Length: > 0 } envBin &&
            File.Exists(envBin))
        {
            return envBin;
        }

        string baseDir = AppContext.BaseDirectory;
        string bundled = Path.Combine(baseDir, "gcloud-auth-watch.exe");
        if (File.Exists(bundled))
        {
            return bundled;
        }

        string userCargo = Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.UserProfile),
            @".cargo\bin\gcloud-auth-watch.exe");

        string[] devCandidates =
        [
            Path.GetFullPath(Path.Combine(baseDir, @"..\..\..\..\..\target\release\gcloud-auth-watch.exe")),
            Path.GetFullPath(Path.Combine(baseDir, @"..\..\..\..\..\target\debug\gcloud-auth-watch.exe")),
            Path.GetFullPath(Path.Combine(baseDir, @"..\..\..\..\..\..\target\release\gcloud-auth-watch.exe")),
            userCargo,
        ];

        foreach (string path in devCandidates)
        {
            if (File.Exists(path))
            {
                return path;
            }
        }

        if (Environment.GetEnvironmentVariable("PATH") is string pathEnv)
        {
            foreach (string dir in pathEnv.Split(Path.PathSeparator, StringSplitOptions.RemoveEmptyEntries))
            {
                string candidate = Path.Combine(dir, "gcloud-auth-watch.exe");
                if (File.Exists(candidate))
                {
                    return candidate;
                }
            }
        }

        return null;
    }

    private sealed record ProcessResult(int ExitCode, string Stdout, string Stderr);

    private static async Task<ProcessResult> RunHelperProcessAsync(string executable, IReadOnlyList<string> args)
    {
        var psi = new ProcessStartInfo
        {
            FileName = executable,
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            StandardOutputEncoding = Encoding.UTF8,
            StandardErrorEncoding = Encoding.UTF8,
        };
        foreach (string a in args)
        {
            psi.ArgumentList.Add(a);
        }

        using var proc = new Process { StartInfo = psi };
        proc.Start();

        Task<string> stdoutTask = proc.StandardOutput.ReadToEndAsync();
        Task<string> stderrTask = proc.StandardError.ReadToEndAsync();
        await Task.WhenAll(stdoutTask, stderrTask, proc.WaitForExitAsync());

        return new ProcessResult(proc.ExitCode, await stdoutTask, await stderrTask);
    }
}
