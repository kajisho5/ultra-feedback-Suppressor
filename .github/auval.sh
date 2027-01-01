#!/bin/bash
# build/macos のAUをこのMacに入れて、Apple公式の検査（auval）を通す
set -euo pipefail

plugin="build/macos/Ultra Feedback Suppressor.component"
mkdir -p ~/Library/Audio/Plug-Ins/Components
cp -R "$plugin" ~/Library/Audio/Plug-Ins/Components/
killall -9 AudioComponentRegistrar 2>/dev/null || true
read_code() { /usr/libexec/PlistBuddy -c "Print :AudioComponents:0:$1" "$plugin/Contents/Info.plist"; }
auval -v "$(read_code type)" "$(read_code subtype)" "$(read_code manufacturer)"
