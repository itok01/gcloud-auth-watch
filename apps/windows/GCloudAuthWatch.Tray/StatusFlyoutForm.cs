namespace GCloudAuthWatch.Tray;

internal sealed class StatusFlyoutForm : Form
{
    private readonly TrayApplicationContext _controller;

    private readonly Label _statusLabel;
    private readonly Button _refreshButton;
    private readonly Label _accountValue;
    private readonly Label _projectValue;
    private readonly Label _quotaValue;
    private readonly Label _adcBadge;
    private readonly Label _cliBadge;
    private readonly Label _remainingLabel;
    private readonly ProgressBar _remainingBar;
    private readonly Label _errorLabel;
    private readonly Button _reauthButton;
    private readonly ComboBox _sessionHoursCombo;
    private readonly ComboBox _pollIntervalCombo;
    private readonly CheckBox _notifyCheck;
    private readonly CheckBox _startupCheck;
    private bool _suppressSettingEvents;

    private static readonly int[] SessionHourChoices = [8, 12, 16, 24, 0];
    private static readonly int[] PollMinuteChoices = [1, 5, 10, 15];

    public StatusFlyoutForm(TrayApplicationContext controller)
    {
        _controller = controller;

        Text = "GCloud Auth Watch";
        FormBorderStyle = FormBorderStyle.FixedSingle;
        ControlBox = false;
        MaximizeBox = false;
        MinimizeBox = false;
        ShowInTaskbar = false;
        StartPosition = FormStartPosition.Manual;
        TopMost = true;
        BackColor = Color.FromArgb(250, 250, 252);
        Font = new Font("Yu Gothic UI", 9.25f, FontStyle.Regular);
        AutoSize = true;
        AutoSizeMode = AutoSizeMode.GrowAndShrink;
        Padding = new Padding(14);

        var root = new TableLayoutPanel
        {
            ColumnCount = 1,
            AutoSize = true,
            AutoSizeMode = AutoSizeMode.GrowAndShrink,
            Dock = DockStyle.Fill,
            MinimumSize = new Size(340, 0),
            MaximumSize = new Size(360, 0),
        };
        root.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100f));

        // 1. Header
        var header = new TableLayoutPanel
        {
            ColumnCount = 2,
            AutoSize = true,
            Dock = DockStyle.Fill,
            Margin = new Padding(0, 0, 0, 8),
        };
        header.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100f));
        header.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));

        var titleStack = new FlowLayoutPanel
        {
            FlowDirection = FlowDirection.TopDown,
            AutoSize = true,
            WrapContents = false,
            Margin = Padding.Empty,
        };
        var appTitle = new Label
        {
            Text = "Google Cloud Auth / ADC",
            Font = new Font(Font.FontFamily, 10.5f, FontStyle.Bold),
            AutoSize = true,
            Margin = new Padding(0, 0, 0, 2),
        };
        _statusLabel = new Label
        {
            Text = "確認中…",
            Font = new Font(Font.FontFamily, 9.25f, FontStyle.Bold),
            ForeColor = Color.FromArgb(107, 114, 128),
            AutoSize = true,
            Margin = Padding.Empty,
        };
        titleStack.Controls.Add(appTitle);
        titleStack.Controls.Add(_statusLabel);

        _refreshButton = new Button
        {
            Text = "再確認",
            AutoSize = true,
            FlatStyle = FlatStyle.System,
            Margin = new Padding(6, 2, 0, 0),
        };
        _refreshButton.Click += async (_, _) => await _controller.CheckNowAsync();

        header.Controls.Add(titleStack, 0, 0);
        header.Controls.Add(_refreshButton, 1, 0);
        root.Controls.Add(header);

        // 2. Details grid
        var grid = new TableLayoutPanel
        {
            ColumnCount = 2,
            AutoSize = true,
            Dock = DockStyle.Fill,
            Margin = new Padding(0, 4, 0, 8),
        };
        grid.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 88f));
        grid.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100f));

        _accountValue = CreateValueLabel();
        _projectValue = CreateValueLabel();
        _quotaValue = CreateValueLabel();
        _adcBadge = CreateValueLabel(bold: true);
        _cliBadge = CreateValueLabel(bold: true);

        AddGridRow(grid, 0, "Account", _accountValue);
        AddGridRow(grid, 1, "Project", _projectValue);
        AddGridRow(grid, 2, "Quota Proj", _quotaValue);
        AddGridRow(grid, 3, "ADC", _adcBadge);
        AddGridRow(grid, 4, "gcloud CLI", _cliBadge);
        root.Controls.Add(grid);

        // 3. Session Remaining
        _remainingLabel = new Label
        {
            Text = "セッション推定残り: --",
            AutoSize = true,
            ForeColor = Color.FromArgb(75, 85, 99),
            Margin = new Padding(0, 2, 0, 4),
        };
        _remainingBar = new ProgressBar
        {
            Minimum = 0,
            Maximum = 100,
            Value = 0,
            Height = 10,
            Dock = DockStyle.Fill,
            Margin = new Padding(0, 0, 0, 8),
        };
        root.Controls.Add(_remainingLabel);
        root.Controls.Add(_remainingBar);

        // Error label (hidden when empty)
        _errorLabel = new Label
        {
            Text = string.Empty,
            ForeColor = Color.FromArgb(220, 38, 38),
            AutoSize = true,
            MaximumSize = new Size(330, 0),
            Visible = false,
            Margin = new Padding(0, 0, 0, 8),
        };
        root.Controls.Add(_errorLabel);

        // 4. Primary & Secondary Actions
        _reauthButton = new Button
        {
            Text = "再認証 (gcloud auth login --update-adc --force)",
            Height = 36,
            Dock = DockStyle.Fill,
            BackColor = Color.FromArgb(37, 99, 235),
            ForeColor = Color.White,
            FlatStyle = FlatStyle.Flat,
            Font = new Font(Font.FontFamily, 9.25f, FontStyle.Bold),
            Margin = new Padding(0, 2, 0, 6),
        };
        _reauthButton.FlatAppearance.BorderSize = 0;
        _reauthButton.Click += async (_, _) => await _controller.ReauthenticateInBrowserAsync();
        root.Controls.Add(_reauthButton);

        var subActions = new TableLayoutPanel
        {
            ColumnCount = 2,
            AutoSize = true,
            Dock = DockStyle.Fill,
            Margin = new Padding(0, 0, 0, 10),
        };
        subActions.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 50f));
        subActions.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 50f));

        var termBtn = new Button
        {
            Text = "Terminalで実行",
            Dock = DockStyle.Fill,
            Height = 28,
            FlatStyle = FlatStyle.System,
            Margin = new Padding(0, 0, 4, 0),
        };
        termBtn.Click += (_, _) => _controller.ReauthenticateInTerminal();

        var copyBtn = new Button
        {
            Text = "コマンドをコピー",
            Dock = DockStyle.Fill,
            Height = 28,
            FlatStyle = FlatStyle.System,
            Margin = new Padding(4, 0, 0, 0),
        };
        copyBtn.Click += (_, _) => _controller.CopyLoginCommand();

        subActions.Controls.Add(termBtn, 0, 0);
        subActions.Controls.Add(copyBtn, 1, 0);
        root.Controls.Add(subActions);

        // 5. Settings section
        var settingsGroup = new GroupBox
        {
            Text = "設定",
            AutoSize = true,
            Dock = DockStyle.Fill,
            Padding = new Padding(8),
            Margin = new Padding(0, 0, 0, 8),
        };
        var settingsLayout = new TableLayoutPanel
        {
            ColumnCount = 2,
            AutoSize = true,
            Dock = DockStyle.Fill,
        };
        settingsLayout.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 96f));
        settingsLayout.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100f));

        _sessionHoursCombo = new ComboBox
        {
            DropDownStyle = ComboBoxStyle.DropDownList,
            Dock = DockStyle.Fill,
        };
        _sessionHoursCombo.Items.AddRange(["8時間", "12時間", "16時間 (GCP標準)", "24時間", "無期限"]);
        _sessionHoursCombo.SelectedIndexChanged += OnSettingsChanged;

        _pollIntervalCombo = new ComboBox
        {
            DropDownStyle = ComboBoxStyle.DropDownList,
            Dock = DockStyle.Fill,
        };
        _pollIntervalCombo.Items.AddRange(["1分", "5分", "10分", "15分"]);
        _pollIntervalCombo.SelectedIndexChanged += OnSettingsChanged;

        AddGridRow(settingsLayout, 0, "セッション長", _sessionHoursCombo);
        AddGridRow(settingsLayout, 1, "確認間隔", _pollIntervalCombo);

        _notifyCheck = new CheckBox
        {
            Text = "期限切れ時に Windows 通知を送る",
            AutoSize = true,
            Margin = new Padding(0, 4, 0, 2),
        };
        _notifyCheck.CheckedChanged += OnSettingsChanged;
        settingsLayout.Controls.Add(_notifyCheck, 0, 2);
        settingsLayout.SetColumnSpan(_notifyCheck, 2);

        _startupCheck = new CheckBox
        {
            Text = "Windows サインイン時に自動起動",
            AutoSize = true,
            Margin = new Padding(0, 2, 0, 0),
        };
        _startupCheck.CheckedChanged += OnStartupChanged;
        settingsLayout.Controls.Add(_startupCheck, 0, 3);
        settingsLayout.SetColumnSpan(_startupCheck, 2);

        settingsGroup.Controls.Add(settingsLayout);
        root.Controls.Add(settingsGroup);

        // 6. Footer Quit button
        var footer = new FlowLayoutPanel
        {
            FlowDirection = FlowDirection.RightToLeft,
            AutoSize = true,
            Dock = DockStyle.Fill,
            Margin = Padding.Empty,
        };
        var quitBtn = new Button
        {
            Text = "終了",
            AutoSize = true,
            FlatStyle = FlatStyle.System,
        };
        quitBtn.Click += (_, _) => _controller.ExitApp();
        footer.Controls.Add(quitBtn);
        root.Controls.Add(footer);

        Controls.Add(root);

        Deactivate += (_, _) => Hide();
    }

    public void RefreshView(
        StatusReport? report,
        bool isChecking,
        bool isAuthenticating,
        string? lastError,
        UserSettings settings)
    {
        _suppressSettingEvents = true;
        try
        {
            int sessionIdx = Array.IndexOf(SessionHourChoices, settings.SessionHours);
            _sessionHoursCombo.SelectedIndex = sessionIdx >= 0 ? sessionIdx : 2;

            int pollIdx = Array.IndexOf(PollMinuteChoices, settings.PollIntervalMinutes);
            _pollIntervalCombo.SelectedIndex = pollIdx >= 0 ? pollIdx : 1;

            _notifyCheck.Checked = settings.NotificationsEnabled;
            _startupCheck.Checked = StartupRegistry.IsEnabled();
        }
        finally
        {
            _suppressSettingEvents = false;
        }

        _refreshButton.Enabled = !isChecking;
        _refreshButton.Text = isChecking ? "確認中…" : "再確認";

        _reauthButton.Enabled = !isAuthenticating;
        _reauthButton.Text = isAuthenticating
            ? "ブラウザで認証待機中…"
            : "再認証 (gcloud auth login --update-adc --force)";

        if (!string.IsNullOrWhiteSpace(lastError))
        {
            _errorLabel.Text = lastError;
            _errorLabel.Visible = true;
        }
        else
        {
            _errorLabel.Visible = false;
        }

        if (report is null)
        {
            _statusLabel.Text = isChecking ? "認証状態を確認しています…" : "未確認";
            _statusLabel.ForeColor = Color.FromArgb(107, 114, 128);
            _accountValue.Text = "-";
            _projectValue.Text = "-";
            _quotaValue.Text = "-";
            _adcBadge.Text = "-";
            _cliBadge.Text = "-";
            _remainingLabel.Text = "セッション推定残り: --";
            _remainingBar.Value = 0;
            return;
        }

        var overall = report.ParsedStatus;
        _statusLabel.Text = overall.ToJapaneseLabel();
        _statusLabel.ForeColor = overall.ToBadgeColor();

        _accountValue.Text = report.Account ?? "(未設定)";
        _projectValue.Text = $"{report.Project ?? "(未設定)"} ({report.ActiveConfig})";
        _quotaValue.Text = report.QuotaProject ?? "-";

        var adcState = report.Adc.ParsedState;
        _adcBadge.Text = string.IsNullOrEmpty(report.Adc.ErrorCode)
            ? adcState.ToJapaneseLabel()
            : $"{adcState.ToJapaneseLabel()} [{report.Adc.ErrorCode}]";
        _adcBadge.ForeColor = adcState.ToBadgeColor();

        if (report.Cli is not null)
        {
            var cliState = report.Cli.ParsedState;
            _cliBadge.Text = string.IsNullOrEmpty(report.Cli.ErrorCode)
                ? cliState.ToJapaneseLabel()
                : $"{cliState.ToJapaneseLabel()} [{report.Cli.ErrorCode}]";
            _cliBadge.ForeColor = cliState.ToBadgeColor();
        }
        else
        {
            _cliBadge.Text = "-";
            _cliBadge.ForeColor = Color.FromArgb(107, 114, 128);
        }

        if (report.EstimatedRemainingSeconds is int rem && report.SessionHours > 0)
        {
            int totalSecs = Math.Max(1, report.SessionHours * 3600);
            int pct = Math.Clamp((int)Math.Round(rem * 100.0 / totalSecs), 0, 100);
            _remainingBar.Visible = true;
            _remainingBar.Value = pct;
            _remainingLabel.Text = rem > 0
                ? $"セッション推定残り: {StatusReport.FormatCompactDuration(rem)}"
                : $"セッション推定残り: {report.SessionHours}h 経過";
        }
        else
        {
            _remainingBar.Visible = false;
            _remainingLabel.Text = "セッション推定残り: カウント対象外";
        }
    }

    public void ShowNearTray()
    {
        Point cursor = Cursor.Position;
        Rectangle workArea = Screen.FromPoint(cursor).WorkingArea;

        PerformLayout();
        Size sz = Size;

        int x = Math.Clamp(cursor.X - (sz.Width / 2), workArea.Left + 8, workArea.Right - sz.Width - 8);
        int y = cursor.Y > (workArea.Top + workArea.Height / 2)
            ? Math.Max(workArea.Top + 8, workArea.Bottom - sz.Height - 8)
            : Math.Min(workArea.Bottom - sz.Height - 8, workArea.Top + 8);

        Location = new Point(x, y);
        Show();
        Activate();
    }

    private void OnSettingsChanged(object? sender, EventArgs e)
    {
        if (_suppressSettingEvents)
        {
            return;
        }
        int sessionHours = _sessionHoursCombo.SelectedIndex is >= 0 and < 5
            ? SessionHourChoices[_sessionHoursCombo.SelectedIndex]
            : 16;
        int pollMins = _pollIntervalCombo.SelectedIndex is >= 0 and < 4
            ? PollMinuteChoices[_pollIntervalCombo.SelectedIndex]
            : 5;

        _controller.UpdateSettings(sessionHours, pollMins, _notifyCheck.Checked);
    }

    private void OnStartupChanged(object? sender, EventArgs e)
    {
        if (_suppressSettingEvents)
        {
            return;
        }
        StartupRegistry.SetEnabled(_startupCheck.Checked);
    }

    private static Label CreateValueLabel(bool bold = false) => new()
    {
        Text = "-",
        AutoSize = true,
        AutoEllipsis = true,
        MaximumSize = new Size(235, 22),
        Font = new Font("Yu Gothic UI", 9f, bold ? FontStyle.Bold : FontStyle.Regular),
        Margin = new Padding(0, 3, 0, 3),
    };

    private static void AddGridRow(TableLayoutPanel panel, int row, string title, Control valueControl)
    {
        while (panel.RowStyles.Count <= row)
        {
            panel.RowStyles.Add(new RowStyle(SizeType.AutoSize));
        }
        var keyLabel = new Label
        {
            Text = title,
            ForeColor = Color.FromArgb(107, 114, 128),
            AutoSize = true,
            Margin = new Padding(0, 4, 6, 4),
        };
        panel.Controls.Add(keyLabel, 0, row);
        panel.Controls.Add(valueControl, 1, row);
    }
}
