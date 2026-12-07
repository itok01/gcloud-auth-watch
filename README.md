# gcloud-auth-watch

`gcloud auth login --update-adc` で取得した Google Cloud CLI セッションおよび Application Default Credentials (ADC) の有効期限切れ（RAPT / `invalid_rapt`）を監視・通知し、**シェルのプロンプト（Zsh / Bash / Starship）** と **3 OS ネイティブのメニューバー / システムトレイ（macOS・Windows・Linux）** の両方から状態確認・再認証できるクロスプラットフォーム対応ツールです。

## アーキテクチャ（Rust Core + 3 OS ネイティブ常駐 UI + シェル統合）

1. **共通コア & CLI (`crates/gcloud-auth-watch` — Rust / macOS・Windows・Linux 対応)**:
   - ADC (`~/.config/gcloud/application_default_credentials.json` / Windows: `%APPDATA%\gcloud\...`) のリフレッシュトークンを `https://oauth2.googleapis.com/token` に直接問い合わせ、Python 製 `gcloud` 起動のオーバーヘッドなしで `invalid_rapt` を高速判定。
   - `gcloud` CLI セッション (`gcloud auth print-access-token --quiet`) も並列検証し、CLI と ADC の片方だけが失効しているドリフト状態も検知。
   - 判定結果を共有キャッシュ (`~/.cache/gcloud-auth-watch/status.json` / Windows: `%LOCALAPPDATA%\gcloud-auth-watch\status.json`) にアトミック保存。
2. **Zsh / Bash / Starship プロンプト統合 (描画遅延 2ms 未満)**:
   - `gcloud-auth-watch prompt` はローカルのキャッシュファイルと設定ファイルのみを読むため、Enter キー押下時の遅延は 2ms 未満。
   - キャッシュが古い（デフォルト 5分経過）または ADC ファイルの更新時刻 (`mtime`) が変わった場合は、バックグラウンドで `gcloud-auth-watch refresh` をデタッチ起動して次回プロンプト表示時に自動反映。
3. **3 OS ネイティブ常駐 UI (`apps/`)**:
   - **macOS (`apps/macos` — Swift / SwiftUI `MenuBarExtra`)**: メニューバー常駐、残り時間カウントダウン、`kqueue` ファイル監視、スリープ復帰時即時チェック、macOS ネイティブ通知、ワンクリック `--update-adc` 再認証。
   - **Windows (`apps/windows` — C# / .NET 8 WinForms `NotifyIcon` + Flyout)**: PerMonitorV2 HighDPI 対応タスクトレイ常駐、左クリックポップオーバー、`FileSystemWatcher` (`%APPDATA%\gcloud`)、`PowerModes.Resume` スリープ復帰検知、Windows トースト通知、レジストリ自動起動設定、ワンクリック再認証。
   - **Linux (`apps/linux` — Pure Rust `ksni` `StatusNotifierItem` D-Bus)**: C ライブラリ依存なし・Wayland / X11 両対応の SNI トレイ常駐、ARGB32 動的ステータスアイコン、`inotify` ファイル監視、サスペンド復帰検知、`org.freedesktop.Notifications` デスクトップ通知、XDG Autostart / `systemd --user` 対応。

## GitHub Releases からのインストール & リリース作成

`v*` タグ（例: `v0.1.0`）を Push すると、`.github/workflows/release.yml` によって以下のビルド済みパッケージと `SHA256SUMS.txt` が GitHub Releases に自動公開されます。

- `GCloudAuthWatch-vX.Y.Z-macos-universal.zip` (`Apple Silicon + Intel` 対応 `GCloudAuthWatch.app`)
- `gcloud-auth-watch-cli-vX.Y.Z-macos-universal.tar.gz` (macOS 用単体 CLI バイナリ)
- `GCloudAuthWatch-vX.Y.Z-windows-x86_64.zip` (.NET ランタイム同梱済 `GCloudAuthWatch.Tray.exe` + `gcloud-auth-watch.exe`)
- `gcloud-auth-watch-vX.Y.Z-linux-x86_64.tar.gz` / `gcloud-auth-watch-vX.Y.Z-linux-aarch64.tar.gz` (CLI + `StatusNotifierItem` トレイ + `.desktop` / `systemd` ユニット)

```bash
git tag v0.1.0
git push origin v0.1.0
```

## ソースからのクイックスタート

### 1. Rust CLI & シェルプロンプト統合（全 OS 共通）

```bash
cargo install --path crates/gcloud-auth-watch

# Zsh (~/.zshrc)
eval "$(gcloud-auth-watch init zsh)"

# Bash (~/.bashrc)
eval "$(gcloud-auth-watch init bash)"

# Starship (~/.config/starship.toml)
gcloud-auth-watch init starship >> ~/.config/starship.toml
```

### 2. macOS メニューバーアプリ (`GCloudAuthWatch.app`)

```bash
make install-macos
open /Applications/GCloudAuthWatch.app
```

### 3. Windows システムトレイアプリ (`GCloudAuthWatch.Tray.exe`)

```powershell
pwsh ./scripts/package-windows.ps1
Start-Process .\dist\windows\GCloudAuthWatch.Tray.exe
```

### 4. Linux システムトレイアプリ (`gcloud-auth-watch-tray`)

```bash
make install-linux
gcloud-auth-watch-tray &
```

## ライセンス

MIT License
