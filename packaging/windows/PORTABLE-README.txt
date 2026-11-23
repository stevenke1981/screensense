ScreenSense portable (no install) for Windows x64

This folder contains both programs and a file named `portable`. That file is
what makes this a portable copy:

  screensense.exe       the command line, the prompt hook and the MCP server
  screensense-gui.exe   the desktop window
  portable              the marker; while it exists, data stays in this folder

While `portable` sits next to the programs, ScreenSense keeps everything in this
folder instead of your user profile:

  data\                 the database, the masked images and the logs
  config.toml           the configuration file

Nothing is written to %LOCALAPPDATA%, %APPDATA% or the registry, and nothing is
installed. To remove ScreenSense, delete this folder. To keep the portable
programs but go back to the normal per-user locations, delete the `portable`
file. `SCREENSENSE_DATA` and `SCREENSENSE_CONFIG` still override both, which is
handy for pointing a copy at a temporary folder.

Two things a portable copy does not do for you:

  * It does not start at sign-in. That switch writes a registry value, which is
    the opposite of portable; use the installer for that.
  * It is not associated with file types or the Start Menu. Run
    `screensense-gui.exe` directly, or make your own shortcut.

Getting started

  screensense-gui.exe            the window (it starts the first-run guide)
  screensense.exe doctor         check the platform, text recognition and setup
  screensense.exe daemon start   start recording
  screensense.exe setup          connect your AI tools

Opening the window or running `doctor` records nothing. Recording starts only
when you run `daemon start`, and `screensense.exe pause` stops it. Read
docs\GUI.md and the README in this folder for the privacy model before you turn
recording on.

What is in here

  LICENSE-GUI-GPL-3.0.txt   the window is GPL-3.0-only
  LICENSE-CORE-MIT.txt      the command line, core and platform crates are MIT
  THIRD-PARTY-NOTICES.md    every dependency's notice
  BUILD-INFO.txt            the source commit this was built from
  docs\GUI.md               the window, its pages and its verification
  README.md, README.zh-TW.md

The programs are unsigned: Windows may show an unknown publisher warning. Verify
the archive's companion .sha256 file before running it.

Text recognition uses the OCR built into Windows and needs an installed language
with OCR support. Without one, window titles are still recorded but no screen
text and no image is stored. The executables need the Microsoft Visual C++ v14
x64 runtime if it is not already present.