# Linux System Tray App (`StatusNotifierItem` / Pure Rust D-Bus)

`gcloud-auth-watch-tray` は freedesktop / KDE `StatusNotifierItem` (`org.kde.StatusNotifierItem` + `com.canonical.dbusmenu`) プロトコルを Pure Rust (`ksni` + `zbus`) で実装した Linux デスクトップ向けシステムトレイ常駐デーモンです。

`libgtk-3-dev` や `libappindicator3-dev` などの C ライブラリに一切依存せず、**Wayland / X11 の両方**（KDE Plasma、Ubuntu 標準 GNOME、Waybar on Sway / Hyprland、XFCE、Cinnamon、COSMIC 等）でそのままビルド・動作します。

> **Vanilla GNOME (Fedora 等) をお使いの場合**: GNOME Shell 単体ではトレイ領域が表示されないため、[AppIndicator and KStatusNotifierItem Support](https://extensions.gnome.org/extension/615/appindicator-support/) 拡張機能を有効化してください（Ubuntu Desktop では標準搭載されています）。

## 主な機能

- **Pure Rust ARGB32 動的アイコン (`src/icon.rs`)**: アイコンテーマに依存せず、有効（緑）・期限間近（黄）・期限切れ（赤）・確認中（青）のステータスバッジ付きクラウドアイコンをアンチエイリアス描画。
- **コアライブラリ直結 & Zsh / Bash キャッシュ同期**: `gcloud-auth-watch` クレートをインプロセスで呼び出し、チェックのたびに `~/.cache/gcloud-auth-watch/status.json` も更新するためターミナルのプロンプト表示と常に同期。
- **ワンクリック再認証 & ターミナル自動検出**:
  - メニューから規定ブラウザでの OAuth 再認証 (`gcloud auth login --update-adc --force --quiet`) を直接起動。
  - 対話ターミナル起動時は `$TERMINAL` / `ptyxis` / `kgx` / `gnome-terminal` / `konsole` / `alacritty` / `kitty` / `wezterm` / `foot` 等を自動検出。
  - Wayland (`wl-copy`) / X11 (`xclip`, `xsel`) クリップボードコピー対応。
- **`inotify` ファイル監視 & サスペンド復帰検知**: `~/.config/gcloud` の変更を 1.5 秒デバウンスで即座に検知し、さらにシステム時計のギャップ監視でノート PC のサスペンド復帰直後にも自動再チェックを実行。
- **デスクトップ通知 (`org.freedesktop.Notifications`) & 自動起動**: XDG Autostart (`~/.config/autostart/gcloud-auth-watch-tray.desktop`) をトレイメニューからワンクリック切り替え可能。`contrib/gcloud-auth-watch-tray.service` による `systemd --user` 管理にも対応。

## インストール & 起動手順

```bash
# CLI と Linux トレイアプリを ~/.cargo/bin にインストールし、XDG デスクトップエントリを配置
make install-linux

# バックグラウンド起動 (またはメニューから「ログイン時に自動起動」をON)
gcloud-auth-watch-tray &
```

`systemd --user` サービスとして常駐させる場合:

```bash
mkdir -p ~/.config/systemd/user
cp apps/linux/contrib/gcloud-auth-watch-tray.service ~/.config/systemd/user/
systemctl --user daemon-reload
systemctl --user enable --now gcloud-auth-watch-tray.service
```
