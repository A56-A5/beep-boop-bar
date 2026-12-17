import QtQuick
import Quickshell
import Quickshell.Io
import qs.Commons
import qs.Ui

// Animated monochrome pixel agent for OpenCode — one agent's state.
BarWidget {
  id: root
  moduleName: "opencode-agent"

  readonly property string statePath:
    (Quickshell.env("XDG_STATE_HOME") || Quickshell.env("HOME") + "/.local/state") + "/pixel-traffic-light/agent.json"
  readonly property string iconRoot:
    (Quickshell.env("HOME") || "") + "/.local/share/pixel-traffic-light/assets/icons"

  property string statusClass: "hidden"
  property string statusTooltip: ""
  property int iconSize: 16

  function applyPayload(raw) {
    try {
      var data = JSON.parse(String(raw || "{}"))
      var klass = String(data.class || "hidden")
      root.statusClass = /^[a-zA-Z0-9_-]+$/.test(klass) ? klass : "hidden"
      root.statusTooltip = String(data.tooltip || "OpenCode")
      var size = Number(data.size || 16)
      root.iconSize = [16, 32, 48, 64].indexOf(size) >= 0 ? size : 16
    } catch (e) {
      root.statusClass = "hidden"
    }
  }

  FileView {
    id: stateFile
    path: root.statePath
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: root.applyPayload(text())
    onLoadFailed: root.statusClass = "hidden"
  }

  readonly property string iconSource: root.visible
    ? "file://" + root.iconRoot + "/" + root.iconSize + "/" + root.statusClass + ".png"
    : ""

  visible: root.statusClass !== "hidden"
  implicitWidth: button.implicitWidth
  implicitHeight: button.implicitHeight

  BarIconButton {
    id: button
    anchors.fill: parent
    bar: root.bar
    tooltipText: root.statusTooltip
    iconComponent: Component {
      Image {
        source: root.iconSource
        sourceSize: Qt.size(root.iconSize, root.iconSize)
        asynchronous: false
        cache: false
        width: root.iconSize
        height: root.iconSize
        fillMode: Image.PreserveAspectFit
        smooth: false
        visible: root.visible
      }
    }
    onPressed: function(button) {
      if (!root.bar) return
      if (button === Qt.RightButton) return
      root.bar.run("python3 \"" + (Quickshell.env("HOME") || "~") + "/.local/share/pixel-traffic-light/src/focus_opencode.py\"")
    }
  }
}
