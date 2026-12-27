#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Turns this Mac into a Jenkins agent that starts at login.
#   packaging/jenkins/mac_agent.sh             install (asks for the secret of the node)
#   packaging/jenkins/mac_agent.sh --remove    stop and remove the service
# Before: create a node in Jenkins (see README, "Mac-Agent").
set -euo pipefail
JENKINS_URL="${JENKINS_URL:-https://cicd.luispalle.de/}"
NODE="${NODE:-mac-mini}"
DIR="$HOME/.jenkins-agent"
LABEL="de.songstreamer.jenkins-agent"
PLIST="$HOME/Library/LaunchAgents/$LABEL.plist"

if [[ "${1:-}" == "--remove" ]]; then
  launchctl bootout "gui/$(id -u)/$LABEL" 2>/dev/null || true
  rm -f "$PLIST" "$DIR/secret"
  echo "✓ Agent entfernt (Arbeitsordner $DIR bleibt)."
  exit 0
fi

JAVA="${JAVA:-/opt/homebrew/opt/openjdk@21/bin/java}"
[[ -x "$JAVA" ]] || { echo "Java fehlt: brew install openjdk@21"; exit 1; }
[[ -x "$HOME/.cargo/bin/cargo" ]] || { echo "Rust fehlt: https://rustup.rs"; exit 1; }
xcode-select -p >/dev/null 2>&1 || { echo "Xcode-Werkzeuge fehlen: xcode-select --install"; exit 1; }

umask 077
mkdir -p "$DIR" "$HOME/Library/LaunchAgents"
if [[ ! -s "$DIR/secret" ]]; then
  read -r -s -p "Secret des Nodes „${NODE}“ (wird nicht angezeigt): " SECRET; echo
  [[ "$SECRET" =~ ^[0-9a-f]{64}$ ]] || { echo "Das sieht nicht nach einem Secret aus (64 Zeichen, 0-9 und a-f)."; exit 1; }
  printf '%s' "$SECRET" > "$DIR/secret"
fi
curl -fsSL "${JENKINS_URL}jnlpJars/agent.jar" -o "$DIR/agent.jar"

cat > "$PLIST" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>$LABEL</string>
  <key>ProgramArguments</key><array>
    <string>$JAVA</string><string>-jar</string><string>$DIR/agent.jar</string>
    <string>-url</string><string>$JENKINS_URL</string>
    <string>-name</string><string>$NODE</string>
    <string>-secret</string><string>@$DIR/secret</string>
    <string>-webSocket</string>
    <string>-workDir</string><string>$DIR</string>
  </array>
  <key>EnvironmentVariables</key><dict>
    <key>PATH</key><string>$HOME/.cargo/bin:/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin:/sbin</string>
    <key>LANG</key><string>de_DE.UTF-8</string>
  </dict>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
  <key>ThrottleInterval</key><integer>30</integer>
  <key>ProcessType</key><string>Background</string>
  <key>StandardOutPath</key><string>$DIR/agent.log</string>
  <key>StandardErrorPath</key><string>$DIR/agent.log</string>
</dict></plist>
PLIST
plutil -lint -s "$PLIST"
launchctl bootout "gui/$(id -u)/$LABEL" 2>/dev/null || true
: > "$DIR/agent.log"
for _ in 1 2 3 4 5; do launchctl bootstrap "gui/$(id -u)" "$PLIST" 2>/dev/null && break; sleep 1; done
for _ in $(seq 20); do
  if grep -q "Connected" "$DIR/agent.log"; then echo "✓ Agent „${NODE}“ ist mit Jenkins verbunden."; exit 0; fi
  sleep 1
done
echo "Noch keine Verbindung. Letzte Meldungen:"; tail -5 "$DIR/agent.log"
echo "Falsches Secret? Datei $DIR/secret löschen und noch einmal starten."
exit 1
