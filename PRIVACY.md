# Privacy Policy for Jkeyboard

**Last Updated:** December 1, 2026

Thank you for using **Jkeyboard**, a Vietnamese Input Method Editor (IME) and keyboard customization utility for Windows developed by **The Quan Ngo (junlangzi)**. This Privacy Policy explains how Jkeyboard handles your information and protects your privacy.

## 1. Zero Data Collection & No Keylogging
Jkeyboard is designed with a strict privacy-first architecture:
* **No Keystroke Logging:** Although Jkeyboard processes keyboard events at the system level to provide Vietnamese typing (Telex, VNI, Simple Telex), text expansion (macros), and key remapping, **all keystroke processing happens 100% locally in your device's volatile memory (RAM) in real time.**
* **No Storage or Transmission:** Jkeyboard **does not** record, log, save to disk, or transmit any text you type, passwords, clipboard contents, or personal data to any external server or third party.
* **No Analytics or Telemetry:** The application contains no tracking pixels, telemetry modules, crash-reporting trackers, or third-party advertising SDKs.

## 2. Local Data Storage
Jkeyboard operates completely offline and only stores non-personal application preferences locally on your Windows device, including:
* User interface preferences (themes, colors, transparency settings).
* Input method configurations (Telex/VNI modes, character encodings, spell-checking options).
* Custom text expansion rules (macros) and key remapping profiles created by you.
* Per-application configuration rules (identifying active window process names solely to apply your chosen typing mode).

This configuration data remains strictly on your local machine (and any `.jlzcfg1` backup files you manually export). You can delete all stored settings at any time by removing the application's configuration files or uninstalling Jkeyboard.

## 3. Permissions Used
To perform its core functions on Windows, Jkeyboard requires standard desktop permissions (`runFullTrust`) to:
* Intercept and transform keyboard input events locally into Vietnamese characters or remapped shortcuts.
* Detect the active foreground application window name to automatically switch typing or remapping profiles according to your local settings.

These permissions are used exclusively for local functionality and never for data collection.

## 4. Open-Source Transparency
Jkeyboard is free and open-source software licensed under the **GNU General Public License v3.0 or later (GPL-3.0-or-later)**. Anyone can inspect, audit, and verify the complete source code at our official repository:
* **GitHub Repository:** [https://github.com/junlangzi/jkeyboard](https://github.com/junlangzi/jkeyboard)

## 5. Changes to This Privacy Policy
We may update this Privacy Policy from time to time to reflect application updates or legal requirements. Any changes will be posted on this page with an updated "Last Updated" date.

## 6. Contact Us
If you have any questions or concerns about this Privacy Policy or Jkeyboard's privacy practices, please contact the developer by opening an issue on GitHub:
* **Support & Issues:** [https://github.com/junlangzi/jkeyboard/issues](https://github.com/junlangzi/jkeyboard/issues)
