BINARY      := openghub
PREFIX      := $(HOME)/.local
BINDIR      := $(PREFIX)/bin
DESKTOP_DIR := $(PREFIX)/share/applications
ICON_DIR    := $(PREFIX)/share/icons/hicolor/512x512/apps
UDEV_RULE   := /etc/udev/rules.d/99-openghub.rules

# Package metadata. Override on the command line or from the environment,
# e.g. `make rpm VERSION=1.2.3`.
VERSION     ?= 0.1.0
DIST        := dist
NFPM        ?= nfpm

.PHONY: build publish test install uninstall run clean deb rpm packages check-nfpm

build:
	cargo build

# The release binary the packaging uses.
publish:
	@mkdir -p $(HOME)/.local/lib
	@for lib in /usr/lib64/libxkbcommon.so.0 /usr/lib/x86_64-linux-gnu/libxkbcommon.so.0; do \
		if [ -e "$$lib" ]; then \
			ln -sf "$$lib" $(HOME)/.local/lib/libxkbcommon.so; \
			break; \
		fi; \
	done
	@for lib in /usr/lib64/libvulkan.so.1 /usr/lib/x86_64-linux-gnu/libvulkan.so.1; do \
		if [ -e "$$lib" ]; then \
			ln -sf "$$lib" $(HOME)/.local/lib/libvulkan.so; \
			break; \
		fi; \
	done
	LIBRARY_PATH="$(HOME)/.local/lib:$${LIBRARY_PATH}" cargo build --release -p openghub-app
	mkdir -p bin
	cp target/release/openghub-app bin/$(BINARY)

test:
	cargo test

# Both package targets need nfpm:
#   go install github.com/goreleaser/nfpm/v2/cmd/nfpm@latest
check-nfpm:
	@command -v $(NFPM) >/dev/null 2>&1 || { \
		echo "nfpm not found; install it from https://nfpm.goreleaser.com/install/"; \
		exit 1; \
	}

# Build a Debian package (and its prerequisites).
deb: check-nfpm publish
	@mkdir -p $(DIST)
	VERSION="$(VERSION)" $(NFPM) pkg -p deb -f packaging/nfpm.yaml \
		-t "$(DIST)/openghub_$(VERSION)_amd64.deb"

# Build a Fedora/RHEL RPM.
rpm: check-nfpm publish
	@mkdir -p $(DIST)
	VERSION="$(VERSION)" $(NFPM) pkg -p rpm -f packaging/nfpm.yaml \
		-t "$(DIST)/openghub-$(VERSION)-1.x86_64.rpm"

packages: deb rpm

install: publish
	mkdir -p $(BINDIR)
	install -m 0755 bin/$(BINARY) $(BINDIR)/$(BINARY)
	mkdir -p $(DESKTOP_DIR)
	install -m 0644 install/openghub.desktop $(DESKTOP_DIR)/openghub.desktop
	mkdir -p $(ICON_DIR)
	install -m 0644 Icon.png $(ICON_DIR)/$(BINARY).png
	# hicolor needs an index.theme to be a usable theme root; gtk-update-icon-cache -t only touches an existing one, so we ship ours.
	install -m 0644 install/hicolor-index.theme $(PREFIX)/share/icons/hicolor/index.theme
	sudo install -m 0644 install/99-openghub.rules $(UDEV_RULE)
	sudo udevadm control --reload-rules
	sudo udevadm trigger
	-command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -f $(PREFIX)/share/icons/hicolor 2>/dev/null
	@echo ""
	@echo "Installed to $(BINDIR)/$(BINARY)."
	@echo "Unplug and replug your Logitech device so the new udev rule applies."

uninstall:
	rm -f $(BINDIR)/$(BINARY)
	rm -f $(DESKTOP_DIR)/openghub.desktop
	rm -f $(ICON_DIR)/$(BINARY).png
	sudo rm -f $(UDEV_RULE)
	sudo udevadm control --reload-rules

run: build
	cargo run -p openghub-app

clean:
	rm -rf bin dist target
