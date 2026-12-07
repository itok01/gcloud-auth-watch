# Windows System Tray App (`C#` / `.NET 8`)

`GCloudAuthWatch.Tray` は `gcloud-auth-watch.exe`（Rust 製共通コア）と連携して動作する Windows 10 / 11 向けネイティブ システムトレイ常駐アプリです。追加の外部 NuGet パッケージや MSIX ランタイムに依存せず、標準の `.NET 8 Windows Desktop SDK` だけでビルド・実行できます。

## 主な機能

- **タスクトレイ常駐 & DPI 対応動的アイコン (`IconFactory.cs`)**: PerMonitorV2 HighDPI 対応。有効（緑）・期限間近（黄）・期限切れ（赤）・確認中（青）をアンチエイリアス描画し、Win32 `DestroyIcon` で GDI ハンドルリークを防止。
- **左クリック ポップオーバー画面 (`StatusFlyoutForm.cs`)**: Account / Project / Quota Project / ADC・CLI 個別ステータス / 残り時間プログレスバー / ワンクリック再認証 / 設定変更を表示。外クリックで自動的に閉じます。
- **ワンクリック再認証 (`gcloud-auth-watch.exe login`)**: コンソールウィンドウを一瞬もちらつかせずに（`CreateNoWindow = true`）規定のブラウザで OAuth 再認証を開始。Windows Terminal (`wt.exe`) / PowerShell での起動にも対応。
- **即時ファイル監視 & スリープ復帰検知**:
  - `%APPDATA%\gcloud` を `FileSystemWatcher`（1.5秒デバウンス）で監視し、PowerShell やブラウザでの認証完了を即座にトレイへ反映。
  - `SystemEvents.PowerModeChanged` (`PowerModes.Resume`) により、PC のスリープ復帰直後に自動でトークン有効性を再検証。
- **Windows 通知センター連携 & サインイン時自動起動**:
  - 失効・期限間近への遷移時に通知トーストを表示（通知クリックでそのまま再認証を開始）。
  - `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` による管理者権限不要の自動起動切り替え。

## ビルド & 実行手順 (PowerShell)

リポジトリルートで以下を実行すると、Rust コア (`gcloud-auth-watch.exe`) と C# トレイアプリ (`GCloudAuthWatch.Tray.exe`) が `dist\windows\` にまとめて出力されます。

```powershell
pwsh ./scripts/package-windows.ps1
Start-Process .\dist\windows\GCloudAuthWatch.Tray.exe
```
