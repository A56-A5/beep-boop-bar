import QtQuick
import Quickshell
import Quickshell.Io
import qs.Commons
import qs.Ui

// Animated monochrome pixel agent for OpenCode — one agent's state.
// SVG frames (16x16 pixel grid, crispEdges); the service swaps them every
// frame_ms, so this widget only follows agent.json. Drawn larger than the
// bar's 12px glyph target so the pixel art is readable.
BarWidget {
  id: root
  moduleName: "alvi.opencode-agent"

  readonly property string statePath:
    (Quickshell.env("XDG_STATE_HOME") || Quickshell.env("HOME") + "/.local/state") + "/pixel-traffic-light/agent.json"
  readonly property string framesRoot:
    (Quickshell.env("HOME") || "") + "/.local/share/pixel-traffic-light/assets/agent/frames"
  readonly property int iconPx: 24

  property string statusClass: "hidden"
  property string statusTooltip: ""

  function applyPayload(raw) {
    try {
      var data = JSON.parse(String(raw || "{}"))
      var klass = String(data.class || "hidden")
      root.statusClass = /^[a-z][a-z-]*-[0-3]$/.test(klass) ? klass : "hidden"
      root.statusTooltip = String(data.tooltip || "OpenCode").replace(/[<>&]/g, "")
    } catch (e) {
      // Partial read while the service rewrites the file: keep last good state.
    }
  }

  FileView {
    id: stateFile
    path: root.statePath
    printErrors: false
    onLoaded: root.applyPayload(text())
    onLoadFailed: root.statusClass = "hidden"
  }

  Timer {
    interval: 250
    running: true
    repeat: true
    onTriggered: stateFile.reload()
  }

  readonly property string iconSource: root.visible
    ? "file://" + root.framesRoot + "/" + root.statusClass + ".svg"
    : ""

  visible: root.statusClass !== "hidden"
  implicitWidth: button.implicitWidth
  implicitHeight: button.implicitHeight

  WidgetButton {
    id: button
    anchors.fill: parent
    bar: root.bar
    text: ""
    hasVisualContent: true
    fixedWidth: root.iconPx + 8
    fixedHeight: root.bar ? root.bar.barSize : root.iconPx + 6
    tooltipText: root.statusTooltip
    onPressed: function(button) {
      if (!root.bar) return
      if (button === Qt.RightButton) return
      root.bar.run("python3 \"" + (Quickshell.env("HOME") || "~") + "/.local/share/pixel-traffic-light/src/focus_opencode.py\"")
    }

    Image {
      source: root.iconSource
      sourceSize: Qt.size(root.iconPx, root.iconPx)
      asynchronous: false
      cache: false
      width: root.iconPx
      height: root.iconPx
      anchors.centerIn: parent
      fillMode: Image.PreserveAspectFit
      smooth: false
      scale: button.pressScale
      visible: root.visible
    }
  }
}
