A test build of PoB Redux for Linux. It draws the app with Chromium (CEF) instead of WebKitGTK, which may fix a slow or broken passive tree (#151). On Windows and macOS, use the latest stable release.

- Download the `.AppImage`, or the `.deb` or `.rpm` for your distro. The `aarch64` and `arm64` files are for ARM64 Linux.
- The `.deb` and `.rpm` need GTK 4.14 or newer: Ubuntu 24.04, Debian 13, Fedora 40, or newer. The AppImage brings its own libraries.
- It opens the same builds as the stable app. Settings stored in the window, such as language, theme, layout and open tabs, start from the defaults.
- Close the stable app first, because only one can run at a time.
- It updates itself from the beta channel. To go back, install the latest stable release over it.
- It uses about 300 MB more disk space and memory than the stable app.

Please tell us in #151 how the tree runs, with your distro, desktop and graphics card.
