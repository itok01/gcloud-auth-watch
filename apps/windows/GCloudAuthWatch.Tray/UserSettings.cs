using System.Text.Json;

namespace GCloudAuthWatch.Tray;

public sealed class UserSettings
{
    public int SessionHours { get; set; } = 16;
    public int PollIntervalMinutes { get; set; } = 5;
    public bool NotificationsEnabled { get; set; } = true;

    private static string SettingsPath
    {
        get
        {
            string baseDir = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
            return Path.Combine(baseDir, "gcloud-auth-watch", "windows-tray-settings.json");
        }
    }

    public static UserSettings Load()
    {
        try
        {
            if (File.Exists(SettingsPath))
            {
                string json = File.ReadAllText(SettingsPath);
                var loaded = JsonSerializer.Deserialize<UserSettings>(json);
                if (loaded is not null)
                {
                    if (loaded.PollIntervalMinutes < 1)
                    {
                        loaded.PollIntervalMinutes = 5;
                    }
                    return loaded;
                }
            }
        }
        catch
        {
            // Fall back to defaults if file is unreadable
        }
        return new UserSettings();
    }

    public void Save()
    {
        try
        {
            string? dir = Path.GetDirectoryName(SettingsPath);
            if (!string.IsNullOrEmpty(dir))
            {
                Directory.CreateDirectory(dir);
            }
            string json = JsonSerializer.Serialize(this, new JsonSerializerOptions { WriteIndented = true });
            File.WriteAllText(SettingsPath, json);
        }
        catch
        {
            // Ignore non-fatal settings write errors
        }
    }
}
