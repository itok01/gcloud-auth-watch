.PHONY: all build-cli install-cli linux-tray install-linux macos-app install-macos run-macos test clean

APP_NAME := GCloudAuthWatch
APP_BUNDLE := dist/$(APP_NAME).app
MACOS_INSTALL_DIR := /Applications

all: build-cli

build-cli:
	cargo build --release -p gcloud-auth-watch

install-cli:
	cargo install --path crates/gcloud-auth-watch

linux-tray:
	./scripts/package-linux.sh

install-linux:
	cargo install --path crates/gcloud-auth-watch
	cargo install --path apps/linux
	mkdir -p "$(HOME)/.local/share/applications"
	cp apps/linux/contrib/gcloud-auth-watch-tray.desktop "$(HOME)/.local/share/applications/"

macos-app:
	./scripts/bundle-macos-app.sh

install-macos: macos-app
	rm -rf "$(MACOS_INSTALL_DIR)/$(APP_NAME).app"
	cp -R "$(APP_BUNDLE)" "$(MACOS_INSTALL_DIR)/$(APP_NAME).app"
	@echo "Installed to $(MACOS_INSTALL_DIR)/$(APP_NAME).app"

run-macos: macos-app
	open "$(APP_BUNDLE)"

test:
	cargo test --workspace

clean:
	cargo clean
	rm -rf apps/macos/.build dist
