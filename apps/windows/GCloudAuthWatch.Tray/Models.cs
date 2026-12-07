using System.Text.Json.Serialization;

namespace GCloudAuthWatch.Tray;

public enum HealthState
{
    Valid,
    ExpiringSoon,
    Expired,
    Missing,
    Error
}

public static class HealthStateExtensions
{
    public static HealthState ParseState(string? raw) => raw switch
    {
        "valid" => HealthState.Valid,
        "expiring_soon" => HealthState.ExpiringSoon,
        "expired" => HealthState.Expired,
        "missing" => HealthState.Missing,
        _ => HealthState.Error,
    };

    public static string ToJapaneseLabel(this HealthState state) => state switch
    {
        HealthState.Valid => "有効",
        HealthState.ExpiringSoon => "まもなく期限切れ",
        HealthState.Expired => "期限切れ (要再認証)",
        HealthState.Missing => "未設定",
        _ => "確認エラー",
    };

    public static Color ToBadgeColor(this HealthState state) => state switch
    {
        HealthState.Valid => Color.FromArgb(22, 163, 74),
        HealthState.ExpiringSoon => Color.FromArgb(217, 119, 6),
        HealthState.Expired => Color.FromArgb(220, 38, 38),
        HealthState.Missing => Color.FromArgb(107, 114, 128),
        _ => Color.FromArgb(107, 114, 128),
    };
}

public sealed class ComponentStatus
{
    [JsonPropertyName("state")]
    public string State { get; set; } = "error";

    [JsonPropertyName("error_code")]
    public string? ErrorCode { get; set; }

    [JsonPropertyName("message")]
    public string Message { get; set; } = string.Empty;

    [JsonIgnore]
    public HealthState ParsedState => HealthStateExtensions.ParseState(State);
}

public sealed class StatusReport
{
    [JsonPropertyName("status")]
    public string Status { get; set; } = "error";

    [JsonPropertyName("adc")]
    public ComponentStatus Adc { get; set; } = new();

    [JsonPropertyName("cli")]
    public ComponentStatus? Cli { get; set; }

    [JsonPropertyName("adc_type")]
    public string? AdcType { get; set; }

    [JsonPropertyName("active_config")]
    public string ActiveConfig { get; set; } = "default";

    [JsonPropertyName("account")]
    public string? Account { get; set; }

    [JsonPropertyName("project")]
    public string? Project { get; set; }

    [JsonPropertyName("quota_project")]
    public string? QuotaProject { get; set; }

    [JsonPropertyName("adc_path")]
    public string AdcPath { get; set; } = string.Empty;

    [JsonPropertyName("gcloud_path")]
    public string? GcloudPath { get; set; }

    [JsonPropertyName("last_authenticated_at")]
    public string? LastAuthenticatedAt { get; set; }

    [JsonPropertyName("elapsed_seconds")]
    public int? ElapsedSeconds { get; set; }

    [JsonPropertyName("session_hours")]
    public int SessionHours { get; set; } = 16;

    [JsonPropertyName("estimated_remaining_seconds")]
    public int? EstimatedRemainingSeconds { get; set; }

    [JsonPropertyName("checked_at")]
    public string CheckedAt { get; set; } = string.Empty;

    [JsonIgnore]
    public HealthState ParsedStatus => HealthStateExtensions.ParseState(Status);

    public static string FormatCompactDuration(int seconds)
    {
        if (seconds <= 0)
        {
            return "0m";
        }
        int totalMins = (seconds + 59) / 60;
        int hours = totalMins / 60;
        int mins = totalMins % 60;
        return hours > 0 ? $"{hours}h{mins:D2}m" : $"{mins}m";
    }
}
