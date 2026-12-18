import QtQuick
import Quickshell
import Quickshell.Io
import qs.Commons
import qs.Ui

// Colored pixel traffic light for OpenCode — one wedge per instance.
BarWidget {
  id: root
  moduleName: "opencode-status"

  readonly property string statePath:
    (Quickshell.env("XDG_STATE_HOME") || Quickshell.env("HOME") + "/.local/state") + "/pixel-traffic-light/state.json"
  readonly property string svgPath:
    (Quickshell.env("XDG_STATE_HOME") || Quickshell.env("HOME") + "/.local/state") + "/pixel-traffic-light/indicator.svg"

  property string statusClass: "hidden"
  property string statusTooltip: ""
  property int svgRevision: 0

  function applyPayload(raw) {
    try {
      var data = JSON.parse(String(raw || "{}"))
      var klass = String(data.class || "hidden")
      // Bump on every write: the service only writes when the state changes,
      // and the SVG wedges can change while the dominant class stays the same
      // (e.g. one yellow instance -> yellow + red). Without this, Image caches
      // the old single-color SVG and the bar appears stuck.
      root.statusClass = klass
      root.svgRevision++
      root.statusTooltip = String(data.tooltip || "OpenCode")
    } catch (e) {
      // Partial read while the service rewrites the file: keep last good state.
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

  readonly property string svgSource: root.svgRevision > 0
    ? "file://" + root.svgPath + "?v=" + root.svgRevision
    : "file://" + root.svgPath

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
        source: root.visible ? root.svgSource : ""
        sourceSize: Qt.size(24, 24)
        asynchronous: false
        cache: false
        width: 16
        height: 16
        fillMode: Image.PreserveAspectFit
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
