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
   - **macOS (`apps/macos` — Swift / SwiftUI `MenuBarExtra`)**: メニューバー常駐、残り時間カウントダウン、`kqueue` ファイル監視、スリープ復帰時即時チェック、macOS ネイティブ通知、ワンクリック `--update-adc --force` 再認証。
   - **Windows (`apps/windows` — C# / .NET 8 WinForms `NotifyIcon` + Flyout)**: PerMonitorV2 HighDPI 対応タスクトレイ常駐、左クリックポップオーバー、`FileSystemWatcher` (`%APPDATA%\gcloud`)、`PowerModes.Resume` スリープ復帰検知、Windows トースト通知、レジストリ自動起動設定、ワンクリック再認証。
   - **Linux (`apps/linux` — Pure Rust `ksni` `StatusNotifierItem` D-Bus)**: C ライブラリ依存なし・Wayland / X11 両対応の SNI トレイ常駐、ARGB32 動的ステータスアイコン、`inotify` ファイル監視、サスペンド復帰検知、`org.freedesktop.Notifications` デスクトップ通知、XDG Autostart / `systemd --user` 対応。

## セッション残り時間の推定と設定

Google Cloud のセッション制御（再認証ポリシー）の期限は Google のサーバー側だけで管理されており、リフレッシュトークン・アクセストークン・id_token のどこにも書かれていません。手元で確実に分かるのは「トークン更新が `invalid_rapt` で失敗した」という事実だけなので、本ツールは次の 2 段構えで動作します。

- **失効の判定（確実）**: ADC のリフレッシュトークンを実際に更新し、`invalid_rapt` などのエラーで失効を検知します。
- **残り時間の目安（推定）**: 「最後に本当にログインした時刻 + セッション長」から残り時間を計算します。ログイン時刻は **ADC のリフレッシュトークンが新しく発行された時刻** として記録します（トークン本体ではなく SHA-256 のハッシュのみを `~/.cache/gcloud-auth-watch/session.json` に保存）。ADC ファイルが書き直されただけではリセットされません。

### 再認証には `--force` が必要です

`gcloud auth login --update-adc` は、保存済みの認証情報がまだ有効な場合 `Re-using locally stored credentials` と表示して **ブラウザ認証を行わずに終了します**。このときセッションは延長されません。期限が切れる前にセッションを更新したい場合は `--force` を付けてください（メニューバー / トレイの「再認証」と `gcloud-auth-watch login` は自動で `--force` を付けます）。

```bash
gcloud auth login --update-adc --force
```

### セッション長の設定（CLI・プロンプト・トレイ共通）

セッション長と警告タイミングは共通の設定ファイルに保存され、CLI・シェルプロンプト・各 OS のトレイアプリがすべて同じ値を使います。トレイアプリの「セッション長」メニューで変更した場合もこのファイルに書き込まれます。

| OS | パス |
|---|---|
| macOS / Linux | `~/.config/gcloud-auth-watch/config.toml`（`$XDG_CONFIG_HOME` を優先） |
| Windows | `%APPDATA%\gcloud-auth-watch\config.toml` |

```bash
gcloud-auth-watch config show                    # 現在の値とファイルの場所
gcloud-auth-watch config set session-hours 16    # 組織の再認証間隔に合わせる（0 でカウントダウン無効）
gcloud-auth-watch config set warn-minutes 30     # 期限の何分前に「まもなく期限切れ」にするか
```

```toml
# config.toml
session_hours = 16
warn_minutes = 30
```

`--session-hours` / `--warn-minutes` オプションを明示した場合は、そのコマンドに限り設定ファイルより優先されます。環境変数 `GCLOUD_AUTH_WATCH_CONFIG` で設定ファイルのパスを変更できます。

## GitHub Releases からのインストール & リリース作成

`v*` タグ（例: `v0.1.0`）を Push すると、`.github/workflows/release.yml` によって以下のビルド済みパッケージと `SHA256SUMS.txt` が GitHub Releases に自動公開されます。

- `GCloudAuthWatch-vX.Y.Z-macos-universal.zip` (`Apple Silicon + Intel` 対応 `GCloudAuthWatch.app`)
- `gcloud-auth-watch-cli-vX.Y.Z-macos-universal.tar.gz` (macOS 用単体 CLI バイナリ)
- `GCloudAuthWatch-vX.Y.Z-windows-x86_64.zip` (.NET ランタイム同梱済 `GCloudAuthWatch.Tray.exe` + `gcloud-auth-watch.exe`)
- `gcloud-auth-watch-vX.Y.Z-linux-x86_64.tar.gz` / `gcloud-auth-watch-vX.Y.Z-linux-aarch64.tar.gz` (CLI + `StatusNotifierItem` トレイ + `.desktop` / `systemd` ユニット)

```bash
git tag vX.Y.Z
git push origin vX.Y.Z
```

### macOS: Gatekeeper の警告について

Releases の macOS 版はアドホック署名のみで、Apple の公証（notarization）を受けていません。そのためブラウザでダウンロードした `.app` / CLI を初回起動すると、「開発元を検証できないため開けません」「Apple は悪質なソフトウェアがないことを確認できません」といった警告が表示されます。`SHA256SUMS.txt` でファイルの整合性を確認したうえで、次のいずれかの方法で許可してください。

**方法 1: 隔離属性（quarantine）を外す（推奨・CLI も対象）**

```bash
# メニューバーアプリ
unzip GCloudAuthWatch-v0.1.1-macos-universal.zip
xattr -dr com.apple.quarantine GCloudAuthWatch.app
mv GCloudAuthWatch.app /Applications/
open /Applications/GCloudAuthWatch.app

# 単体 CLI
tar -xzf gcloud-auth-watch-cli-v0.1.1-macos-universal.tar.gz gcloud-auth-watch
xattr -d com.apple.quarantine gcloud-auth-watch 2>/dev/null || true
sudo install -m 755 gcloud-auth-watch /usr/local/bin/
```

**方法 2: システム設定から許可する**

1. `GCloudAuthWatch.app` をダブルクリックし、警告ダイアログを閉じる。
2. **システム設定 → プライバシーとセキュリティ** を開き、下部の「"GCloudAuthWatch" は開発元を確認できないため、使用がブロックされました」の横にある **「このまま開く」** をクリック。
3. 再度起動し、ダイアログで **「開く」** を選択（管理者パスワードを求められる場合があります）。

> macOS 14 (Sonoma) 以前では、Finder で右クリック（Control + クリック）→ **「開く」** でも許可できます。macOS 15 (Sequoia) 以降はこの方法が使えないため、方法 1 か方法 2 を使ってください。

`curl` や `gh release download` でダウンロードしたファイルには隔離属性が付かないため、通常この手順は不要です。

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
